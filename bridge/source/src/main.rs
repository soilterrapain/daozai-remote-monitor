#![windows_subsystem = "windows"]

mod collect;
mod config;
mod render;

use config::Config;
use render::HostState;
use std::{collections::HashMap, env, fs, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc}, thread, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, INVALID_HANDLE_VALUE},
    System::{Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
        Threading::{CreateMutexW, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION}},
};

const PLUGIN_ID: &str = "personal.compute-monitor";

fn main() {
    if let Err(error) = run() {
        if let Some(dir) = env::var_os("APPDATA").map(PathBuf::from).map(|path| path.join("Daozai")) {
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(dir.join("compute-plugin-error.log"), error);
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os(); let _ = args.next();
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--app")) { return Err("缺少岛仔程序路径".into()); }
    let app = PathBuf::from(args.next().ok_or("缺少岛仔程序路径")?);
    if !app.is_file() { return Err("找不到岛仔程序".into()); }
    let data = env::var_os("APPDATA").map(PathBuf::from).ok_or("找不到配置目录")?.join("Daozai");
    fs::create_dir_all(&data).map_err(|error| error.to_string())?;

    let name: Vec<u16> = "Local\\DaozaiComputeMonitor".encode_utf16().chain(Some(0)).collect();
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if mutex.is_null() { return Err("无法启动算力采集器".into()); }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(mutex); }
        if !app_running(&app) { let _ = Command::new(&app).stdin(Stdio::null()).spawn(); }
        return Ok(());
    }
    if !app_running(&app) {
        Command::new(&app).stdin(Stdio::null()).spawn().map_err(|error| format!("无法启动岛仔：{error}"))?;
    }
    let record = data.join("local-plugins").join(format!("local-{PLUGIN_ID}.json"));
    let snapshot = data.join("compute-plugin-status.json");
    if !snapshot.exists() { atomic_write(&snapshot, b"{}").map_err(|e| e.to_string())?; }
    let (tx, rx) = mpsc::channel();
    let mut current: Option<Config> = None;
    let mut stop = Arc::new(AtomicBool::new(false));
    let mut generation = 0u64;
    let mut states: HashMap<String, HostState> = HashMap::new();
    let mut last_seen = Instant::now();
    let mut next_config = Instant::now();
    let mut invalid = false;
    let mut next_write = Instant::now();
    loop {
        if Instant::now() >= next_config && app_running(&app) { last_seen = Instant::now(); }
        else if last_seen.elapsed() >= Duration::from_secs(20) { break; }

        if Instant::now() >= next_config {
            next_config = Instant::now() + Duration::from_secs(2);
            match Config::load(&record, &snapshot) {
                Ok(next) if invalid || next != current => {
                    invalid = false;
                    stop.store(true, Ordering::Relaxed);
                    stop = Arc::new(AtomicBool::new(false));
                    generation = generation.wrapping_add(1);
                    states.clear();
                    if let Some(config) = &next {
                        for host in config.hosts.iter().filter(|host| matches!(host.enabled.as_str(), "true" | "detail")).cloned() {
                            let tx = tx.clone(); let stop = stop.clone();
                            let interval = config.interval; let gpu = config.collect_gpu; let memory = config.collect_memory; let cpu_temp = config.collect_cpu_temp; let this_generation = generation;
                            thread::spawn(move || {
                                while !stop.load(Ordering::Relaxed) {
                                    let result = collect::sample(&host, memory, gpu, cpu_temp);
                                    if tx.send((this_generation, host.name.clone(), result)).is_err() { break; }
                                    for _ in 0..interval*2 {
                                        if stop.load(Ordering::Relaxed) { return; }
                                        thread::sleep(Duration::from_millis(500));
                                    }
                                }
                            });
                        }
                    }
                    if next.is_none() { let _ = atomic_write(&snapshot, b"{}"); }
                    current = next;
                    next_write = Instant::now();
                }
                Err(error) if !invalid => {
                    invalid = true;
                    if current.take().is_some() {
                        stop.store(true, Ordering::Relaxed);
                        generation = generation.wrapping_add(1);
                        states.clear();
                    }
                    let _ = atomic_write(&snapshot, br#"{"schema":1,"invalid":true}"#);
                    let _ = fs::write(data.join("compute-plugin-error.log"), error);
                }
                _ => {}
            }
        }
        while let Ok((item_generation, name, result)) = rx.try_recv() {
            if item_generation != generation { continue; }
            let state = states.entry(name).or_default();
            match result {
                Ok(sample) => { state.sample = Some(sample); state.last_success = Some(Instant::now()); state.error = None; }
                Err(error) => state.error = Some(error),
            }
            next_write = Instant::now();
        }
        if Instant::now() >= next_write {
            if let Some(config) = &current {
                if let Ok(bytes) = serde_json::to_vec(&render::snapshot(config, &states)) { let _ = atomic_write(&snapshot, &bytes); }
            }
            next_write = Instant::now() + Duration::from_secs(5);
        }
        thread::sleep(Duration::from_millis(500));
    }
    stop.store(true, Ordering::Relaxed);
    unsafe { CloseHandle(mutex); }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

fn normalize(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase()
}

fn app_running(path: &Path) -> bool {
    let expected = normalize(path);
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE { return false; }
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let len = entry.szExeFile.iter().position(|value| *value == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("daozai.exe") {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut buffer = [0u16; 32768]; let mut len = buffer.len() as u32;
                    if QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) != 0 {
                        found = normalize(Path::new(&String::from_utf16_lossy(&buffer[..len as usize]))) == expected;
                    }
                    CloseHandle(process);
                }
            }
            if found { break; }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        found
    }
}
