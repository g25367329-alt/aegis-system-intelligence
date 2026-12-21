//! Optional NVIDIA telemetry. Unsupported values remain null, never zero-filled.
use serde::{Serialize, Deserialize};
use std::{process::Command, thread, time::{Duration, SystemTime, UNIX_EPOCH}};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub index: u32,
    pub name: String,
    pub utilization_percent: Option<u32>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
    pub temperature_c: Option<i32>,
    pub graphics_mhz: Option<u32>,
    pub memory_mhz: Option<u32>,
    pub power_mw: Option<u32>,
    pub limits: Option<String>,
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

#[cfg(test)]
fn parse(output: &str) -> Option<Vec<Device>> {
    output.lines().filter(|l| !l.trim().is_empty()).map(|l| {
        let v: Vec<_> = l.split(',').map(str::trim).collect();
        if v.len() != 6 || v[1].is_empty() { return None; }
        Some(Device {
            index: v[0].parse().ok()?, name: v[1].to_owned(),
            utilization_percent: v[2].parse::<u32>().ok().filter(|n| *n <= 100),
            memory_used_mib: v[3].parse().ok(), memory_total_mib: v[4].parse().ok(),
            temperature_c: v[5].parse().ok(),graphics_mhz:None,memory_mhz:None,power_mw:None,limits:None,
        })
    }).collect()
}

pub fn background_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW: do not create a console
    }
    command
}

pub fn query() -> Snapshot {
    use nvml_wrapper::{Nvml,enum_wrappers::device::{Clock,TemperatureSensor}};
    static NVML: std::sync::OnceLock<Nvml> = std::sync::OnceLock::new();
    if NVML.get().is_none(){
        let Ok(api)=Nvml::init() else{return Snapshot::status("unavailable")};
        let _=NVML.set(api);
    }
    let api=NVML.get().unwrap();
    let Ok(count)=api.device_count() else{return Snapshot::status("error")};
    let mut result=Snapshot::status("ok");
    for index in 0..count {
        let Ok(dev)=api.device_by_index(index) else{continue};
        let mem=dev.memory_info().ok();
        result.devices.push(Device{
            index,name:dev.name().unwrap_or_else(|_|format!("NVIDIA {index}")),
            utilization_percent:dev.utilization_rates().ok().map(|r|r.gpu),
            memory_used_mib:mem.as_ref().map(|m|m.used/1048576),
            memory_total_mib:mem.as_ref().map(|m|m.total/1048576),
            temperature_c:dev.temperature(TemperatureSensor::Gpu).ok().map(|t|t as i32),
            graphics_mhz:dev.clock_info(Clock::Graphics).ok(),memory_mhz:dev.clock_info(Clock::Memory).ok(),
            power_mw:dev.power_usage().ok(),
            limits:dev.current_throttle_reasons().ok().map(|r|if r.is_empty(){"None".into()}else{format!("{r:?}")}),
        });
    }
    if result.devices.is_empty(){result.status=if count==0{"no_devices"}else{"error"}.into();}
    result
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
        thread::sleep(Duration::from_secs(2));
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
