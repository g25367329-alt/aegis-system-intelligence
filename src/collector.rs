use crate::{anomaly::Detector, model::{Process, Sample, Volume}};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Disks, Networks, System};

pub struct Collector {
    system: System,
    networks: Networks,
    disks: Disks,
    previous: Instant,
    cpu: Detector,
    memory: Detector,
    network: Detector,
    top: usize,
}

impl Collector {
    pub fn new(top: usize) -> Self {
        let system = System::new_all();
        let networks = Networks::new_with_refreshed_list();
        let disks = Disks::new_with_refreshed_list();
        Self {
            system, networks, disks, previous: Instant::now(),
            cpu: Detector::new(60, 2.0, 3.5),
            memory: Detector::new(60, 1.0, 3.5),
            network: Detector::new(60, 65536.0, 3.5),
            top,
        }
    }
    pub fn sample(&mut self) -> Sample {
        self.system.refresh_all();
        self.networks.refresh();
        self.disks.refresh();
        let now = Instant::now();
        let dt = now.duration_since(self.previous);
        self.previous = now;
        let secs = dt.as_secs_f64().max(0.001);
        let (rx, tx) = self.networks.iter().fold((0u64, 0u64), |(rx, tx), (_, n)| {
            (rx.saturating_add(n.received()), tx.saturating_add(n.transmitted()))
        });
        let mut processes: Vec<_> = self.system.processes().iter().map(|(pid, p)| {
            let disk = p.disk_usage();
            Process {
                pid: pid.as_u32(),
                name: p.name().chars().filter(|c| !c.is_control()).collect(),
                cpu_percent: finite_cpu(p.cpu_usage()),
                memory_bytes: p.memory(),
                read_bytes: disk.read_bytes,
                written_bytes: disk.written_bytes,
            }
        }).collect();
        let process_count = processes.len();
        // Keep top CPU and top memory candidates, then deduplicate. A sleeping
        // memory-heavy process should not disappear from the memory view.
        processes.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes).then(a.pid.cmp(&b.pid)));
        let mut selected: Vec<_> = processes.iter().take(self.top).cloned().collect();
        processes.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent)
            .then(b.memory_bytes.cmp(&a.memory_bytes)).then(a.pid.cmp(&b.pid)));
        for p in processes.into_iter().take(self.top) {
            if !selected.iter().any(|other| other.pid == p.pid) { selected.push(p); }
        }
        selected.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent).then(a.pid.cmp(&b.pid)));
        let volumes = self.disks.iter().map(|d| Volume {
            name: d.name().to_string_lossy().chars().filter(|c| !c.is_control()).collect(),
            total_bytes: d.total_space(), available_bytes: d.available_space(),
        }).collect();
        let mut sample = Sample {
            schema_version: 1,
            timestamp_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            interval_ms: dt.as_millis() as u64,
            cpu_percent: finite_cpu(self.system.global_cpu_info().cpu_usage()).min(100.0),
            memory_total_bytes: self.system.total_memory(),
            memory_used_bytes: self.system.used_memory(),
            swap_total_bytes: self.system.total_swap(),
            swap_used_bytes: self.system.used_swap(),
            network_rx_bps: rx as f64 / secs,
            network_tx_bps: tx as f64 / secs,
            process_count, processes: selected, volumes, gpu: None, events: vec![],
        };
        let cpu = sample.cpu_percent as f64;
        let mem = sample.memory_percent();
        let net = sample.network_rx_bps + sample.network_tx_bps;
        sample.events.extend([
            self.cpu.observe("cpu_percent", cpu),
            self.memory.observe("memory_percent", mem),
            self.network.observe("network_bytes_per_second", net),
        ].into_iter().flatten());
        sample
    }
}

fn finite_cpu(value: f32) -> f32 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonfinite_and_negative_cpu_values() {
        assert_eq!(finite_cpu(f32::NAN), 0.0);
        assert_eq!(finite_cpu(-10.0), 0.0);
        assert_eq!(finite_cpu(150.0), 150.0);
    }
    #[test]
    fn live_sample_invariants() {
        let mut c = Collector::new(5);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let sample = c.sample();
        assert_eq!(sample.schema_version, 1);
        assert!((0.0..=100.0).contains(&sample.cpu_percent));
        assert!(sample.memory_total_bytes > 0);
        assert!(sample.memory_used_bytes <= sample.memory_total_bytes);
        assert!(sample.processes.len() <= 10);
        assert!(sample.network_rx_bps.is_finite());
        assert!(sample.timestamp_ms > 0);
    }
}
