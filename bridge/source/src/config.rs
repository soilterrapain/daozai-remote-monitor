use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, fs, path::Path};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub target: String,
    #[serde(default = "default_option")]
    pub identity: String,
    #[serde(default = "default_option")]
    pub alias: String,
    #[serde(default = "default_port")]
    pub port: String,
    pub enabled: String,
    #[serde(skip)]
    pub issue: Option<String>,
}

fn default_option() -> String { "默认".into() }
fn default_port() -> String { "0".into() }

#[derive(Deserialize)]
struct SshOptions {
    #[serde(default = "default_option")]
    identity: String,
    #[serde(default = "default_option")]
    alias: String,
    #[serde(default = "default_port")]
    port: String,
}

// Keep the user's SSH alias and user name intact. Accept a pasted single ssh command.
pub(crate) fn ssh_target(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.chars().any(char::is_control) { return None; }
    let words: Vec<_> = raw.split_whitespace().collect();
    let target = match words.as_slice() {
        [target] => *target,
        [command, target] if command.eq_ignore_ascii_case("ssh") => *target,
        _ => return None,
    };
    let host = target.rsplit('@').next()?;
    if matches!(target, "未填写" | "默认" | "自动编号" | "本机")
        || target.matches('@').count() > 1
        || target.split('@').any(|s| s.is_empty() || s.starts_with('-'))
        || target.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '/' | ';' | '|' | '&' | '$' | '<' | '>' | '`' | '(' | ')'))
        || (host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err())
    { return None; }
    Some(target.to_owned())
}

fn valid_options(host: &Host) -> bool {
    host.port.parse::<u16>().is_ok()
        && (host.alias == "默认" || (!host.alias.is_empty() && host.alias.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))))
        && !host.identity.is_empty() && !host.identity.chars().any(|c| c.is_control() || c == '"')
}

fn hosts_from_values(values: &Value) -> Result<Vec<Host>, String> {
    let entries: Vec<Value> = serde_json::from_str(values["hosts"].as_str().unwrap_or("[]"))
        .map_err(|_| "主机设置格式无效".to_owned())?;
    if entries.len() > 20 { return Err("最多支持 20 台主机".into()); }
    let options: Vec<Value> = serde_json::from_str(values["ssh_options"].as_str().unwrap_or("[]"))
        .map_err(|_| "SSH 选项格式无效".to_owned())?;
    if options.len() > 20 { return Err("最多支持 20 条 SSH 高级设置".into()); }
    let mut by_target: HashMap<String, Result<SshOptions, ()>> = HashMap::new();
    for item in options {
        let Some(target) = item["target"].as_str().and_then(ssh_target) else { continue; };
        let parsed = serde_json::from_value::<SshOptions>(item).map_err(|_| ());
        by_target.entry(target).and_modify(|v| *v = Err(())).or_insert(parsed);
    }
    let mut names = HashSet::new();
    let mut targets = HashSet::new();
    let mut hosts = Vec::new();
    for (i, entry) in entries.into_iter().enumerate() {
        // A malformed row remains visible as an error without stopping other rows.
        let mut host = serde_json::from_value::<Host>(entry).unwrap_or_else(|_| Host {
            name: String::new(), target: String::new(), identity: default_option(),
            alias: default_option(), port: default_port(), enabled: "true".into(),
            issue: Some("ssh_config".into()),
        });
        host.name = host.name.trim().to_owned();
        host.target = host.target.trim().to_owned();
        if host.name.is_empty() || host.name == "自动编号" {
            host.name = format!("主机 {}", i + 1);
        }
        let base = host.name.clone();
        let mut suffix = 2;
        while !names.insert(host.name.to_lowercase()) {
            host.name = format!("{base} ({suffix})");
            suffix += 1;
        }
        if host.target != "本机" {
            if let Some(target) = ssh_target(&host.target) {
                host.target = target.clone();
                if let Some(option) = by_target.get(&target) {
                    match option {
                        Ok(o) => {
                            host.identity = o.identity.clone();
                            host.alias = o.alias.clone();
                            host.port = o.port.clone();
                        }
                        Err(_) => host.issue = Some("ssh_options".into()),
                    }
                }
                if !valid_options(&host) { host.issue = Some("ssh_options".into()); }
            } else { host.issue = Some("ssh_config".into()); }
        }
        if matches!(host.enabled.as_str(), "true" | "detail") && host.issue.is_none()
            && !targets.insert(host.target.clone()) {
            host.issue = Some("ssh_duplicate".into());
        }
        hosts.push(host);
    }
    Ok(hosts)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub hosts: Vec<Host>,
    pub interval: u32,
    pub collect_gpu: bool,
    pub collect_cpu_temp: bool,
    pub collect_memory: bool,
}

impl Config {
    pub fn load(record_path: &Path, snapshot: &Path) -> Result<Option<Self>, String> {
        let bytes = match fs::read(record_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let record: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if !record["source_grant"]["File"].as_str().is_some_and(|path| crate::normalize(Path::new(path)) == crate::normalize(snapshot))
            || record["enabled"] != true || record["status_page_disabled"] == true {
            return Ok(None);
        }
        let values = &record["values"];
        let hosts = hosts_from_values(values)?;
        // A sensor is needed if either surface displays the metric.
        let requested = |key: &str, default: bool| match values[key].as_str() {
            Some("both" | "page" | "bar") => true,
            Some("off") => false,
            _ => default,
        };
        let legacy = values["place_cpu"].is_null() && !values["mode"].is_null();
        let collect_gpu = if legacy {
            values["mode"].as_str() != Some("cpu")
        } else {
            ["place_gpu","place_temp","place_vram"].iter().any(|k| requested(k,true))
        };
        let collect_memory = if legacy {
            matches!(values["mode"].as_str(),Some("cpu"|"ram")) || values["collect_memory"].as_str()==Some("true")
        } else { requested("place_ram",true) };
        let collect_cpu_temp = requested("place_cpu_temp",false);
        Ok(Some(Self {
            hosts, collect_gpu, collect_memory, collect_cpu_temp,
            interval: values["interval"].as_str().and_then(|v| v.parse::<u32>().ok()).unwrap_or(15).clamp(10,60),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_only_single_ssh_destinations() {
        for (input, expected) in [
            ("  ssh alex@lab-pc  ", "alex@lab-pc"),
            ("lab-alias", "lab-alias"),
            ("alex@100.101.102.103", "alex@100.101.102.103"),
            ("alex@fd00::2", "alex@fd00::2"),
        ] {
            assert_eq!(ssh_target(input).as_deref(), Some(expected));
        }
        for input in ["未填写", "ssh 本机", "ssh\nalex@lab", "ssh -p 22 host", "ssh host; echo x", "a@-o", "a@host:22", "a@b@c", ""] {
            assert!(ssh_target(input).is_none(), "{input}");
        }
    }

    #[test]
    fn old_rows_and_split_settings_use_the_same_connection() {
        let old = json!({"hosts":json!([
            {"name":"工作站","target":"alex@lab","enabled":"true","port":"2222","identity":"path","alias":"host-a"},
            {"name":"本机","target":"本机","enabled":"detail","port":"0","identity":"默认","alias":"默认"}
        ]).to_string()});
        let new = json!({"hosts":json!([
            {"name":"工作站","target":"alex@lab","enabled":"true"},
            {"name":"本机","target":"本机","enabled":"detail"}
        ]).to_string(), "ssh_options":json!([
            {"target":"alex@lab","port":"2222","identity":"path","alias":"host-a"}
        ]).to_string()});
        assert_eq!(hosts_from_values(&old).unwrap(), hosts_from_values(&new).unwrap());
        assert!(hosts_from_values(&json!({"hosts":"[]"})).unwrap().is_empty());
    }

    #[test]
    fn independent_rows_bind_options_and_reject_duplicate_targets() {
        let values = json!({
            "hosts": serde_json::to_string(&json!([
                {"name":"自动编号","target":"ssh alex@lab","enabled":"true"},
                {"name":"自动编号","target":"未填写","enabled":"true"},
                {"name":"主机 1","target":"alex@lab","enabled":"true"},
                {"name":"其他","target":"other","enabled":"true"},
                {"name":"选项错误","target":"bad","enabled":"true"}
            ])).unwrap(),
            "ssh_options": serde_json::to_string(&json!([
                {"target":"alex@lab","port":"2222","identity":"key-path","alias":"known"},
                {"target":"bad","port":"bad","identity":"默认","alias":"默认"},
                {"target":"unmatched","port":"3333","identity":"other-key","alias":"默认"}
            ])).unwrap()
        });
        let hosts = hosts_from_values(&values).unwrap();
        assert_eq!(hosts[0].name, "主机 1");
        assert_eq!(hosts[0].port, "2222");
        assert_eq!(hosts[0].identity, "key-path");
        assert_eq!(hosts[1].name, "主机 2");
        assert_eq!(hosts[1].issue.as_deref(), Some("ssh_config"));
        assert_eq!(hosts[2].name, "主机 1 (2)");
        assert_eq!(hosts[2].issue.as_deref(), Some("ssh_duplicate"));
        assert_eq!(hosts[3].port, "0");
        assert_eq!(hosts[3].identity, "默认");
        assert!(hosts[3].issue.is_none());
        assert_eq!(hosts[4].issue.as_deref(), Some("ssh_options"));
    }
}
