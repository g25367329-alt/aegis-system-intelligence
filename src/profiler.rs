//! Targeted PID resource profiling, independent of top-process ranking.
use serde::Serialize;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, System};

#[derive(Debug, Clone, Serialize)]
pub struct Point {
    pub timestamp_ms: u64,
    pub elapsed_ms: u64,
    pub cpu_percent: f32,
    pub rss_bytes: u64,
    pub read_bytes: u64,
    pub written_bytes: u64,
}
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub pid: u32,
    pub name: Option<String>,
    pub start_time: Option<u64>,
    pub status: &'static str,
    pub samples: Vec<Point>,
}
pub struct Profiler {
    sys: System,
    report: Report,
    previous: Instant,
    limit: usize,
}
impl Profiler {
    pub fn new(pid: u32, limit: usize) -> Self {
        let mut sys = System::new();
        let found = sys.refresh_process(Pid::from_u32(pid));
        let p = if found { sys.process(Pid::from_u32(pid)) } else { None };
        let report = Report { pid, name: p.map(|x| x.name().to_owned()), start_time: p.map(|x| x.start_time()),
            status: if p.is_some() {"warming_up"} else {"unavailable"}, samples: Vec::new() };
        Self { sys, report, previous: Instant::now(), limit: limit.clamp(1,3600) }
    }
    pub fn poll(&mut self) {
        if matches!(self.report.status, "unavailable" | "exited_or_inaccessible" | "identity_changed") { return; }
        let pid = Pid::from_u32(self.report.pid);
        if !self.sys.refresh_process(pid) {
            self.report.status = "exited_or_inaccessible"; return;
        }
        let Some(p) = self.sys.process(pid) else { self.report.status = "exited_or_inaccessible"; return; };
        if Some(p.start_time()) != self.report.start_time { self.report.status = "identity_changed"; return; }
        let now = Instant::now();
        let elapsed_ms = now.duration_since(self.previous).as_millis() as u64;
        self.previous = now;
        let disk = p.disk_usage();
        let cpu = p.cpu_usage();
        if self.report.samples.len() >= self.limit { self.report.samples.remove(0); }
        self.report.samples.push(Point {
            timestamp_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            elapsed_ms, cpu_percent: if cpu.is_finite() { cpu.max(0.0) } else { 0.0 },
            rss_bytes: p.memory(), read_bytes: disk.read_bytes, written_bytes: disk.written_bytes,
        });
        self.report.status = "ok";
    }
    pub fn report(&self) -> &Report { &self.report }
    pub fn finished(&self) -> bool { matches!(self.report.status, "unavailable" | "exited_or_inaccessible" | "identity_changed") }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn self_profile_is_real_and_bounded() {
        let mut p = Profiler::new(std::process::id(), 1);
        for _ in 0..2 {
            std::thread::sleep(std::time::Duration::from_millis(300)); p.poll();
        }
        let r = p.report();
        assert_eq!(r.status, "ok");
        assert_eq!(r.samples.len(), 1);
        assert!(r.samples[0].rss_bytes > 0);
        assert!(r.samples[0].cpu_percent.is_finite());
        assert!(r.samples[0].elapsed_ms >= 250);
    }
    #[test] fn absent_pid_does_not_invent_samples() {
        let mut p = Profiler::new(u32::MAX, 10); p.poll();
        assert_eq!(p.report().status, "unavailable"); assert!(p.report().samples.is_empty());
    }
}
