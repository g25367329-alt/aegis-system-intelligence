use aegis::frames;
use egui_plot::{Plot,Line,PlotPoints};
#[derive(Default)]
struct Bench {
    path:String,pid:String,slot:usize,runs:[Option<frames::Run>;2],
    task:Option<std::sync::mpsc::Receiver<Result<frames::Run,String>>>,message:String,
    events:Arc<Mutex<std::collections::VecDeque<String>>>,trace_status:Arc<Mutex<String>>,
}
impl Bench {
    fn launch(&mut self,ctx:egui::Context,work:impl FnOnce()->Result<frames::Run,String>+Send+'static){
        let (tx,rx)=std::sync::mpsc::channel();
        self.task=Some(rx);self.message="Collecting frame data…".into();
        std::thread::spawn(move||{let _=tx.send(work());ctx.request_repaint();});
    }
    fn show(&mut self,ui:&mut egui::Ui,selected:u32,_host:Arc<Mutex<Telemetry>>){
        if let Some(rx)=&self.task{
            match rx.try_recv(){
                Ok(r)=>{self.task=None;match r{Ok(data)=>{self.message=format!("{} intervals · {} rows outside selection",data.ms.len(),data.ignored);self.runs[self.slot]=Some(data)},Err(e)=>self.message=e}},
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.task=None;self.message="Worker stopped".into()},
                _=>{}
            }
        }
        card(ui,|ui|{
            ui.add_enabled_ui(self.task.is_none(),|ui|{
                ui.horizontal(|ui|{
                    ui.label(bold("PresentMon",18.));ui.selectable_value(&mut self.slot,0,"Baseline A");ui.selectable_value(&mut self.slot,1,"Run B");
                    if selected!=0 && ui.button(format!("Use PID {selected}")).clicked(){self.pid=selected.to_string();}
                });
                #[cfg(windows)]
                ui.horizontal(|ui|{
                    ui.add(egui::TextEdit::singleline(&mut self.pid).hint_text("Rendering PID").desired_width(140.));
                    let pid=self.pid.trim().parse::<u32>().unwrap_or(0);
                    if ui.add_enabled(pid>0,egui::Button::new(bold("Capture 30 seconds",14.).color(BG)).fill(MINT)).clicked(){
                        let data=_host.clone();
                        self.launch(ui.ctx().clone(),move||{
                            let mut run=frames::capture(pid,30)?;
                            if let Some(offset)=frames::epoch_offset(){
                                if let Ok(host)=data.lock(){run.align(offset,&host.history);}
                            }
                            Ok(run)
                        });
                    }
                    label(ui,"Windows trace permissions may be required.");
                });
                ui.horizontal(|ui|{
                    ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(ui.available_width()-145.).hint_text("PresentMon CSV path"));
                    if ui.button("Import CSV").clicked(){
                        let path=self.path.trim().trim_matches('"').to_owned();
                        self.launch(ui.ctx().clone(),move||frames::load(std::path::Path::new(&path)));
                    }
                });
            });
            label(ui,&self.message);
        });
        let Some(r)=&self.runs[self.slot] else{card(ui,|ui|{
            ui.label(bold("Measure frame pacing",22.));
            ui.label("Import a PresentMon recording for A, then repeat the same workload for B.");
            label(ui,"Use MsBetweenPresents, FrameTime or CPUFrameTime. The longest stream by frame count is selected.");
        });return};
        let fmt=|v:Option<f64>|v.map(|x|format!("{x:.1}")).unwrap_or("—".into());
        ui.columns(4,|c|{
            for (i,(k,v,d)) in [("AVERAGE FPS",fmt(Some(r.fps)),"Present cadence"),("1% LOW",fmt(r.low1),"Min. 100 frames"),("0.1% LOW",fmt(r.low01),"Min. 1,000 frames"),("P99 FRAME TIME",format!("{:.1} ms",r.p99),"Lower is better")].into_iter().enumerate(){metric(&mut c[i],k,&v,d,None,MINT);}
        });
        card(ui,|ui|{
            ui.label(bold("Frame time  /  ms",18.));label(ui,&format!("{}   ·   {} spikes above {:.1} ms   ·   peak per bucket",r.stream,r.stalls,r.threshold));
            Plot::new("frames").height(215.).include_y(0.).legend(egui_plot::Legend::default()).show(ui,|plot|{
                for (i,run) in self.runs.iter().enumerate(){
                    if let Some(run)=run{
                        let stride=run.ms.len().div_ceil(1600);
                        let pts:PlotPoints=run.ms.chunks(stride).enumerate().map(|(j,chunk)|[(j*stride) as f64,chunk.iter().copied().fold(0.,f64::max)]).collect();
                        plot.line(Line::new(pts).name(if i==0{"A"}else{"B"}).color(if i==0{BLUE}else{MINT}));
                    }
                }
            });
            label(ui,"X = frame index. Drag to pan, Ctrl + wheel to zoom, double-click to reset.");
        });
        if !r.context.is_empty(){card(ui,|ui|{
            ui.label(bold("Longest spikes  /  nearby host readings",17.));
            label(ui,"CPU frame start · GPU 0 within 2.5 seconds · timing alone cannot establish cause.");
            for row in &r.context{ui.label(row);}
        });}
        if let [Some(a),Some(b)]=&self.runs{
            card(ui,|ui|{
                ui.label(bold("Benchmark   /   B minus A",17.));
                ui.label(format!("FPS {:+.1}      P99 {:+.2} ms      Spike rate {:+.2} pp",b.fps-a.fps,b.p99-a.p99,100.*(b.stalls as f64/b.ms.len() as f64-a.stalls as f64/a.ms.len() as f64)));
                label(ui,&format!("A  {}    ·    B  {}",a.stream,b.stream));
                if ui.button("Copy comparison").clicked(){ui.ctx().copy_text(format!("Stream\tFPS\t1% low\t0.1% low\tP99 ms\n{}",[a,b].iter().map(|r|format!("{}\t{:.2}\t{}\t{}\t{:.2}",r.stream,r.fps,fmt(r.low1),fmt(r.low01),r.p99)).collect::<Vec<_>>().join("\n")));}
            });
        }
    }
    fn timeline(&mut self,ui:&mut egui::Ui,h:&[Sample]){
        graph(ui,h);
        card(ui,|ui|{
            ui.label(bold("Windows process events",17.));
            #[cfg(windows)]
            {
                let status=self.trace_status.lock().unwrap().clone();
                if ui.add_enabled(status!="Recording",egui::Button::new("Trace 30 seconds")).clicked(){
                    let state=self.trace_status.clone();*state.lock().unwrap()="Recording".into();
                    let events=self.events.clone();events.lock().unwrap().clear();let ctx=ui.ctx().clone();
                    std::thread::spawn(move||{
                        let result=frames::trace(events);
                        *state.lock().unwrap()=match result{Ok(())=>"Finished".into(),Err(e)=>format!("ETW unavailable. Check trace permissions. {e}")};ctx.request_repaint();
                    });
                }
                label(ui,&status);
            }
            #[cfg(not(windows))]
            label(ui,"ETW capture requires Windows.");
            label(ui,"Latest 256 start/exit events · time relative to trace start");
            for e in self.events.lock().unwrap().iter(){ui.monospace(e);}
        });
    }
}
fn graph(ui:&mut egui::Ui,h:&[Sample]){
    let end=h.last().map(|s|s.timestamp_ms).unwrap_or_default();
    card(ui,|ui|{
        ui.horizontal(|ui|{ui.label(bold("System timeline",17.));label(ui,"Seconds from latest sample   /   %");});
        Plot::new("resources").height(178.).include_y(0.).include_y(100.).legend(egui_plot::Legend::default()).show(ui,|plot|{
            for (idx,name,col) in [(0,"CPU",MINT),(1,"RAM",BLUE),(2,"GPU 0",Color32::from_rgb(205,154,255)),(3,"VRAM 0",Color32::from_rgb(255,186,108))]{
                let pts:Vec<[f64;2]>=h.iter().filter_map(|s|{
                    let gpu=s.gpu.as_ref().and_then(|g|g.devices.iter().find(|d|d.index==0));
                    let v=match idx{0=>s.cpu_percent as f64,1 if s.memory_total_bytes>0=>s.memory_percent(),2=>gpu?.utilization_percent? as f64,3=>{let d=gpu?;let t=d.memory_total_mib?;if t==0{return None};100.*d.memory_used_mib? as f64/t as f64},_=>return None};
                    Some([-(end.saturating_sub(s.timestamp_ms) as f64)/1000.,v])
                }).collect();
                if !pts.is_empty(){plot.line(Line::new(pts).name(name).width(2.).color(col));}
            }
            for s in h.iter().filter(|s|!s.events.is_empty()){plot.vline(egui_plot::VLine::new(-(end.saturating_sub(s.timestamp_ms) as f64)/1000.).color(Color32::from_rgb(255,160,91)));}
        });
    });
}
