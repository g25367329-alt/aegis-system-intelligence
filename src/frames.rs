//! Present intervals per process and swap chain. No mixing different render streams.
use std::{collections::BTreeMap,io::Read};
#[derive(Clone,Debug)]
pub struct Run {
    pub times:Vec<Option<f64>>,pub context:Vec<String>,pub stream:String, pub ms:Vec<f64>,pub fps:f64,pub low1:Option<f64>,pub low01:Option<f64>,
    pub p99:f64,pub stalls:usize,pub threshold:f64,pub ignored:usize,
}
pub fn parse(input:impl Read)->Result<Run,String>{
    let mut csv=csv::ReaderBuilder::new().trim(csv::Trim::All).from_reader(input);
    let h=csv.headers().map_err(|e|e.to_string())?.clone();
    let col=|key:&str|h.iter().position(|v|v.eq_ignore_ascii_case(key));
    let frame=col("MsBetweenPresents").or_else(||col("FrameTime")).or_else(||col("CPUFrameTime")).ok_or("Expected PresentMon MsBetweenPresents or CPUFrameTime")?;
    let mut streams=BTreeMap::<String,Vec<(f64,Option<f64>)>>::new();
    let mut total=0;
    for row in csv.records(){
        let r=row.map_err(|e|e.to_string())?;
        total+=1;
        if total>1_000_000{return Err("Capture exceeds one million rows".into())}
        let field=|k:&str|col(k).and_then(|i|r.get(i)).unwrap_or("?");
        let key=format!("{} / PID {} / {}",field("Application"),field("ProcessID"),field("SwapChainAddress"));
        let Some(v)=r.get(frame).and_then(|s|s.parse::<f64>().ok()).filter(|v|v.is_finite()&&*v>0.&&*v<=600000.) else{continue};
        let time=field("CPUStartQPCTime").parse::<f64>().or_else(|_|field("CPUStartQPCTimeInMs").parse::<f64>()).ok().filter(|v|v.is_finite()&&*v>=0.);
        streams.entry(key).or_default().push((v,time));
    }
    let (stream,ms)=streams.into_iter().max_by_key(|(_,v)|v.len()).ok_or("No usable frames. Check PID, permissions and rendering activity.")?;
    let (ms,times):(Vec<_>,Vec<_>)=ms.into_iter().unzip();
    let n=ms.len();
    let mut sorted=ms.clone();sorted.sort_by(f64::total_cmp);
    let rate=|slice:&[f64]|1000.*slice.len() as f64/slice.iter().sum::<f64>();
    let low=|d:usize|if n<d{None}else{Some(rate(&sorted[n-n.div_ceil(d)..]))};
    let threshold=(sorted[n/2]*2.).max(33.333);
    Ok(Run{times,context:vec![],stream,fps:rate(&ms),low1:low(100),low01:low(1000),p99:sorted[(n*99).div_ceil(100)-1],
        stalls:ms.iter().filter(|v|**v>threshold).count(),threshold,ms,ignored:total-n})
}
pub fn load(p:&std::path::Path)->Result<Run,String>{
    let f=std::fs::File::open(p).map_err(|e|e.to_string())?;
    if f.metadata().map_err(|e|e.to_string())?.len()>128*1024*1024{return Err("Limit: 128 MiB".into())}
    parse(f)
}

#[cfg(windows)]
pub fn capture(pid:u32,seconds:u32)->Result<Run,String>{
    use std::{time::{Duration,Instant},process::Stdio};
    let exe=std::env::current_exe().map_err(|e|e.to_string())?.with_file_name("PresentMon.exe");
    let session=format!("AEGIS-{}-{}",std::process::id(),pid);
    let folder=std::env::temp_dir().join(format!("{}-{}",session,std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    std::fs::create_dir(&folder).map_err(|e|e.to_string())?;
    let file=folder.join("frames.csv");
    let result=(||{
        let mut cmd=crate::gpu::background_command(exe.to_str().ok_or("Invalid executable path")?);
        cmd.args(["--process_id",&pid.to_string(),"--session_name",&session,"--timed",&seconds.to_string(),"--terminate_after_timed","--qpc_time_ms","--output_file"]).arg(&file)
           .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child=cmd.spawn().map_err(|e|format!("PresentMon.exe: {e}"))?;
        let start=Instant::now();
        loop{
            match child.try_wait(){
                Ok(Some(s)) if s.success()=>break,
                Ok(Some(s))=>return Err(format!("PresentMon exited {s}. Check Windows trace permissions.")),
                Ok(None) if start.elapsed()<Duration::from_secs(seconds as u64+15)=>std::thread::sleep(Duration::from_millis(150)),
                _=>{let _=child.kill();let _=child.wait();return Err("PresentMon timed out".into())}
            }
        }
        load(&file)
    })();
    let _=std::fs::remove_file(file);let _=std::fs::remove_dir(folder);
    result
}
#[cfg(windows)]
pub fn trace(events:std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>)->Result<(),String>{
    use ferrisetw::{provider::Provider,trace::*,EventRecord,schema_locator::SchemaLocator,parser::Parser};
    let start=std::time::Instant::now();
    #[cfg(test)] let check=events.clone();
    let provider=Provider::by_guid(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716).any(0x10)
        .add_callback(move |record:&EventRecord,loc:&SchemaLocator|{
            let action=match record.event_id(){1=>"Started",2=>"Exited",_=>return};
            let Ok(schema)=loc.event_schema(record) else{return};
            let parser=Parser::create(record,&schema);
            if let Ok(pid)=parser.try_parse::<u32>("ProcessID"){
                if let Ok(mut q)=events.lock(){
                    if q.len()>=256{q.pop_back();}
                    q.push_front(format!("+{:6.2}s     {action}     PID {pid}",start.elapsed().as_secs_f64()));
                }
            }
        }).build();
    let t=UserTrace::new().named(format!("AEGIS-Processes-{}",std::process::id())).enable(provider).start_and_process().map_err(|e|format!("{e:?}"))?;
    #[cfg(test)]
    {
        let mut child=crate::gpu::background_command("where.exe").arg("where.exe").spawn().unwrap();
        let pid=child.id();child.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(4));
        let q=check.lock().unwrap();
        for action in ["Started","Exited"]{
            assert!(q.iter().any(|e|e.contains(action)&&e.ends_with(&format!("PID {pid}"))),"Missing {action} for test PID {pid}");
        }
    }
    #[cfg(not(test))]
    std::thread::sleep(std::time::Duration::from_secs(30));
    t.stop().map_err(|e|format!("{e:?}"))?;
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn separate_streams(){
        let r=parse(&b"Application,ProcessID,SwapChainAddress,MsBetweenPresents\na,1,x,10\na,1,y,90\na,1,x,10\na,1,x,60\na,1,x,NaN\n"[..]).unwrap();
        assert_eq!((r.ms.len(),r.stalls,r.ignored),(3,1,2));assert_eq!(r.low1,None);assert_eq!(r.p99,60.);
    }
    #[test]fn tail_rates(){
        let data=format!("CPUFrameTime\n{}100\n","10\n".repeat(999));let r=parse(data.as_bytes()).unwrap();
        assert_eq!(r.low01,Some(10.));assert!((r.low1.unwrap()-1000./19.).abs()<0.001);
        assert!(parse(&b"bad\n1"[..]).is_err());assert!(parse(&b"MsBetweenPresents\n0\nN/A"[..]).is_err());
    }
}

#[cfg(all(test,windows))]
#[test]
fn etw_lifecycle(){
    trace(Default::default()).unwrap();
}

#[cfg(windows)]
pub fn epoch_offset()->Option<f64>{
    #[link(name="kernel32")]
    extern "system" {fn QueryPerformanceCounter(v:*mut i64)->i32;fn QueryPerformanceFrequency(v:*mut i64)->i32;}
    let (mut counter,mut freq)=(0i64,0i64);
    // Both calls write exactly one LARGE_INTEGER to valid stack storage.
    unsafe{if QueryPerformanceFrequency(&mut freq)==0||freq<=0||QueryPerformanceCounter(&mut counter)==0{return None}}
    Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64()*1000.-counter as f64*1000./freq as f64)
}
impl Run{
    pub fn align(&mut self,offset:f64,history:&[crate::model::Sample]){
        self.context.clear();
        let mut peaks:Vec<_>=self.ms.iter().enumerate().filter(|(_,ms)|**ms>self.threshold).collect();
        peaks.sort_by(|a,b|b.1.total_cmp(a.1));
        for (i,ms) in peaks.into_iter().take(8){
            let Some(time)=self.times[i] else{continue};
            let ts=(time+offset).round() as u64;
            let Some(s)=history.iter().min_by_key(|s|s.timestamp_ms.abs_diff(ts)).filter(|s|s.timestamp_ms.abs_diff(ts)<=1250) else{continue};
            let gpu=s.gpu.as_ref().filter(|g|g.timestamp_ms.abs_diff(ts)<=2500).and_then(|g|g.devices.iter().find(|d|d.index==0)).and_then(|d|d.utilization_percent).map(|p|format!("{p}%")).unwrap_or("N/A".into());
            let ram=if s.memory_total_bytes>0{format!("{:.1}%",s.memory_percent())}else{"N/A".into()};
            self.context.push(format!("Frame {i}    {ms:.1} ms    CPU {:.1}%    RAM {ram}    GPU 0 {gpu}    host gap {} ms",s.cpu_percent,s.timestamp_ms.abs_diff(ts)));
        }
    }
}
#[test]
fn alignment_ignores_stale_host_samples(){
    let mut r=parse(&b"MsBetweenPresents,CPUStartQPCTime\n10,10\n10,20\n80,100\n"[..]).unwrap();
    let mut s=crate::collector::Collector::new(1).sample();s.timestamp_ms=10100;
    r.align(10000.,&[s.clone()]);assert_eq!(r.context.len(),1);
    r.align(20000.,&[s]);assert!(r.context.is_empty());
}
