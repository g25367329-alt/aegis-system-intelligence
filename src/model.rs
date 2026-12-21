use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    /// CPU usage in percent of one logical CPU; may exceed 100%.
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub read_bytes: u64,
    pub written_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Volume {
    pub name: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Event {
    pub metric: String,
    pub value: f64,
    pub baseline: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sample {
    pub schema_version: u32,
    pub timestamp_ms: u64,
    pub interval_ms: u64,
    pub cpu_percent: f32,
    pub memory_total_bytes: u64,
    pub memory_used_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub network_rx_bps: f64,
    pub network_tx_bps: f64,
    pub process_count: usize,
    pub processes: Vec<Process>,
    pub volumes: Vec<Volume>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<crate::gpu::Snapshot>,
    pub events: Vec<Event>,
}

impl Sample {
    pub fn memory_percent(&self) -> f64 {
        if self.memory_total_bytes == 0 { 0.0 }
        else { 100.0 * self.memory_used_bytes as f64 / self.memory_total_bytes as f64 }
    }
}
