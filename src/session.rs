use crate::model::Sample;
use serde::Serialize;
use std::io::{self, BufRead, Write};

pub fn write_sample(mut writer: impl Write, sample: &Sample) -> io::Result<()> {
    serde_json::to_writer(&mut writer, sample).map_err(io::Error::other)?;
    writeln!(writer)
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Summary {
    pub samples: u64,
    pub peak_cpu_percent: f32,
    pub mean_cpu_percent: f64,
    pub peak_memory_percent: f64,
    pub event_count: usize,
    pub first_timestamp_ms: Option<u64>,
    pub last_timestamp_ms: Option<u64>,
}

/// Stream JSON Lines instead of loading an entire recording into memory.
pub fn summarize(reader: impl BufRead) -> io::Result<Summary> {
    let mut result = Summary::default();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() { continue; }
        let s: Sample = serde_json::from_str(&line).map_err(|e| io::Error::new(
            io::ErrorKind::InvalidData, format!("line {}: {e}", index + 1)))?;
        if s.schema_version != 1 || !s.cpu_percent.is_finite() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("line {}: unsupported or invalid sample", index + 1)));
        }
        result.samples += 1;
        result.peak_cpu_percent = result.peak_cpu_percent.max(s.cpu_percent);
        result.mean_cpu_percent += (f64::from(s.cpu_percent) - result.mean_cpu_percent) / result.samples as f64;
        result.peak_memory_percent = result.peak_memory_percent.max(s.memory_percent());
        result.event_count += s.events.len();
        result.first_timestamp_ms.get_or_insert(s.timestamp_ms);
        result.last_timestamp_ms = Some(s.timestamp_ms);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture(cpu: f32, time: u64) -> Sample {
        Sample { schema_version: 1, timestamp_ms: time, interval_ms: 1000, cpu_percent: cpu,
            memory_total_bytes: 100, memory_used_bytes: 75, swap_total_bytes: 0, swap_used_bytes: 0,
            network_rx_bps: 0.0, network_tx_bps: 0.0, process_count: 0,
            processes: vec![], volumes: vec![], events: vec![] }
    }
    #[test]
    fn roundtrip_and_streaming_summary() {
        let mut buf = vec![];
        write_sample(&mut buf, &fixture(10.0, 1000)).unwrap();
        write_sample(&mut buf, &fixture(30.0, 2000)).unwrap();
        let r = summarize(Cursor::new(buf)).unwrap();
        assert_eq!(r.samples, 2);
        assert_eq!(r.mean_cpu_percent, 20.0);
        assert_eq!(r.peak_memory_percent, 75.0);
        assert_eq!(r.last_timestamp_ms, Some(2000));
    }
    #[test]
    fn malformed_lines_report_position() {
        let e = summarize(Cursor::new("\n{}\n")).unwrap_err();
        assert!(e.to_string().contains("line 2"));
    }
    #[test]
    fn empty_recording_is_valid() {
        assert_eq!(summarize(Cursor::new("")).unwrap().samples, 0);
    }
}
