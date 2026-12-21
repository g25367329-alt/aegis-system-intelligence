//! Optional NVIDIA telemetry. Unsupported values remain null, never zero-filled.
use serde::{Serialize, Deserialize};
use std::{process::{Command, Stdio}, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub index: u32,
    pub name: String,
    pub utilization_percent: Option<u32>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
    pub temperature_c: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub status: String,
    pub timestamp_ms: u64,
    pub devices: Vec<Device>,
}
impl Snapshot {
    pub fn status(status: &'static str) -> Self {
        Self { status: status.into(), timestamp_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64, devices: vec![] }
    }
}

fn parse(output: &str) -> Option<Vec<Device>> {
    output.lines().filter(|l| !l.trim().is_empty()).map(|l| {
        let v: Vec<_> = l.split(',').map(str::trim).collect();
        if v.len() != 6 || v[1].is_empty() { return None; }
        Some(Device {
            index: v[0].parse().ok()?, name: v[1].to_owned(),
            utilization_percent: v[2].parse::<u32>().ok().filter(|n| *n <= 100),
            memory_used_mib: v[3].parse().ok(), memory_total_mib: v[4].parse().ok(),
            temperature_c: v[5].parse().ok(),
        })
    }).collect()
}

fn background_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW: do not create a console
    }
    command
}

pub fn query() -> Snapshot {
    let child = background_command("nvidia-smi")
        .args(["--query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu",
               "--format=csv,noheader,nounits"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Snapshot::status("unavailable"),
        Err(_) => return Snapshot::status("error"),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(Some(_)) => return Snapshot::status("error"),
            Ok(None) if start.elapsed() < Duration::from_secs(3) => thread::sleep(Duration::from_millis(25)),
            _ => { let _ = child.kill(); let _ = child.wait(); return Snapshot::status("timeout"); }
        }
    }
    let Ok(output) = child.wait_with_output() else { return Snapshot::status("error"); };
    let Ok(raw) = std::str::from_utf8(&output.stdout) else { return Snapshot::status("error"); };
    match parse(raw) {
        Some(devices) if !devices.is_empty() => Snapshot { devices, ..Snapshot::status("ok") },
        Some(_) => Snapshot::status("no_devices"),
        None => Snapshot::status("error"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn multiple_devices_and_missing_fields() {
        let d = parse("0, NVIDIA RTX 3060, 27, 2048, 6144, 55\n1, NVIDIA A100, [N/A], 0, 40960, [N/A]").unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].memory_total_mib, Some(6144));
        assert_eq!(d[1].utilization_percent, None);
        assert_eq!(d[1].temperature_c, None);
    }
    #[test] fn malformed_and_empty() {
        assert!(parse("driver error").is_none());
        assert_eq!(parse("").unwrap().len(), 0);
        assert_eq!(parse("0, GPU, 104, 0, 100, 30").unwrap()[0].utilization_percent, None);
    }
}

use std::sync::{Arc, Mutex};
pub type Monitor = Arc<Mutex<Snapshot>>;

pub fn monitor() -> Monitor {
    let state = Arc::new(Mutex::new(Snapshot::status("initializing")));
    let worker = Arc::downgrade(&state);
    thread::spawn(move || loop {
        let reading = query();
        let Some(target) = worker.upgrade() else { break };
        if let Ok(mut snapshot) = target.lock() { *snapshot = reading; }
        drop(target);
        thread::sleep(Duration::from_secs(5));
    });
    state
}

pub fn read(state: &Monitor, now: u64) -> Option<Snapshot> {
    let snapshot = state.lock().ok()?;
    if now.saturating_sub(snapshot.timestamp_ms) > 15_000 { return None; }
    Some(snapshot.clone())
}

#[cfg(all(test, windows))]
#[test]
fn windows_child_has_no_console() {
    let result = background_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command",
          "Add-Type -Name Console -Namespace Aegis -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern IntPtr GetConsoleWindow();'; if ([Aegis.Console]::GetConsoleWindow() -ne [IntPtr]::Zero) { exit 9 }"])
        .output().expect("launch hidden test child");
    assert!(result.status.success(), "child acquired a console: {:?}", result);
}
