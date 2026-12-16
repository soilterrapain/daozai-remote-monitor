use crate::{collect::Sample, config::Config};
use serde_json::{json, Value};
use std::{collections::HashMap, time::{Instant, SystemTime, UNIX_EPOCH}};

#[derive(Default)]
pub struct HostState {
    pub sample: Option<Sample>,
    pub last_success: Option<Instant>,
    pub error: Option<String>,
}

pub fn snapshot(config: &Config, states: &HashMap<String, HostState>) -> Value {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let hosts: Vec<_> = config.hosts.iter().filter(|h| matches!(h.enabled.as_str(), "true" | "detail")).map(|host| {
        let state = states.get(&host.name);
        let age = state.and_then(|s| s.last_success).map(|t| t.elapsed().as_secs());
        let sample = state.filter(|_| age.is_some_and(|a| a < 120)).and_then(|s| s.sample.as_ref());
        let failed = state.is_some_and(|s| s.error.is_some());
        // Share only stable categories. No addresses, file paths or process output.
        let issue = state.and_then(|s| s.error.as_deref()).map(|error| match error {
            "ssh_config" | "ssh_options" | "ssh_duplicate" | "ssh_dns" | "ssh_trust" | "ssh_auth" | "ssh_timeout" | "ssh_refused" => error,
            _ if host.target == "本机" => "local",
            "查询超时" => "ssh_timeout",
            "远端未返回数据" | "远端数据格式无效" | "远端没有可用数据" => "ssh_data",
            _ => "ssh",
        });
        json!({"issue":issue,"name":host.name,"detail":host.enabled=="detail","local":host.target=="本机","age":age,"failed":failed,"sample":sample})
    }).collect();
    json!({"schema":1,"updated_at":now,"hosts":hosts})
}
