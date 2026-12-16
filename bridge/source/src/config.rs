use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub target: String,
    pub identity: String,
    pub alias: String,
    pub port: String,
    pub tailscale: String,
    pub enabled: String,

}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub hosts: Vec<Host>,
    pub interval: u32,
    pub collect_gpu: bool,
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
        let mut hosts: Vec<Host> = serde_json::from_str(values["hosts"].as_str().unwrap_or("[]"))
            .map_err(|_| "主机设置格式无效".to_owned())?;
        if hosts.len() > 20 { return Err("最多支持 20 台主机".into()); }
        let mut names = HashSet::new();
        for host in &mut hosts {
            host.name = host.name.trim().to_owned();
            host.target = host.target.trim().to_owned();
            if host.name.is_empty() || !names.insert(host.name.to_lowercase()) {
                return Err("主机名称不能为空或重复".into());
            }
            if host.target != "本机" && (host.target.is_empty() || host.target.starts_with('-') || host.target.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')) {
                return Err("SSH 地址无效".into());
            }
            if host.alias != "默认" && !host.alias.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
                return Err("主机密钥别名无效".into());
            }
            host.port.parse::<u16>().map_err(|_| "SSH 端口无效".to_owned())?;
        }
        Ok(Some(Self {
            hosts,
            interval: values["interval"].as_str().and_then(|v| v.parse::<u32>().ok()).unwrap_or(15).clamp(10,60),
            collect_gpu: match values["mode"].as_str() {
                Some("cpu") => false,
                Some("custom") => ["show_gpu","show_temp","show_vram"].iter().any(|k| values[*k].as_str()!=Some("false")),
                _ => true,
            },
            collect_memory: match values["mode"].as_str() {
                Some("cpu" | "ram") => true,
                Some("gpu") => false,
                _ => values["collect_memory"].as_str() == Some("true"),
            },
        }))
    }
}
