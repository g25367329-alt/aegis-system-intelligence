#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use aegis::{collector::Collector, diagnosis, model::Sample, profiler::{Profiler, Report}};
use aegis::investigation::{self, Lab, Slot};
use eframe::egui::{self, Color32, RichText};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering}};
use std::time::{Duration, Instant};

const MINT: Color32 = Color32::from_rgb(97, 243, 207);
const MUTED: Color32 = Color32::from_rgb(143, 162, 181);
const BG: Color32 = Color32::from_rgb(10, 16, 25);
const SURFACE: Color32 = Color32::from_rgb(17, 26, 39);
const LINE: Color32 = Color32::from_rgb(38, 53, 70);
const BLUE: Color32 = Color32::from_rgb(116, 166, 255);
const TEXT: Color32 = Color32::from_rgb(230, 239, 249);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page { Overview, Sessions, Processes, Hardware }

impl Page {
    fn title(self) -> &'static str {
        match self { Self::Overview => "Incident desk", Self::Sessions => "Capture lab", Self::Processes => "Processes",
            Self::Hardware => "Hardware" }
    }
}
#[derive(Default, Clone)]
struct Telemetry { history: Vec<Sample>, profile: Option<Report> }

struct Desktop {
    data: Arc<Mutex<Telemetry>>,
    selected: Arc<AtomicU32>,
    lab: Arc<Mutex<Lab>>,
    report_dir: String,
    export_status: String,
    event_sample: Option<u64>,
    record_count: usize,
    smoke_exported: bool,
    page: Page,
    query: String,
    sort_memory: bool,
    paused: bool,
    shown: Telemetry,
    smoke: bool,
    started: Instant,
    passed: Arc<AtomicBool>,
}
impl Desktop {
    fn new(cc: &eframe::CreationContext<'_>, smoke: bool, passed: Arc<AtomicBool>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let mut fonts=egui::FontDefinitions::default();
        fonts.font_data.insert("Inter".into(),egui::FontData::from_static(include_bytes!("../../assets/inter-regular.ttf")).into());
        fonts.font_data.insert("Inter Bold".into(),egui::FontData::from_static(include_bytes!("../../assets/inter-bold.ttf")).into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0,"Inter".into());
        fonts.families.insert(egui::FontFamily::Name("Inter Bold".into()),vec!["Inter Bold".into(),"Inter".into()]);
        cc.egui_ctx.set_fonts(fonts);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = SURFACE;
        visuals.extreme_bg_color = BG;
        visuals.faint_bg_color = Color32::from_rgb(21,32,46);
        visuals.widgets.inactive.bg_fill = SURFACE;
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(28,41,57);
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.,LINE);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38,65,75);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.active.weak_bg_fill = Color32::from_rgb(31,83,77);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(34,50,66);
        visuals.widgets.active.bg_fill = Color32::from_rgb(31,83,77);
        visuals.override_text_color = Some(Color32::from_rgb(227, 237, 243));
        visuals.selection.bg_fill = Color32::from_rgb(18, 91, 80);
        cc.egui_ctx.set_visuals(visuals);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10., 6.);
        style.spacing.button_padding = egui::vec2(11.,6.);
        style.spacing.combo_width = 180.;
        style.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(14.));
        style.text_styles.insert(egui::TextStyle::Button,egui::FontId::proportional(14.));
        cc.egui_ctx.set_style(style);
        let data = Arc::new(Mutex::new(Telemetry::default()));
        let selected = Arc::new(AtomicU32::new(if smoke { std::process::id() } else { 0 }));
        let lab = Arc::new(Mutex::new(Lab::default()));
        let capture_worker = lab.clone();
        let (worker, target) = (data.clone(), selected.clone());
        let repaint = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let graphics = aegis::gpu::monitor();
            let mut collector = Collector::new(30);
            let mut profiler: Option<Profiler> = None;
            let mut current = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let mut sample = collector.sample();
                sample.gpu = aegis::gpu::read(&graphics,sample.timestamp_ms);
                let pid = target.load(Ordering::Relaxed);
                if pid != current {
                    current = pid;
                    profiler = if pid == 0 { None } else { Some(Profiler::new(pid,120)) };
                } else if let Some(p) = profiler.as_mut() { p.poll(); }
                if let Ok(mut capture)=capture_worker.lock(){capture.ingest(&sample);}
                let Ok(mut state) = worker.lock() else { break; };
                if state.history.len() >= 120 { state.history.remove(0); }
                state.history.push(sample);
                state.profile = profiler.as_ref().map(|p| p.report().clone());
                drop(state);
                repaint.request_repaint();
            }
        });
        let report_dir=std::env::var_os("LOCALAPPDATA").or_else(||std::env::var_os("HOME")).map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("AEGIS").join("reports").to_string_lossy().into_owned();
        Self { data, selected, lab, report_dir, export_status:String::new(),event_sample:None,record_count:60,smoke_exported:false, page: Page::Overview, query: String::new(), sort_memory: false, paused: false,
            shown: Telemetry::default(), smoke, started: Instant::now(), passed }
    }
}
fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default().fill(SURFACE).stroke(egui::Stroke::new(1.,LINE))
        .corner_radius(10).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}
fn bold(text:impl Into<String>,size:f32)->RichText{
    RichText::new(text).size(size).family(egui::FontFamily::Name("Inter Bold".into()))
}
fn label(ui: &mut egui::Ui, text: &str) { ui.label(RichText::new(text).color(MUTED).size(12.)); }
fn metric(ui: &mut egui::Ui, name: &str, value: &str, detail: &str, percent: Option<f32>, color: Color32) {
    card(ui, |ui| {
        label(ui,name);
        ui.label(bold(value,30.).color(TEXT));
        ui.label(RichText::new(detail).color(MUTED).size(12.));
        ui.add_space(6.);
        if let Some(p) = percent {
            ui.add(egui::ProgressBar::new(p.clamp(0.,1.)).fill(color).desired_height(5.));
        } else { ui.add_space(5.); }
    });
}
fn mib(n:u64) -> String { format!("{:.1} MiB", n as f64/1048576.) }
fn gib(n:u64) -> String { format!("{:.1} GiB", n as f64/1073741824.) }
fn graph(ui: &mut egui::Ui, history: &[Sample]) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(bold("Resource timeline",17.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                ui.label(RichText::new("RAM").color(BLUE)); ui.label(RichText::new("CPU").color(MINT));
            });
        });
        label(ui,"Observed window · 0–100%");
        let (outer, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(),137.),egui::Sense::hover());
        let rect=egui::Rect::from_min_max(outer.min+egui::vec2(42.,8.),outer.max-egui::vec2(5.,22.));
        let p=ui.painter_at(outer);
        for i in 0..=4 {
            let y=rect.top()+rect.height()*i as f32/4.;
            p.line_segment([egui::pos2(rect.left(),y),egui::pos2(rect.right(),y)],egui::Stroke::new(1.,LINE));
            p.text(egui::pos2(outer.left(),y),egui::Align2::LEFT_CENTER,format!("{}%",100-i*25),egui::FontId::proportional(11.),MUTED);
        }
        let count=history.len().min(120);
        let samples=&history[history.len()-count..];
        for (color,ram) in [(MINT,false),(BLUE,true)] {
            let pts:Vec<_>=samples.iter().enumerate().map(|(i,s)| {
                let v=if ram {s.memory_percent() as f32} else {s.cpu_percent};
                egui::pos2(rect.left()+rect.width()*i as f32/(count.saturating_sub(1).max(1) as f32),
                    rect.bottom()-rect.height()*(v/100.).clamp(0.,1.))
            }).collect();
            if pts.len()>1 { p.add(egui::Shape::line(pts,egui::Stroke::new(2.,color))); }
        }
        for (i,s) in samples.iter().enumerate(){
            if !s.events.is_empty(){
                let x=rect.left()+rect.width()*i as f32/(count.saturating_sub(1).max(1) as f32);
                p.circle_filled(egui::pos2(x,rect.top()+8.),3.5,Color32::from_rgb(255,185,108));
            }
        }
        if let Some(pos)=response.hover_pos().filter(|pos|rect.contains(*pos)) {
            if count>0{
                let i=(((pos.x-rect.left())/rect.width())*(count.saturating_sub(1) as f32)).round() as usize;
                if let Some(s)=samples.get(i){
                    let x=rect.left()+rect.width()*i as f32/count.saturating_sub(1).max(1) as f32;
                    p.line_segment([egui::pos2(x,rect.top()),egui::pos2(x,rect.bottom())],egui::Stroke::new(1.,MUTED));
                    response.on_hover_text(format!("CPU {:.1}% · RAM {:.1}% · {} events",s.cpu_percent,s.memory_percent(),s.events.len()));
                }
            }
        }
        p.text(egui::pos2(rect.left(),outer.bottom()),egui::Align2::LEFT_BOTTOM,format!("{} samples",count),egui::FontId::proportional(11.),MUTED);
        p.text(egui::pos2(rect.right(),outer.bottom()),egui::Align2::RIGHT_BOTTOM,"Latest",egui::FontId::proportional(11.),MUTED);
    });
}
fn pressure(ui: &mut egui::Ui, history:&[Sample]) {
    let report=diagnosis::analyze(history);
    card(ui,|ui|{
        ui.label(bold("Pressure indicators",17.));
        if report.findings.is_empty() {
            ui.label(RichText::new(if report.status=="warming_up" {"Collecting baseline"} else {"No sustained pressure detected"}).color(MINT).size(17.));
        }
        for f in report.findings {
            ui.label(RichText::new(format!("{} / {}",f.metric.to_uppercase(),f.severity)).color(Color32::from_rgb(255,185,108)).strong());
            ui.label(f.evidence);ui.label(RichText::new(f.suggestion).color(MUTED));
            ui.separator();
        }
        label(ui,"Indicators use recent measurements; causality requires further investigation.");
    });
}
fn hardware(ui:&mut egui::Ui, s:&Sample) {
    ui.columns(3,|cols|{
        metric(&mut cols[0],"CPU NOW",&format!("{:.1}%",s.cpu_percent),"Aggregate CPU",Some(s.cpu_percent/100.),MINT);
        metric(&mut cols[1],"RAM NOW",&format!("{:.1}%",s.memory_percent()),&format!("{} / {}",gib(s.memory_used_bytes),gib(s.memory_total_bytes)),Some(s.memory_percent() as f32/100.),BLUE);
        metric(&mut cols[2],"NETWORK RX",&format!("{:.1} KiB/s",s.network_rx_bps/1024.),&format!("TX {:.1} KiB/s",s.network_tx_bps/1024.),None,MINT);
    });
    card(ui,|ui|{
        ui.label(bold("Graphics devices",17.));
        match &s.gpu {
            Some(g) if !g.devices.is_empty() => {
                for d in &g.devices {
                    ui.label(RichText::new(&d.name).size(19.).strong());
                    let util=d.utilization_percent.map(|x|format!("{x}%")).unwrap_or("Unavailable".into());
                    let temp=d.temperature_c.map(|x|format!("{x} °C")).unwrap_or("Unavailable".into());
                    ui.label(format!("Load  {util}     Temperature  {temp}"));
                    if let Some((u,t))=d.memory_used_mib.zip(d.memory_total_mib) {
                        ui.add(egui::ProgressBar::new(if t>0 {(u as f32/t as f32).clamp(0.,1.)} else {0.}).fill(BLUE).text(format!("VRAM {u} / {t} MiB")));
                    } else { label(ui,"VRAM unavailable"); }
                    ui.separator();
                }
            },
            Some(g)=>{ ui.label(format!("NVIDIA telemetry: {}",g.status)); },
            None=>{label(ui,"Waiting for a GPU reading");}
        }
        label(ui,"NVIDIA driver telemetry is polled in the background.");
    });
    card(ui, |ui|{
        ui.label(bold("Storage volumes",17.));
        for v in &s.volumes {
            let used=v.total_bytes.saturating_sub(v.available_bytes);
            ui.label(format!("{}    {} free of {}",v.name,gib(v.available_bytes),gib(v.total_bytes)));
            if v.total_bytes>0 {ui.add(egui::ProgressBar::new((used as f64/v.total_bytes as f64) as f32).fill(BLUE).desired_height(6.));}
        }
        if s.volumes.is_empty(){label(ui,"No volumes reported");}
    });
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.paused {
            if let Ok(data) = self.data.try_lock() {
                if self.shown.history.last().map(|s|s.timestamp_ms)!=data.history.last().map(|s|s.timestamp_ms) {
                    self.shown=data.clone();
                }
            }
        }
        if self.smoke {
            let t=self.started.elapsed().as_secs();
            if t>=16 {self.page=Page::Processes;}
            else if t>=9 {self.page=Page::Sessions;}
            if t>=5 && self.shown.history.len()>=3 {
                if let Ok(mut lab)=self.lab.lock() {
                    if lab.baseline.is_empty(){lab.save(Slot::Baseline,self.shown.history.clone());lab.start(Slot::Incident,3);}
                    if !self.smoke_exported && !lab.incident.is_empty() {
                        self.smoke_exported=investigation::export(&std::env::temp_dir().join("aegis-smoke"),&lab).is_ok();
                    }
                }
            }
        }
        egui::SidePanel::left("navigation").exact_width(206.).resizable(false)
            .frame(egui::Frame::default().fill(Color32::from_rgb(13,21,32)).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.add_space(8.);
                ui.label(bold("AEGIS",32.).color(MINT));
                label(ui,"SYSTEM INTELLIGENCE");
                ui.add_space(26.);
                label(ui,"WORKSPACE");
                for page in [Page::Overview,Page::Sessions,Page::Processes,Page::Hardware] {
                    let chosen=self.page==page;
                    let text=RichText::new(page.title()).size(15.).color(if chosen {MINT} else {TEXT});
                    if ui.add_sized([ui.available_width(),44.],egui::Button::new(text)
                        .fill(if chosen {Color32::from_rgb(25,49,56)} else {Color32::from_rgb(13,21,32)})
                        .stroke(egui::Stroke::new(1.,if chosen {LINE} else {Color32::TRANSPARENT}))).clicked() {self.page=page;}
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    label(ui,"v0.6.1 · Incident intelligence");ui.label(RichText::new(if self.paused {"DISPLAY PAUSED"} else {"LOCAL TELEMETRY"}).color(MINT).size(12.));
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin::same(20))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(bold(self.page.title(),28.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.paused {"Resume view"} else {"Freeze view"}).clicked(){self.paused=!self.paused;}
                    ui.label(RichText::new(if self.paused {"PAUSED"} else {"LIVE"}).color(MINT).size(13.));
                });
            });
            ui.add_space(10.);
            egui::ScrollArea::vertical().id_salt(self.page.title()).show(ui, |ui| {
                let Some(s)=self.shown.history.last() else {ui.heading("Waiting for telemetry");return;};
                match self.page {
                    Page::Overview=>{
                        let history=&self.shown.history;
                        let evidence=investigation::analyze(history);
                        let recording=self.lab.lock().map(|l|l.recording.is_some()).unwrap_or(true);
                        card(ui,|ui|{
                            ui.horizontal(|ui|{
                                ui.vertical(|ui|{
                                    ui.label(bold("Rolling evidence window",18.).color(MINT));
                                    label(ui,&format!("{} samples · {:.1}s observed · local only",evidence.samples,evidence.duration_ms as f64/1000.));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                    if ui.add_enabled(!recording,egui::Button::new(RichText::new("Capture incident").color(BG).strong()).fill(MINT)).clicked(){
                                        if let Ok(mut lab)=self.lab.lock(){lab.save(Slot::Incident,history.clone());}
                                        self.page=Page::Sessions;
                                    }
                                    if ui.add_enabled(!recording,egui::Button::new("Save baseline")).clicked(){
                                        if let Ok(mut lab)=self.lab.lock(){lab.save(Slot::Baseline,history.clone());}
                                        self.page=Page::Sessions;
                                    }
                                });
                            });
                        });
                        ui.columns(3,|cols|{
                            metric(&mut cols[0],"CPU P95",&investigation::value(evidence.cpu_p95),&format!("Peak {}",investigation::value(evidence.cpu_peak)),evidence.cpu_p95.map(|v|v as f32/100.),MINT);
                            metric(&mut cols[1],"RAM PEAK",&investigation::value(evidence.ram_peak),&format!("Now {} / {}",gib(s.memory_used_bytes),gib(s.memory_total_bytes)),evidence.ram_peak.map(|v|v as f32/100.),BLUE);
                            metric(&mut cols[2],"ANOMALY EVENTS",&evidence.events.to_string(),&format!("{} pressure indicator(s)",evidence.findings.len()),None, MINT);
                        });
                        graph(ui,history);
                        ui.columns(2,|cols|{
                            card(&mut cols[0],|ui|{
                                ui.label(bold("Evidence at peak CPU",17.));
                                label(ui,"Observed CPU-ranked processes · select to profile live PID");
                                if evidence.peak_processes.is_empty(){label(ui,"No process observations available");}
                                for p in &evidence.peak_processes{
                                    ui.horizontal(|ui|{
                                        if ui.button(&p.name).clicked(){self.selected.store(p.pid,Ordering::Relaxed);self.page=Page::Processes;}
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(RichText::new(format!("{:.1}%",p.cpu_percent)).color(MINT));label(ui,&format!("PID {}",p.pid));});
                                    });
                                }
                                label(ui,"Per-core CPU values; correlation, not causation.");
                            });
                            card(&mut cols[1],|ui|{
                                ui.label(bold("Anomaly timeline",17.));
                                label(ui,"Select an event to inspect the recorded sample");
                                let mut count=0;
                                for sample in history.iter().rev(){
                                    for event in &sample.events {
                                        if count>=5{break}
                                        count+=1;
                                        if ui.selectable_label(self.event_sample==Some(sample.timestamp_ms),format!("{}   score {:.1}   {:.1}s ago",event.metric,event.score,s.timestamp_ms.saturating_sub(sample.timestamp_ms) as f64/1000.)).clicked(){self.event_sample=Some(sample.timestamp_ms);}
                                    }
                                    if count>=5{break}
                                }
                                if count==0{ui.label(RichText::new("No anomalous samples yet").color(MINT));label(ui,"Keep AEGIS open while reproducing a slowdown.");}
                                if let Some(sample)=self.event_sample.and_then(|ts|history.iter().find(|x|x.timestamp_ms==ts)){
                                    ui.separator();ui.label(format!("CPU {:.1}% · RAM {:.1}% · {} processes",sample.cpu_percent,sample.memory_percent(),sample.process_count));
                                    for e in &sample.events{label(ui,&format!("{}: {:.2} vs baseline {:.2}",e.metric,e.value,e.baseline));}
                                }
                            });
                        });
                        pressure(ui,history);
                    },
                    Page::Hardware=>hardware(ui,s),
                    Page::Sessions=>{
                        card(ui,|ui|{
                            ui.label(bold("Compare two measured windows",21.));
                            label(ui,"Capture normal operation, reproduce the issue, then capture the incident. Recording continues while the display is frozen.");
                            ui.horizontal(|ui|{
                                ui.label("Recording length");
                                for n in [30,60,120]{ui.selectable_value(&mut self.record_count,n,format!("{n} samples"));}
                            });
                        });
                        let lab=self.lab.lock().map(|l|l.clone()).unwrap_or_default();
                        if let Some((slot,n,samples))=&lab.recording {
                            card(ui,|ui|{
                                ui.label(RichText::new(format!("RECORDING {:?}  ·  {} / {}",slot,samples.len(),n)).color(MINT).strong());
                                ui.add(egui::ProgressBar::new(samples.len() as f32 / *n as f32).fill(MINT).desired_height(8.));
                                if ui.button("Finish now").clicked(){if let Ok(mut l)=self.lab.lock(){l.finish();}}
                            });
                        }
                        ui.columns(2,|cols|{
                            for (i,(slot,name,samples)) in [(Slot::Baseline,"Baseline",&lab.baseline),(Slot::Incident,"Incident",&lab.incident)].into_iter().enumerate(){
                                card(&mut cols[i],|ui|{
                                    ui.label(bold(name,20.).color(if i==0{BLUE}else{MINT}));
                                    let e=investigation::analyze(samples);
                                    label(ui,&format!("{} samples · {:.1}s",e.samples,e.duration_ms as f64/1000.));
                                    ui.horizontal(|ui|{
                                        if ui.add_enabled(lab.recording.is_none(),egui::Button::new("Record new")).clicked(){if let Ok(mut l)=self.lab.lock(){l.start(slot,self.record_count);}}
                                        if ui.add_enabled(lab.recording.is_none(),egui::Button::new("Save displayed window")).clicked(){if let Ok(mut l)=self.lab.lock(){l.save(slot,self.shown.history.clone());}}
                                    });
                                    ui.label(format!("CPU P95  {}",investigation::value(e.cpu_p95)));
                                    ui.label(format!("Peak RAM  {}",investigation::value(e.ram_peak)));
                                    label(ui,&format!("{} anomaly events",e.events));
                                });
                            }
                        });
                        let a=investigation::analyze(&lab.baseline);let b=investigation::analyze(&lab.incident);
                        card(ui,|ui|{
                            ui.label(bold("Before / after",18.));
                            egui::Grid::new("comparison").striped(true).min_col_width(105.).spacing([14.,8.]).show(ui,|ui|{
                                for h in ["Metric","Baseline","Incident","Change"]{ui.label(RichText::new(h).color(MUTED));}ui.end_row();
                                for (name,x,y) in [("CPU P95",a.cpu_p95,b.cpu_p95),("CPU peak",a.cpu_peak,b.cpu_peak),("RAM peak",a.ram_peak,b.ram_peak)]{
                                    ui.label(name);ui.label(investigation::value(x));ui.label(investigation::value(y));ui.label(RichText::new(investigation::delta(x,y)).color(MINT));ui.end_row();
                                }
                            });
                            label(ui,"Percentage-point differences, not proof of optimization or causation.");
                        });
                        card(ui,|ui|{
                            ui.label(bold("Report export",18.));
                            label(ui,"Markdown summary + JSON evidence + both raw JSONL recordings");
                            ui.add(egui::TextEdit::singleline(&mut self.report_dir).desired_width(ui.available_width()));
                            if ui.add_enabled(!lab.baseline.is_empty()&&!lab.incident.is_empty(),egui::Button::new("Export investigation")).clicked() {
                                self.export_status=match investigation::export(std::path::Path::new(&self.report_dir),&lab){Ok(p)=>format!("Saved: {}",p.display()),Err(e)=>format!("Export failed: {e}")};
                            }
                            if !self.export_status.is_empty(){ui.label(&self.export_status);}
                        });
                        card(ui,|ui|{
                            ui.label(bold("Incident evidence / candidate ranking",18.));
                            label(ui,"Only observed top CPU/RAM processes are ranked; PID reuse within a recording may conflate observations.");
                            if b.candidates.is_empty(){label(ui,"Capture an incident to populate the ranking.");}
                            egui::Grid::new("incident_candidates").striped(true).spacing([14.,6.]).show(ui,|ui|{
                                for h in ["Process / PID","Peak CPU","Peak RSS","Observed samples"]{ui.label(RichText::new(h).color(MUTED));}ui.end_row();
                                for p in b.candidates.iter().take(5){ui.label(format!("{} / {}",p.name,p.pid));ui.label(format!("{:.1}%",p.peak_cpu));ui.label(mib(p.peak_rss));ui.label(format!("{} / {}",p.appearances,b.samples));ui.end_row();}
                            });
                        });
                    },
                    Page::Processes=>{
                        card(ui,|ui|{
                            ui.label(bold("Process inspector",17.));
                            if let Some(p)=self.shown.profile.as_ref(){
                                ui.horizontal(|ui|{
                                    ui.label(format!("{} / PID {}",p.name.as_deref().unwrap_or("Unavailable"),p.pid));
                                    if ui.button("Stop profiling").clicked(){self.selected.store(0,Ordering::Relaxed);}
                                });
                                if let Some(last)=p.samples.last(){
                                    ui.label(format!("CPU {:.1}% · RSS {} · {} samples",last.cpu_percent,mib(last.rss_bytes),p.samples.len()));
                                    ui.label(format!("Read {} / Write {} over {} ms",mib(last.read_bytes),mib(last.written_bytes),last.elapsed_ms));
                                }
                                label(ui,p.status);
                            }else{label(ui,"Select a process to start recording its resource usage.");}
                        });
                        card(ui,|ui|{
                            ui.horizontal(|ui|{
                                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search name or PID").desired_width(220.));
                                ui.checkbox(&mut self.sort_memory,"Sort by RAM");
                                label(ui,"CPU % per logical core");
                            });
                            let q=self.query.to_lowercase();
                            let mut rows:Vec<_>=s.processes.iter().filter(|p|p.name.to_lowercase().contains(&q)||p.pid.to_string().contains(&q)).collect();
                            if self.sort_memory{rows.sort_by_key(|p|std::cmp::Reverse(p.memory_bytes));}
                            egui::ScrollArea::horizontal().show(ui,|ui|{
                                egui::Grid::new("process_grid").striped(true).min_col_width(86.).spacing([14.,8.]).show(ui,|ui|{
                                    for h in ["Process","PID","CPU %","RAM","Read","Write"]{ui.label(RichText::new(h).color(MUTED).strong());}ui.end_row();
                                    for p in rows {
                                        let chosen=self.selected.load(Ordering::Relaxed)==p.pid;
                                        if ui.add_sized([190.,28.],egui::Button::new(&p.name).selected(chosen).frame(chosen)).clicked(){self.selected.store(p.pid,Ordering::Relaxed);}
                                        ui.monospace(p.pid.to_string());ui.label(RichText::new(format!("{:.1}",p.cpu_percent)).color(MINT));ui.label(mib(p.memory_bytes));
                                        ui.label(mib(p.read_bytes));ui.label(mib(p.written_bytes));ui.end_row();
                                    }
                                });
                            });
                        });
                    }
                }
            });
        });
        if self.smoke {
            let ready=self.smoke_exported && self.shown.history.len()>=5 && self.shown.profile.as_ref().is_some_and(|p|p.samples.len()>=2);
            if ready && self.started.elapsed()>=Duration::from_secs(22) {
                self.passed.store(true,Ordering::Relaxed);ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.started.elapsed()>Duration::from_secs(40) {ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
fn main() -> eframe::Result<()> {
    let smoke = std::env::args().any(|a| a=="--smoke");
    let passed = Arc::new(AtomicBool::new(false));
    let flag = passed.clone();
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1240.,820.]).with_min_inner_size([1000.,650.]).with_icon(egui::IconData{rgba:include_bytes!("../../assets/icon.rgba").to_vec(),width:64,height:64}), ..Default::default() };
    let result = eframe::run_native("AEGIS — System Intelligence",options,Box::new(move |cc|Ok(Box::new(Desktop::new(cc,smoke,flag)))));
    if smoke && !passed.load(Ordering::Relaxed) { std::process::exit(1); }
    result
}
