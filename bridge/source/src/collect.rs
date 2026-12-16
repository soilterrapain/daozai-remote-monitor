use crate::config::Host;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{env, io::{Read, Write}, os::windows::process::CommandExt, process::{Command, Output, Stdio}, sync::OnceLock, thread, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::FILETIME, System::{SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX}, Threading::GetSystemTimes}};

const NO_WINDOW: u32 = 0x08000000;
const CPU_TOPOLOGY: &str = include_str!("cpu_topology.ps1");
const CPU_TEMPERATURE: &str = include_str!("cpu_temperature.ps1");
const REMOTE_START: &str = r#"
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
function Number($value) { if ([string]$value -match '^\s*(\d+)') { return [int]$Matches[1] }; return $null }
$samples = @(Get-Counter -Counter '\Processor Information(_Total)\% Processor Time' -ErrorAction SilentlyContinue)
$cpu = if ($samples.Count -and $samples[-1].CounterSamples.Count) { [int][Math]::Round($samples[-1].CounterSamples[0].CookedValue) } else { $null }
if ($null -eq $cpu) {
    $perf = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'" -ErrorAction SilentlyContinue
    if ($perf) { $cpu = Number $perf.PercentProcessorTime }
}
$gpuLines = @()
if ($collectGpu) {
    $smi = Get-Command nvidia-smi.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
    if (-not $smi) { $smi = Join-Path $env:SystemRoot 'System32\nvidia-smi.exe' }
    if (Test-Path -LiteralPath $smi) {
        $gpuLines = @(& $smi --query-gpu=index,utilization.gpu,temperature.gpu,memory.used,memory.total --format=csv,noheader,nounits 2>$null)
    }
}
"#;
const REMOTE_MEMORY: &str = r#"$memoryUsed = $null; $memoryTotal = $null
if ($collectMemory) {
    $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
    if ($os -and $os.TotalVisibleMemorySize) {
        $memoryTotal = [long]($os.TotalVisibleMemorySize / 1024)
        $memoryUsed = [long](($os.TotalVisibleMemorySize - $os.FreePhysicalMemory) / 1024)
    }
}
"#;
const REMOTE_END: &str = r#"
[ordered]@{cpu_load=$cpu;cpu_temperature=$cpuTemperature;cpus=$cpus;gpu_lines=$gpuLines;memory_used=$memoryUsed;memory_total=$memoryTotal} | ConvertTo-Json -Depth 5 -Compress
"#;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Sample {
    pub cpu_load: Option<u32>,
    pub cpu_temperature: Option<f64>,
    pub gpu_load: Option<u32>,
    pub gpu_temperature: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cpus: Vec<Cpu>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpus: Vec<Gpu>,
    #[serde(default, skip_serializing)]
    gpu_lines: Vec<String>,
    pub gpu_memory_used: Option<u64>,
    pub gpu_memory_total: Option<u64>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Cpu {
    pub index: u32,
    pub cpu_load: Option<u32>,
    pub cpu_temperature: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Gpu {
    pub index: u32,
    pub gpu_load: Option<u32>,
    pub gpu_temperature: Option<u32>,
    pub gpu_memory_used: Option<u64>,
    pub gpu_memory_total: Option<u64>,
}

// Driver versions may return either integral or fractional readings (e.g. 31.67).
fn gpu_number(raw: &str, limit: f64) -> Option<u32> {
    raw.parse::<f64>().ok().filter(|n| n.is_finite() && (0.0..=limit).contains(n))
        .map(|n| n.round() as u32)
}

fn parse_gpus(lines: impl Iterator<Item = impl AsRef<str>>) -> Vec<Gpu> {
    let mut gpus = Vec::new();
    for line in lines {
        let fields: Vec<_> = line.as_ref().split(',').map(str::trim).collect();
        if fields.len() != 5 { continue; }
        let Ok(index) = fields[0].parse::<u32>() else { continue; };
        if gpus.iter().any(|gpu: &Gpu| gpu.index == index) { continue; }
        gpus.push(Gpu {
            index,
            gpu_load: gpu_number(fields[1], 100.0),
            gpu_temperature: gpu_number(fields[2], 250.0),
            gpu_memory_used: fields[3].parse().ok(),
            gpu_memory_total: fields[4].parse().ok(),
        });
    }
    gpus.sort_by_key(|gpu| gpu.index);
    gpus
}

impl Sample {
    fn aggregate(&mut self) {
        self.gpu_load = self.gpus.iter().filter_map(|g| g.gpu_load).max();
        self.gpu_temperature = self.gpus.iter().filter_map(|g| g.gpu_temperature).max();
        self.gpu_memory_used = self.gpus.iter().map(|g| g.gpu_memory_used).collect::<Option<Vec<_>>>()
            .filter(|v| !v.is_empty()).and_then(|v| v.into_iter().try_fold(0u64, u64::checked_add));
        self.gpu_memory_total = self.gpus.iter().map(|g| g.gpu_memory_total).collect::<Option<Vec<_>>>()
            .filter(|v| !v.is_empty()).and_then(|v| v.into_iter().try_fold(0u64, u64::checked_add));
        if self.cpus.len() == 1 {
            self.cpus[0].cpu_temperature = self.cpu_temperature;
        }
    }
}

pub fn sample(host: &Host, memory: bool, gpu: bool, cpu_temp: bool) -> Result<Sample, String> {
    if let Some(issue) = &host.issue { return Err(issue.clone()); }
    if host.target == "本机" { local(memory, gpu, cpu_temp) } else { remote(host, memory, gpu, cpu_temp) }
}

fn local(memory: bool, gpu: bool, cpu_temp: bool) -> Result<Sample, String> {
    let first = cpu_times().ok_or("无法读取 CPU")?;
    thread::sleep(Duration::from_millis(300));
    let second = cpu_times().ok_or("无法读取 CPU")?;
    let idle = second.0.saturating_sub(first.0);
    let total = second.1.saturating_sub(first.1);
    let cpu = (total > 0).then(|| ((total.saturating_sub(idle) * 100 + total / 2) / total).min(100) as u32);
    let mut sample = Sample { cpu_load: cpu, ..Default::default() };
    if gpu {
        let make_command = |program: &std::ffi::OsStr| {
            let mut cmd = Command::new(program);
            cmd.args(["--query-gpu=index,utilization.gpu,temperature.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"]);
            cmd
        };
        let result = output(make_command("nvidia-smi.exe".as_ref()), Duration::from_secs(5)).or_else(|_| {
            let path = std::path::PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32/nvidia-smi.exe");
            output(make_command(path.as_os_str()), Duration::from_secs(5))
        });
        if let Ok(result) = result {
            if result.status.success() {
                sample.gpus = parse_gpus(String::from_utf8_lossy(&result.stdout).lines());
            }
        }
    }
    let multiple = processor_packages() > 1;
    if multiple || cpu_temp {
        let script = format!("$collectCpuTemp = ${cpu_temp}\n$ProgressPreference='SilentlyContinue'\n{}\n{}\n[ordered]@{{cpu_temperature=$cpuTemperature;cpus=@($cpus)}} | ConvertTo-Json -Depth 5 -Compress", CPU_TOPOLOGY, CPU_TEMPERATURE);
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded_command(&script)]);
        if let Ok(result) = output(cmd, Duration::from_secs(8)) {
            if result.status.success() {
                #[derive(Deserialize)]
                struct Sensors { cpu_temperature: Option<f64>, cpus: Vec<Cpu> }
                if let Ok(sensors) = serde_json::from_slice::<Sensors>(&result.stdout) {
                    sample.cpu_temperature = sensors.cpu_temperature.filter(|v| v.is_finite() && *v >= 0.0 && *v <= 150.0);
                    if multiple { sample.cpus = sensors.cpus; }
                }
            }
        }
    }
    if !multiple { sample.cpus.push(Cpu { index: 0, cpu_load: cpu, cpu_temperature: sample.cpu_temperature }); }
    if memory {
        let mut state = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut state) } != 0 {
            sample.memory_total = Some(state.ullTotalPhys / 1_048_576);
            sample.memory_used = Some(state.ullTotalPhys.saturating_sub(state.ullAvailPhys) / 1_048_576);
        }
    }
    sample.aggregate();
    Ok(sample)
}

// Cache the physical package count, independent of core and logical processor counts.
fn processor_packages() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalProcessorInformationEx(relationship: i32, buffer: *mut std::ffi::c_void, length: *mut u32) -> i32;
        }
        let mut size = 0u32;
        unsafe { GetLogicalProcessorInformationEx(3, std::ptr::null_mut(), &mut size); }
        if size == 0 { return 2; }
        let mut buffer = vec![0u8; size as usize];
        if unsafe { GetLogicalProcessorInformationEx(3, buffer.as_mut_ptr().cast(), &mut size) } == 0 { return 2; }
        let mut offset = 0usize;
        let mut count = 0;
        while offset + 8 <= size as usize {
            let len = u32::from_ne_bytes(buffer[offset + 4..offset + 8].try_into().unwrap()) as usize;
            if len < 8 || offset + len > size as usize { return 2; }
            count += 1; offset += len;
        }
        if count == 0 { 2 } else { count }
    })
}

fn cpu_times() -> Option<(u64, u64)> {
    let mut idle = FILETIME::default(); let mut kernel = FILETIME::default(); let mut user = FILETIME::default();
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 { return None; }
    let ticks = |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    Some((ticks(idle), ticks(kernel).saturating_add(ticks(user))))
}

// Classify in memory only. The snapshot never contains SSH output or arguments.
fn ssh_failure(stderr: &[u8]) -> &'static str {
    let msg = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if msg.contains("could not resolve hostname") { "ssh_dns" }
    else if msg.contains("host key verification failed") || msg.contains("remote host identification has changed") { "ssh_trust" }
    else if msg.contains("permission denied") || msg.contains("no such identity") || msg.contains("load key ") { "ssh_auth" }
    else if msg.contains("connection refused") { "ssh_refused" }
    else if msg.contains("timed out") || msg.contains("no route to host") || msg.contains("network is unreachable") { "ssh_timeout" }
    else { "ssh" }
}

fn remote(host: &Host, memory: bool, gpu: bool, cpu_temp: bool) -> Result<Sample, String> {
    let target = &host.target;
    if crate::config::ssh_target(target).as_ref() != Some(target) {
        return Err("ssh_config".into());
    }
    let mut cmd = Command::new("ssh.exe");
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ConnectionAttempts=1", "-o", "ServerAliveInterval=3", "-o", "ServerAliveCountMax=1", "-o", "TCPKeepAlive=yes", "-o", "CheckHostIP=no"]);
    cmd.args(["-o", "StrictHostKeyChecking=yes", "-o", "ClearAllForwardings=yes"]);
    if host.identity != "默认" {
        cmd.arg("-o").arg("IdentitiesOnly=yes").arg("-i").arg(expand_environment(&host.identity));
    }
    if host.alias != "默认" { cmd.arg("-o").arg(format!("HostKeyAlias={}", host.alias)); }
    if host.port != "0" { cmd.arg("-p").arg(&host.port); }
    let prefix = format!("$collectMemory = ${memory}\n$collectGpu = ${gpu}\n$collectCpuTemp = ${cpu_temp}\n");
    let short_script = format!("{prefix}{REMOTE_START}\n{CPU_TOPOLOGY}\n$cpuTemperature = $null\n{REMOTE_MEMORY}\n{REMOTE_END}");
    let response = if cpu_temp || encoded_command(&short_script).len() > 7000 {
        // Send the longer script over stdin to stay below Windows' command-line limit.
        let script = format!("{prefix}{REMOTE_START}\n{CPU_TOPOLOGY}\n{CPU_TEMPERATURE}\n{REMOTE_MEMORY}\n{REMOTE_END}");
        let bootstrap = "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); $s = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::In.ReadToEnd().Trim())); & ([ScriptBlock]::Create($s))";
        let command = format!("powershell.exe -NoProfile -NonInteractive -EncodedCommand {}", encoded_command(bootstrap));
        cmd.arg("--").arg(target).arg(command);
        output_with_input(cmd, Duration::from_secs(20), Some(STANDARD.encode(script.as_bytes()).as_bytes()))?
    } else {
        let command = format!("powershell.exe -NoProfile -NonInteractive -EncodedCommand {}", encoded_command(&short_script));
        cmd.arg("--").arg(target).arg(command);
        output(cmd, Duration::from_secs(20))?
    };
    if !response.status.success() { return Err(ssh_failure(&response.stderr).into()); }
    let text = String::from_utf8_lossy(&response.stdout);
    let line = text.lines().rev().find(|line| line.trim_start().starts_with('{')).ok_or("远端未返回数据")?;
    let mut sample: Sample = serde_json::from_str(line).map_err(|_| "远端数据格式无效")?;
    sample.cpu_temperature = sample.cpu_temperature.filter(|v| v.is_finite() && *v >= 0.0 && *v <= 150.0);
    sample.cpu_load = sample.cpu_load.filter(|value| *value <= 100);
    sample.gpu_load = sample.gpu_load.filter(|value| *value <= 100);
    sample.gpus = parse_gpus(sample.gpu_lines.iter().map(String::as_str));
    sample.gpu_lines.clear();
    sample.aggregate();
    if sample.memory_total.is_none() && sample.cpu_load.is_none() && sample.cpu_temperature.is_none() && sample.gpu_load.is_none() && sample.gpus.is_empty() && sample.cpus.is_empty() { return Err("远端没有可用数据".into()); }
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

fn encoded_command(script: &str) -> String {
    STANDARD.encode(script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())
}

fn output(command: Command, timeout: Duration) -> Result<Output, String> {
    output_with_input(command, timeout, None)
}

fn drain(pipe: impl Read + Send + 'static, limit: u64) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit as usize { return Err(std::io::Error::other("程序输出过长")); }
        Ok(bytes)
    })
}

fn output_with_input(mut command: Command, timeout: Duration, input: Option<&[u8]>) -> Result<Output, String> {
    let stdin = if input.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut child = command.creation_flags(NO_WINDOW).stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|error| error.to_string())?;
    // Read both streams during execution so a full Windows pipe cannot stall SSH.
    let reader = drain(child.stdout.take().ok_or("无法读取程序输出")?, 1024 * 1024);
    let errors = drain(child.stderr.take().ok_or("无法读取程序错误")?, 256 * 1024);
    // A stalled SSH connection must not block the timeout on a full stdin pipe.
    let writer = input.and_then(|bytes| child.stdin.take().map(|mut pipe| {
        let bytes = bytes.to_vec();
        thread::spawn(move || pipe.write_all(&bytes))
    }));
    let start = Instant::now();
    loop {
        if child.try_wait().map_err(|error| error.to_string())?.is_some() {
            let mut result = child.wait_with_output().map_err(|error| error.to_string())?;
            while !reader.is_finished() || !errors.is_finished() || writer.as_ref().is_some_and(|w| !w.is_finished()) {
                if start.elapsed() >= timeout { return Err("查询超时".into()); }
                thread::sleep(Duration::from_millis(5));
            }
            result.stdout = reader.join().map_err(|_| "读取输出失败")?.map_err(|e|e.to_string())?;
            result.stderr = errors.join().map_err(|_| "读取错误流失败")?.map_err(|e|e.to_string())?;
            if result.status.success() {
                if let Some(writer) = writer {
                    writer.join().map_err(|_| "写入 SSH 输入失败".to_owned())?
                        .map_err(|error| error.to_string())?;
                }
            }
            return Ok(result);
        }
        if start.elapsed() >= timeout { let _ = child.kill(); let _ = child.wait(); return Err("查询超时".into()); }
        thread::sleep(Duration::from_millis(100));
    }
}

// Synthetic sensor rows exercise aggregation without querying hardware.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ssh_destinations_only() {
        for address in ["lab-gpu", "alex@lab-pc", "alex@pc.example.org", "alex@100.100.0.1", "alex@fd00::2"] {
            assert_eq!(crate::config::ssh_target(address).as_deref(), Some(address));
        }
        for address in ["", "未填写", "ssh alex@lab arg", "a@", "a@-G", "a@b:22", "-o", "@name", "a@b@c", "lab;test"] {
            assert!(crate::config::ssh_target(address).is_none());
        }
    }

    #[test]
    fn diagnostics_do_not_include_raw_errors() {
        assert_eq!(ssh_failure(b"Could not resolve hostname example"), "ssh_dns");
        assert_eq!(ssh_failure(b"Host key verification failed."), "ssh_trust");
        assert_eq!(ssh_failure(b"someone: Permission denied (publickey)"), "ssh_auth");
        assert_eq!(ssh_failure(b"Connection refused"), "ssh_refused");
        assert_eq!(ssh_failure(b"Connection timed out"), "ssh_timeout");
        assert_eq!(ssh_failure(b"unexpected private text"), "ssh");
    }

    #[test]
    fn gpu_readings_accept_decimals_and_reject_missing_data() {
        let g = parse_gpus(["0, 4.0, 31.67, 1024, 4096", "1, NaN, N/A, 12, 4096"].into_iter());
        assert_eq!(g[0].gpu_temperature, Some(32));
        assert_eq!(g[0].gpu_load, Some(4));
        assert_eq!(g[1].gpu_temperature, None);
        assert_eq!(g[1].gpu_load, None);
    }

    #[test]
    fn multiple_gpus_preserve_indices_and_sum_complete_memory() {
        let mut sample = Sample {
            gpus: parse_gpus(["1, 72, 81, 4096, 8192", "0, 20, 58, 2048, 4096"].into_iter()),
            ..Default::default()
        };
        sample.aggregate();
        assert_eq!(sample.gpus.iter().map(|g| g.index).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(sample.gpu_load, Some(72));
        assert_eq!(sample.gpu_temperature, Some(81));
        assert_eq!(sample.gpu_memory_used, Some(6144));
        assert_eq!(sample.gpu_memory_total, Some(12288));
    }

    #[test]
    fn missing_gpu_memory_is_not_a_complete_sum() {
        let mut sample = Sample {
            gpus: parse_gpus(["0, 50, 65, 2048, 4096", "1, N/A, 72, N/A, 8192"].into_iter()),
            ..Default::default()
        };
        sample.aggregate();
        assert_eq!(sample.gpu_load, Some(50));
        assert_eq!(sample.gpu_temperature, Some(72));
        assert_eq!(sample.gpu_memory_used, None);
        assert_eq!(sample.gpu_memory_total, Some(12288));
    }

    #[test]
    fn do_not_assign_aggregate_temperature_to_multiple_sockets() {
        let mut sample = Sample {
            cpu_temperature: Some(76.5),
            cpus: vec![Cpu { index: 0, cpu_load: Some(20), ..Default::default() },
                       Cpu { index: 1, cpu_load: Some(60), ..Default::default() }],
            ..Default::default()
        };
        sample.aggregate();
        assert!(sample.cpus.iter().all(|cpu| cpu.cpu_temperature.is_none()));
        sample.cpus.pop();
        sample.aggregate();
        assert_eq!(sample.cpus[0].cpu_temperature, Some(76.5));
    }
}
