use crate::config::Host;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{env, os::windows::process::CommandExt, process::{Command, Output, Stdio}, thread, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::FILETIME, System::{SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX}, Threading::GetSystemTimes}};

const NO_WINDOW: u32 = 0x08000000;
const REMOTE: &str = r#"
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
function Number($value) { if ([string]$value -match '^\s*(\d+)') { return [int]$Matches[1] }; return $null }
$samples = @(Get-Counter -Counter '\Processor Information(_Total)\% Processor Time' -ErrorAction SilentlyContinue)
$cpu = if ($samples.Count -and $samples[-1].CounterSamples.Count) { [int][Math]::Round($samples[-1].CounterSamples[0].CookedValue) } else { $null }
if ($null -eq $cpu) {
    $perf = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'" -ErrorAction SilentlyContinue
    if ($perf) { $cpu = Number $perf.PercentProcessorTime }
}
$gpu = $null; $temp = $null; $name = $null; $used = $null; $total = $null
if ($collectGpu) {
$smi = Get-Command nvidia-smi.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
if (-not $smi) { $smi = Join-Path $env:SystemRoot 'System32\nvidia-smi.exe' }
if (Test-Path -LiteralPath $smi) {
    $line = & $smi --query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total --format=csv,noheader,nounits 2>$null | Select-Object -First 1
    if ($line) { $parts = @($line -split ',\s*'); if ($parts.Count -ge 5) {
        $name = $parts[0].Trim(); $gpu = Number $parts[1]; $temp = Number $parts[2]; $used = Number $parts[3]; $total = Number $parts[4]
    } }
}
}
$memoryUsed = $null; $memoryTotal = $null
if ($collectMemory) {
    $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
    if ($os -and $os.TotalVisibleMemorySize) {
        $memoryTotal = [long]($os.TotalVisibleMemorySize / 1024)
        $memoryUsed = [long](($os.TotalVisibleMemorySize - $os.FreePhysicalMemory) / 1024)
    }
}
[ordered]@{cpu_load=$cpu;gpu_load=$gpu;gpu_temperature=$temp;gpu_name=$name;gpu_memory_used=$used;gpu_memory_total=$total;memory_used=$memoryUsed;memory_total=$memoryTotal} | ConvertTo-Json -Compress
"#;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Sample {
    pub cpu_load: Option<u32>,
    pub gpu_load: Option<u32>,
    pub gpu_temperature: Option<u32>,
    #[serde(skip_serializing)]
    pub gpu_name: Option<String>,
    pub gpu_memory_used: Option<u64>,
    pub gpu_memory_total: Option<u64>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
}

pub fn sample(host: &Host, memory: bool, gpu: bool) -> Result<Sample, String> {
    if host.target == "本机" { local(memory, gpu) } else { remote(host, memory, gpu) }
}

fn local(memory: bool, gpu: bool) -> Result<Sample, String> {
    let first = cpu_times().ok_or("无法读取 CPU")?;
    thread::sleep(Duration::from_millis(300));
    let second = cpu_times().ok_or("无法读取 CPU")?;
    let idle = second.0.saturating_sub(first.0);
    let total = second.1.saturating_sub(first.1);
    let cpu = (total > 0).then(|| ((total.saturating_sub(idle) * 100 + total / 2) / total).min(100) as u32);
    let mut sample = Sample { cpu_load: cpu, ..Default::default() };
    if gpu {
    let mut cmd = Command::new("nvidia-smi.exe");
    cmd.args(["--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"]);
    let gpu = output(cmd, Duration::from_secs(5)).or_else(|_| {
        let mut cmd = Command::new(std::path::PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32/nvidia-smi.exe"));
        cmd.args(["--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"]);
        output(cmd, Duration::from_secs(5))
    });
    if let Ok(gpu) = gpu {
        if gpu.status.success() {
            let text = String::from_utf8_lossy(&gpu.stdout);
            if let Some(line) = text.lines().next() {
                let fields: Vec<_> = line.split(',').map(str::trim).collect();
                if fields.len() >= 5 {
                    sample.gpu_name = Some(fields[0].to_owned());
                    sample.gpu_load = fields[1].parse::<u32>().ok().filter(|value| *value <= 100);
                    sample.gpu_temperature = fields[2].parse::<f64>().ok()
                        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= u32::MAX as f64)
                        .map(|value| value as u32);
                    sample.gpu_memory_used = fields[3].parse().ok();
                    sample.gpu_memory_total = fields[4].parse().ok();
                }
            }
        }
    }
    }
    if memory {
        let mut state = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut state) } != 0 {
            sample.memory_total = Some(state.ullTotalPhys / 1_048_576);
            sample.memory_used = Some(state.ullTotalPhys.saturating_sub(state.ullAvailPhys) / 1_048_576);
        }
    }
    Ok(sample)
}

fn cpu_times() -> Option<(u64, u64)> {
    let mut idle = FILETIME::default(); let mut kernel = FILETIME::default(); let mut user = FILETIME::default();
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 { return None; }
    let ticks = |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    Some((ticks(idle), ticks(kernel).saturating_add(ticks(user))))
}

fn remote(host: &Host, memory: bool, gpu: bool) -> Result<Sample, String> {
    let mut target = host.target.clone();
    if host.tailscale == "true" {
        let (user, name) = target.split_once('@').map_or(("", target.as_str()), |(user, name)| (user, name));
        let mut cmd = Command::new("tailscale.exe"); cmd.args(["ip", "-4", name]);
        if let Ok(result) = output(cmd, Duration::from_secs(4)) {
            if let Some(address) = String::from_utf8_lossy(&result.stdout).lines().find_map(|line| line.trim().parse::<std::net::Ipv4Addr>().ok()) {
                target = if user.is_empty() { address.to_string() } else { format!("{user}@{address}") };
            }
        }
    }
    let mut cmd = Command::new("ssh.exe");
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ConnectionAttempts=1", "-o", "ServerAliveInterval=3", "-o", "ServerAliveCountMax=1", "-o", "TCPKeepAlive=yes", "-o", "CheckHostIP=no"]);
    cmd.args(["-o", "StrictHostKeyChecking=yes", "-o", "ClearAllForwardings=yes"]);
    if host.identity != "默认" {
        cmd.arg("-o").arg("IdentitiesOnly=yes").arg("-i").arg(expand_environment(&host.identity));
    }
    if host.alias != "默认" { cmd.arg("-o").arg(format!("HostKeyAlias={}", host.alias)); }
    if host.port != "0" { cmd.arg("-p").arg(&host.port); }
    let script = format!("$collectMemory = ${memory}\n$collectGpu = ${gpu}\n{}", REMOTE);
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let command = format!("powershell.exe -NoProfile -NonInteractive -EncodedCommand {}", STANDARD.encode(bytes));
    cmd.arg("--").arg(target).arg(command);
    let response = output(cmd, Duration::from_secs(20))?;
    if !response.status.success() { return Err("SSH 查询失败".into()); }
    let text = String::from_utf8_lossy(&response.stdout);
    let line = text.lines().rev().find(|line| line.trim_start().starts_with('{')).ok_or("远端未返回数据")?;
    let mut sample: Sample = serde_json::from_str(line).map_err(|_| "远端数据格式无效")?;
    sample.cpu_load = sample.cpu_load.filter(|value| *value <= 100);
    sample.gpu_load = sample.gpu_load.filter(|value| *value <= 100);
    if sample.memory_total.is_none() && sample.cpu_load.is_none() && sample.gpu_load.is_none() && sample.gpu_name.is_none() { return Err("远端没有可用数据".into()); }
    Ok(sample)
}

fn expand_environment(value: &str) -> String {
    let mut result = String::new(); let mut rest = value;
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]); rest = &rest[start + 1..];
        if let Some(end) = rest.find('%') {
            let key = &rest[..end];
            result.push_str(&env::var(key).unwrap_or_else(|_| format!("%{key}%")));
            rest = &rest[end + 1..];
        } else { result.push('%'); break; }
    }
    result.push_str(rest);
    if result.starts_with("~/") || result.starts_with("~\\") {
        if let Some(home) = env::var_os("USERPROFILE") { return std::path::PathBuf::from(home).join(&result[2..]).to_string_lossy().into_owned(); }
    }
    result
}

fn output(mut command: Command, timeout: Duration) -> Result<Output, String> {
    let mut child = command.creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|error| error.to_string())?;
    let start = Instant::now();
    loop {
        if child.try_wait().map_err(|error| error.to_string())?.is_some() {
            return child.wait_with_output().map_err(|error| error.to_string());
        }
        if start.elapsed() >= timeout { let _ = child.kill(); let _ = child.wait(); return Err("查询超时".into()); }
        thread::sleep(Duration::from_millis(100));
    }
}
