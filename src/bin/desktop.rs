#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use aegis::{collector::Collector, diagnosis, model::Sample, profiler::{Profiler, Report}};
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
enum Page { Overview, Processes, Hardware, Diagnostics }

impl Page {
    fn title(self) -> &'static str {
        match self { Self::Overview => "Overview", Self::Processes => "Processes",
            Self::Hardware => "Hardware", Self::Diagnostics => "Diagnostics" }
    }
}
#[derive(Default, Clone)]
struct Telemetry { history: Vec<Sample>, profile: Option<Report> }

struct Desktop {
    data: Arc<Mutex<Telemetry>>,
    selected: Arc<AtomicU32>,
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = SURFACE;
        visuals.extreme_bg_color = BG;
        visuals.faint_bg_color = Color32::from_rgb(21,32,46);
        visuals.widgets.inactive.bg_fill = SURFACE;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(34,50,66);
        visuals.widgets.active.bg_fill = Color32::from_rgb(31,83,77);
        visuals.override_text_color = Some(Color32::from_rgb(227, 237, 243));
        visuals.selection.bg_fill = Color32::from_rgb(18, 91, 80);
        cc.egui_ctx.set_visuals(visuals);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(12., 9.);
        style.spacing.button_padding = egui::vec2(12.,8.);
        style.spacing.combo_width = 180.;
        style.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(14.));
        style.text_styles.insert(egui::TextStyle::Button,egui::FontId::proportional(14.));
        cc.egui_ctx.set_style(style);
        let data = Arc::new(Mutex::new(Telemetry::default()));
        let selected = Arc::new(AtomicU32::new(if smoke { std::process::id() } else { 0 }));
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
                let Ok(mut state) = worker.lock() else { break; };
                if state.history.len() >= 120 { state.history.remove(0); }
                state.history.push(sample);
                state.profile = profiler.as_ref().map(|p| p.report().clone());
                drop(state);
                repaint.request_repaint();
            }
        });
        Self { data, selected, page: Page::Overview, query: String::new(), sort_memory: false, paused: false,
            shown: Telemetry::default(), smoke, started: Instant::now(), passed }
    }
}
fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default().fill(SURFACE).stroke(egui::Stroke::new(1.,LINE))
        .corner_radius(10).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}
fn label(ui: &mut egui::Ui, text: &str) { ui.label(RichText::new(text).color(MUTED).size(12.)); }
fn metric(ui: &mut egui::Ui, name: &str, value: &str, detail: &str, percent: Option<f32>, color: Color32) {
    card(ui, |ui| {
        label(ui,name);
        ui.label(RichText::new(value).color(TEXT).size(31.).strong());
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
            ui.label(RichText::new("Resource utilization").size(17.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                ui.label(RichText::new("RAM").color(BLUE)); ui.label(RichText::new("CPU").color(MINT));
            });
        });
        label(ui,"Recent samples · 0–100%");
        let (outer, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(),200.),egui::Sense::hover());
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
        p.text(egui::pos2(rect.left(),outer.bottom()),egui::Align2::LEFT_BOTTOM,format!("{} samples",count),egui::FontId::proportional(11.),MUTED);
        p.text(egui::pos2(rect.right(),outer.bottom()),egui::Align2::RIGHT_BOTTOM,"Latest",egui::FontId::proportional(11.),MUTED);
    });
}
fn pressure(ui: &mut egui::Ui, history:&[Sample]) {
    let report=diagnosis::analyze(history);
    card(ui,|ui|{
        ui.label(RichText::new("Pressure indicators").size(17.).strong());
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
    card(ui,|ui|{
        ui.label(RichText::new("Graphics devices").size(17.).strong());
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
        ui.label(RichText::new("Storage volumes").size(17.).strong());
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
        if self.smoke && self.started.elapsed()>=Duration::from_secs(8) { self.page=Page::Processes; }
        egui::SidePanel::left("navigation").exact_width(206.).resizable(false)
            .frame(egui::Frame::default().fill(Color32::from_rgb(13,21,32)).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.add_space(8.);
                ui.label(RichText::new("AEGIS").size(32.).strong().color(MINT));
                label(ui,"SYSTEM INTELLIGENCE");
                ui.add_space(34.);
                for page in [Page::Overview,Page::Processes,Page::Hardware,Page::Diagnostics] {
                    let chosen=self.page==page;
                    let text=RichText::new(page.title()).size(15.).color(if chosen {MINT} else {TEXT});
                    if ui.add_sized([ui.available_width(),44.],egui::Button::new(text)
                        .fill(if chosen {Color32::from_rgb(25,49,56)} else {Color32::from_rgb(13,21,32)})
                        .stroke(egui::Stroke::new(1.,if chosen {LINE} else {Color32::TRANSPARENT}))).clicked() {self.page=page;}
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    label(ui,"v0.5.0 · Local monitoring");ui.label(RichText::new(if self.paused {"SAMPLING PAUSED"} else {"LOCAL TELEMETRY"}).color(MINT).size(12.));
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin::same(20))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.page.title()).size(28.).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.paused {"Resume"} else {"Pause"}).clicked(){self.paused=!self.paused;}
                    ui.label(RichText::new(if self.paused {"PAUSED"} else {"LIVE"}).color(MINT).size(13.));
                });
            });
            ui.add_space(10.);
            egui::ScrollArea::vertical().id_salt(self.page.title()).show(ui, |ui| {
                let Some(s)=self.shown.history.last() else {ui.heading("Waiting for telemetry");return;};
                match self.page {
                    Page::Overview=>{
                        ui.columns(3,|cols|{
                            metric(&mut cols[0],"CPU", &format!("{:.1}%",s.cpu_percent), "Aggregate processor load",Some(s.cpu_percent/100.),MINT);
                            metric(&mut cols[1],"RAM",&format!("{:.1}%",s.memory_percent()),&format!("{} / {}",gib(s.memory_used_bytes),gib(s.memory_total_bytes)),Some(s.memory_percent() as f32/100.),BLUE);
                            let gpu=s.gpu.as_ref().and_then(|g|g.devices.first());
                            let util=gpu.and_then(|d|d.utilization_percent);
                            let val=util.map(|v|format!("{v}%")).unwrap_or("N/A".into());
                            let name=gpu.map(|d|d.name.as_str()).unwrap_or("GPU telemetry unavailable");
                            metric(&mut cols[2],"GPU 0",&val,name,util.map(|v|v as f32/100.),MINT);
                        });
                        graph(ui,&self.shown.history);
                        ui.columns(2,|cols|{
                            card(&mut cols[0],|ui|{
                                ui.label(RichText::new("Network activity").size(17.).strong());
                                ui.label(RichText::new(format!("RX  {:.1} KiB/s",s.network_rx_bps/1024.)).size(21.).color(MINT));
                                ui.label(RichText::new(format!("TX  {:.1} KiB/s",s.network_tx_bps/1024.)).size(21.).color(BLUE));
                                label(ui,&format!("{} visible processes",s.process_count));
                            });
                            card(&mut cols[1],|ui|{
                                ui.label(RichText::new("Top CPU consumers").size(17.).strong());
                                for p in s.processes.iter().take(3){
                                    ui.horizontal(|ui|{ui.label(&p.name);ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(RichText::new(format!("{:.1}%",p.cpu_percent)).color(MINT));});});
                                }
                            });
                        });
                        pressure(ui,&self.shown.history);
                    },
                    Page::Hardware=>hardware(ui,s),
                    Page::Diagnostics=>pressure(ui,&self.shown.history),
                    Page::Processes=>{
                        card(ui,|ui|{
                            ui.label(RichText::new("Process inspector").size(17.).strong());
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
                                        if ui.add_sized([190.,28.],egui::Button::new(&p.name).selected(chosen)).clicked(){self.selected.store(p.pid,Ordering::Relaxed);}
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
            let ready=self.shown.history.len()>=5 && self.shown.profile.as_ref().is_some_and(|p|p.samples.len()>=2);
            if ready && self.started.elapsed()>=Duration::from_secs(16) {
                self.passed.store(true,Ordering::Relaxed);ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.started.elapsed()>Duration::from_secs(25) {ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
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
