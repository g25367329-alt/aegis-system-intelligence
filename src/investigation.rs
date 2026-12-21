//! Bounded, local incident evidence. Observations are not causal attribution.
use crate::{model::{Sample,Process}, diagnosis};
use serde::Serialize;
use std::{path::{Path,PathBuf}, io::{self,Write}, fs, collections::BTreeMap};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Slot { Baseline, Incident }
#[derive(Clone,Default)]
pub struct Lab {
    pub baseline: Vec<Sample>,
    pub incident: Vec<Sample>,
    pub recording: Option<(Slot,usize,Vec<Sample>)>,
}
impl Lab {
    pub fn save(&mut self, slot:Slot, samples:Vec<Sample>) {
        let samples=samples.into_iter().rev().take(120).collect::<Vec<_>>().into_iter().rev().collect();
        match slot { Slot::Baseline=>self.baseline=samples,Slot::Incident=>self.incident=samples }
    }
    pub fn start(&mut self,slot:Slot,count:usize) { self.recording=Some((slot,count.clamp(1,120),vec![])); }
    pub fn ingest(&mut self,s:&Sample) {
        let done=if let Some((_,n,samples))=self.recording.as_mut() {samples.push(s.clone());samples.len()>=*n}else{false};
        if done { self.finish(); }
    }
    pub fn finish(&mut self) {
        if let Some((slot,_,samples))=self.recording.take() {if !samples.is_empty(){self.save(slot,samples)}}
    }
}
#[derive(Clone,Debug,Serialize)]
pub struct Candidate {pub pid:u32,pub name:String,pub appearances:usize,pub peak_cpu:f32,pub peak_rss:u64}
#[derive(Clone,Debug,Serialize)]
pub struct Evidence {
    pub samples:usize,pub duration_ms:u64,pub cpu_p95:Option<f64>,pub cpu_peak:Option<f64>,
    pub ram_peak:Option<f64>,pub events:usize,pub cpu_peak_at:Option<u64>,
    pub peak_processes:Vec<Process>,pub candidates:Vec<Candidate>,pub findings:Vec<diagnosis::Finding>,
}
fn percentile(mut values:Vec<f64>, p:f64)->Option<f64>{
    values.retain(|v|v.is_finite());values.sort_by(f64::total_cmp);
    if values.is_empty(){None}else{Some(values[((values.len() as f64*p).ceil() as usize).saturating_sub(1).min(values.len()-1)])}
}
pub fn analyze(samples:&[Sample])->Evidence {
    let peak=samples.iter().filter(|s|s.cpu_percent.is_finite()).max_by(|a,b|a.cpu_percent.total_cmp(&b.cpu_percent));
    let mut candidates:BTreeMap<(u32,String),Candidate>=BTreeMap::new();
    for s in samples {
        for p in &s.processes {
            let c=candidates.entry((p.pid,p.name.clone())).or_insert(Candidate{pid:p.pid,name:p.name.clone(),appearances:0,peak_cpu:0.,peak_rss:0});
            c.appearances+=1;c.peak_cpu=c.peak_cpu.max(p.cpu_percent);c.peak_rss=c.peak_rss.max(p.memory_bytes);
        }
    }
    let mut candidates:Vec<_>=candidates.into_values().collect();candidates.sort_by(|a,b|b.peak_cpu.total_cmp(&a.peak_cpu));candidates.truncate(10);
    let mut peak_processes=peak.map(|s|s.processes.clone()).unwrap_or_default();peak_processes.sort_by(|a,b|b.cpu_percent.total_cmp(&a.cpu_percent));peak_processes.truncate(5);
    let mut findings=Vec::new();
    for n in 5..=samples.len() {
        for f in diagnosis::analyze(&samples[..n]).findings {
            if !findings.iter().any(|old:&diagnosis::Finding|old.metric==f.metric){findings.push(f);}
        }
    }
    Evidence{samples:samples.len(),duration_ms:samples.last().zip(samples.first()).map(|(b,a)|b.timestamp_ms.saturating_sub(a.timestamp_ms)).unwrap_or(0),
        cpu_p95:percentile(samples.iter().map(|s|s.cpu_percent as f64).collect(),0.95),
        cpu_peak:peak.map(|s|s.cpu_percent as f64),ram_peak:percentile(samples.iter().filter(|s|s.memory_total_bytes>0).map(Sample::memory_percent).collect(),1.),
        events:samples.iter().map(|s|s.events.len()).sum(),cpu_peak_at:peak.map(|s|s.timestamp_ms),peak_processes,candidates,findings}
}
pub fn value(v:Option<f64>)->String{v.map(|x|format!("{x:.1}%")).unwrap_or("N/A".into())}
pub fn delta(a:Option<f64>,b:Option<f64>)->String{a.zip(b).map(|(a,b)|format!("{:+.1} pp",b-a)).unwrap_or("N/A".into())}
pub fn export(dir:&Path,lab:&Lab)->io::Result<PathBuf>{
    if lab.baseline.is_empty() || lab.incident.is_empty(){return Err(io::Error::new(io::ErrorKind::InvalidInput,"Capture both windows first"))}
    fs::create_dir_all(dir)?;
    let timestamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let path=dir.join(format!("aegis-{timestamp}"));fs::create_dir(&path)?;
    let result=(||->io::Result<()>{
        for (name,samples) in [("baseline",&lab.baseline),("incident",&lab.incident)] {
            let mut file=fs::File::create(path.join(format!("{name}.jsonl")))?;
            for s in samples {crate::session::write_sample(&mut file,s).map_err(io::Error::other)?;}
        }
        let a=analyze(&lab.baseline);let b=analyze(&lab.incident);
        let mut report=fs::File::create(path.join("report.md"))?;
        writeln!(report,"# AEGIS incident comparison\n\nLocal evidence. Process observations are not proof of cause. CPU process usage is per logical core; system CPU is aggregate.\n\n| Metric | Baseline | Incident | Delta |\n|---|---:|---:|---:|\n| CPU P95 | {} | {} | {} |\n| RAM peak | {} | {} | {} |\n| Samples | {} | {} | — |\n| Events | {} | {} | — |",value(a.cpu_p95),value(b.cpu_p95),delta(a.cpu_p95,b.cpu_p95),value(a.ram_peak),value(b.ram_peak),delta(a.ram_peak,b.ram_peak),a.samples,b.samples,a.events,b.events)?;
        for (name,e) in [("Baseline",&a),("Incident",&b)] {writeln!(report,"\n## {name}\nDuration: {:.1} seconds\nCPU peak: {}\n",e.duration_ms as f64/1000.,value(e.cpu_peak))?;for f in &e.findings {writeln!(report,"- {}: {} — {}",f.metric,f.evidence,f.suggestion)?;}for p in &e.candidates {writeln!(report,"- PID {}: {:?}, peak CPU {:.1}%, observed in {} samples",p.pid,p.name,p.peak_cpu,p.appearances)?;}}
        let mut file=fs::File::create(path.join("evidence.json"))?;serde_json::to_writer_pretty(&mut file,&serde_json::json!({"baseline":a,"incident":b})).map_err(io::Error::other)?;
        Ok(())
    })();
    if let Err(e)=result {let _=fs::remove_dir_all(&path);return Err(e)}
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn recording_and_missing_data(){
        let mut s=crate::collector::Collector::new(1).sample(); s.memory_total_bytes=0;s.cpu_percent=10.;
        let mut lab=Lab::default();lab.start(Slot::Baseline,2);lab.ingest(&s);assert!(lab.baseline.is_empty());lab.ingest(&s);assert!(lab.recording.is_none());
        s.cpu_percent=90.;lab.start(Slot::Incident,1);lab.ingest(&s);
        assert_eq!(analyze(&lab.baseline).ram_peak,None);assert_eq!(delta(analyze(&lab.baseline).cpu_p95,analyze(&lab.incident).cpu_p95),"+80.0 pp");
        assert_eq!(analyze(&[]).cpu_p95,None);
    }
    #[test] fn real_export(){
        let s=crate::collector::Collector::new(1).sample();let mut lab=Lab::default();lab.save(Slot::Baseline,vec![s.clone()]);lab.save(Slot::Incident,vec![s]);
        let dir=std::env::temp_dir().join(format!("aegis-test-{}",std::process::id()));let path=export(&dir,&lab).unwrap();
        for f in ["report.md","evidence.json","baseline.jsonl","incident.jsonl"]{assert!(path.join(f).metadata().unwrap().len()>0);}
        fs::remove_dir_all(path).unwrap();
    }
}
