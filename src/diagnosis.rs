//! Evidence-based indicators, not root-cause attribution.
use crate::model::Sample;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Finding {
    pub metric: &'static str,
    pub severity: &'static str,
    pub evidence: String,
    pub suggestion: &'static str,
}
#[derive(Debug, Clone, Serialize)]
pub struct Diagnosis {
    pub status: &'static str,
    pub sample_count: usize,
    pub findings: Vec<Finding>,
}

pub fn analyze(samples: &[Sample]) -> Diagnosis {
    let n = samples.len().min(12);
    if n < 5 {
        return Diagnosis { status: "warming_up", sample_count: n, findings: vec![] };
    }
    let recent = &samples[samples.len()-n..];
    let mut findings = Vec::new();
    let cpu = recent.iter().filter(|s| s.cpu_percent >= 90.0).count();
    let mem = recent.iter().filter(|s| s.memory_total_bytes > 0 && s.memory_percent() >= 90.0).count();
    // Require at least 75% of the window, not a single transient spike.
    if cpu * 4 >= n * 3 {
        findings.push(Finding { metric: "cpu", severity: "high", evidence: format!("{cpu}/{n} samples at or above 90% aggregate CPU"),
            suggestion: "Inspect CPU-ranked processes; aggregate saturation does not identify a causal process." });
    }
    if mem * 4 >= n * 3 {
        findings.push(Finding { metric: "memory", severity: "high", evidence: format!("{mem}/{n} samples at or above 90% reported RAM use"),
            suggestion: "Inspect working sets and swap activity; cached memory can influence reported usage." });
    }
    let last = recent.last().unwrap();
    // Each hardware poll contributes at most once regardless of host sample rate.
    if let Some(latest) = last.gpu.as_ref().filter(|g| g.status == "ok") {
        for device in &latest.devices {
            let mut polls = std::collections::BTreeMap::new();
            for g in recent.iter().filter_map(|s|s.gpu.as_ref()).filter(|g|g.status=="ok") {
                if let Some(d) = g.devices.iter().find(|d| d.index==device.index && d.name==device.name) {
                    polls.insert(g.timestamp_ms,d);
                }
            }
            if polls.len() < 2 { continue; }
            let pair: Vec<_> = polls.values().rev().take(2).collect();
            if pair.iter().all(|d| d.utilization_percent.is_some_and(|x|x>=95)) {
                findings.push(Finding { metric:"gpu", severity:"high",
                    evidence:format!("GPU {} at 95% load or higher for two polls",device.index),
                    suggestion:"Check frame times or compute throughput alongside GPU utilization." });
            }
            if pair.iter().all(|d| d.memory_used_mib.zip(d.memory_total_mib).is_some_and(|(u,t)| t>0 && u as f64/t as f64>=0.95)) {
                findings.push(Finding { metric:"vram", severity:"warning",
                    evidence:format!("GPU {} at 95% VRAM allocation or higher for two polls",device.index),
                    suggestion:"Inspect per-application allocation and correlate with stalls." });
            }
        }
    }
    let low: Vec<_> = last.volumes.iter().filter(|v| v.total_bytes > 0 && v.available_bytes as f64 / v.total_bytes as f64 <= 0.05).collect();
    if !low.is_empty() {
        findings.push(Finding { metric: "storage", severity: "warning", evidence: format!("{} visible volume(s) with 5% or less free capacity", low.len()),
            suggestion: "Review free disk space. This is a capacity indicator, not measured disk latency." });
    }
    Diagnosis { status: if findings.is_empty() {"no_rule_triggered"} else {"indicators_detected"}, sample_count: n, findings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collector::Collector;
    #[test] fn sustained_signal_and_warmup() {
        let mut s = Collector::new(1).sample();
        s.cpu_percent = 99.0; s.memory_total_bytes = 100; s.memory_used_bytes = 95; s.volumes.clear();
        assert_eq!(analyze(&[s.clone()]).status, "warming_up");
        let mut samples = vec![s.clone(); 8];
        samples[0].cpu_percent = 0.0; samples[1].cpu_percent = 20.0;
        assert_eq!(analyze(&samples).findings.len(), 2);
        samples[2].cpu_percent = 10.0;
        assert!(!analyze(&samples).findings.iter().any(|f| f.metric == "cpu"));
    }
    #[test] fn zero_capacity_not_pressure() {
        let mut s = Collector::new(1).sample();
        s.cpu_percent = 5.0; s.memory_total_bytes = 0; s.memory_used_bytes = 0;
        s.volumes = vec![crate::model::Volume { name:"unknown".into(), total_bytes:0, available_bytes:0 }];
        assert_eq!(analyze(&vec![s; 5]).status, "no_rule_triggered");
    }
}

#[test]
fn gpu_pressure_requires_distinct_polls_and_survives_replay() {
    let mut s = crate::collector::Collector::new(1).sample();
    s.gpu = Some(serde_json::from_str(r#"{"status":"ok","timestamp_ms":100,"devices":[{"index":0,"name":"fixture","memory_used_mib":97,"memory_total_mib":100,"utilization_percent":98,"temperature_c":70}]}"#).unwrap());
    let mut samples = vec![s; 6];
    assert!(!analyze(&samples).findings.iter().any(|f| f.metric=="gpu"));
    samples[5].gpu.as_mut().unwrap().timestamp_ms = 5100;
    for key in ["gpu","vram"] {
        assert!(analyze(&samples).findings.iter().any(|f| f.metric==key));
    }
    let mut recording = Vec::new();
    for s in &samples { crate::session::write_sample(&mut recording,s).unwrap(); }
    let stats = crate::session::summarize(&recording[..]).unwrap();
    assert_eq!(stats.gpu_polls, 2);
    assert_eq!(stats.peak_temperature_c, Some(70));
}
