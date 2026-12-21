#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use aegis::{collector::Collector, diagnosis, model::Sample, profiler::{Profiler, Report}};
use eframe::egui::{self, Color32, RichText};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering}};
use std::time::{Duration, Instant};

const MINT: Color32 = Color32::from_rgb(97, 243, 207);
const MUTED: Color32 = Color32::from_rgb(169, 191, 204);
#[derive(Default, Clone)]
struct Telemetry { history: Vec<Sample>, profile: Option<Report> }

struct Desktop {
    data: Arc<Mutex<Telemetry>>,
    selected: Arc<AtomicU32>,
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(11, 19, 27);
        visuals.window_fill = Color32::from_rgb(13, 23, 31);
        visuals.override_text_color = Some(Color32::from_rgb(227, 237, 243));
        visuals.selection.bg_fill = Color32::from_rgb(18, 91, 80);
        cc.egui_ctx.set_visuals(visuals);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(12., 9.);
        cc.egui_ctx.set_style(style);
        let data = Arc::new(Mutex::new(Telemetry::default()));
        let selected = Arc::new(AtomicU32::new(if smoke { std::process::id() } else { 0 }));
        let (worker, target) = (data.clone(), selected.clone());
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
            }
        });
        Self { data, selected, query: String::new(), sort_memory: false, paused: false,
            shown: Telemetry::default(), smoke, started: Instant::now(), passed }
    }
}
fn metric(ui: &mut egui::Ui, name: &str, value: String, percent: f32, points: &[f32]) {
    egui::Frame::group(ui.style()).fill(Color32::from_rgb(16, 30, 42)).inner_margin(12).show(ui, |ui| {
        ui.set_min_width(180.);
        ui.label(RichText::new(name).color(MUTED).size(15.));
        ui.label(RichText::new(value).size(29.).strong());
        ui.add(egui::ProgressBar::new(percent.clamp(0.,1.)).fill(MINT));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(80.),45.), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        for i in 1..4 {
            let y = rect.top() + rect.height()*i as f32/4.;
            painter.line_segment([egui::pos2(rect.left(),y),egui::pos2(rect.right(),y)],egui::Stroke::new(0.7,Color32::DARK_GRAY));
        }
        let coords: Vec<_> = points.iter().enumerate().map(|(i,p)| egui::pos2(
            rect.left()+rect.width()*i as f32/(points.len().saturating_sub(1).max(1) as f32),
            rect.bottom()-rect.height()*p.clamp(0.,1.))).collect();
        if coords.len()>1 { painter.add(egui::Shape::line(coords,egui::Stroke::new(2.,MINT))); }
    });
}
fn mib(n:u64) -> String { format!("{:.1} MiB", n as f64/1048576.) }
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.paused {
            if let Ok(data) = self.data.lock() { self.shown = data.clone(); }
        }
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("AEGIS").size(32.).strong().color(MINT));
                ui.label(RichText::new("SYSTEM INTELLIGENCE   /   0.4").color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.paused {"Resume"} else {"Pause"}).clicked() { self.paused = !self.paused; }
                    ui.label(RichText::new(if self.paused {"PAUSED"} else {"LOCAL"}).color(MINT));
                });
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let Some(s) = self.shown.history.last() else { ui.heading("Waiting for telemetry"); return; };
                let cpu: Vec<_> = self.shown.history.iter().map(|s| s.cpu_percent/100.).collect();
                let memory: Vec<_> = self.shown.history.iter().map(|s| s.memory_percent() as f32/100.).collect();
                ui.add_space(6.);
                ui.label(RichText::new("System overview").size(23.).strong());
                ui.columns(2, |cols| {
                    metric(&mut cols[0], "CPU utilization", format!("{:.1}%",s.cpu_percent), s.cpu_percent/100., &cpu);
                    metric(&mut cols[1], "Memory utilization", format!("{:.1}%  |  {}", s.memory_percent(),mib(s.memory_used_bytes)), s.memory_percent() as f32/100., &memory);
                });
                if let Some(g) = &s.gpu {
                    if g.devices.is_empty() { ui.label(RichText::new(format!("NVIDIA   /   {}", g.status)).color(MUTED)); }
                    for d in &g.devices {
                        let util = d.utilization_percent.map(|x| format!("{x}%")).unwrap_or_else(||"N/A".into());
                        let temp = d.temperature_c.map(|x|format!("{x} C")).unwrap_or_else(||"N/A".into());
                        let mem = d.memory_used_mib.zip(d.memory_total_mib).map(|(x,y)|format!("{x} / {y} MiB")).unwrap_or_else(||"N/A".into());
                        ui.label(RichText::new(format!("{}    |    GPU {util}    |    VRAM {mem}    |    {temp}",d.name)).color(MINT));
                    }
                }
                ui.label(format!("Network   RX {:.1} KiB/s   TX {:.1} KiB/s   |   {} visible processes",s.network_rx_bps/1024.,s.network_tx_bps/1024.,s.process_count));
                ui.separator();
                ui.label(RichText::new("Pressure analysis").size(18.).color(MINT));
                let d = diagnosis::analyze(&self.shown.history);
                if d.findings.is_empty() {
                    ui.label(if d.status=="warming_up" {"Collecting baseline…"} else {"No configured pressure rule triggered."});
                }
                for f in d.findings {
                    ui.group(|ui| {ui.label(RichText::new(format!("{} · {}", f.metric.to_uppercase(), f.severity)).color(Color32::from_rgb(255,185,108)).strong());ui.label(f.evidence);ui.label(f.suggestion);});
                }
                ui.label(RichText::new("Indicators are correlations, not proven root causes.").color(MUTED));
                ui.separator();
                ui.label(RichText::new("Process inspector").size(18.).color(MINT));
                if let Some(p) = self.shown.profile.as_ref() {
                    ui.horizontal(|ui| {
                        ui.label(format!("PID {} · {} · {}",p.pid,p.name.as_deref().unwrap_or("Unavailable"),p.status));
                        if ui.button("Stop profiling").clicked() { self.selected.store(0,Ordering::Relaxed); }
                    });
                    if let Some(last) = p.samples.last() {
                        ui.label(format!("CPU {:.1}% of one logical core   •   RSS {}   •   {} samples",last.cpu_percent,mib(last.rss_bytes),p.samples.len()));
                        ui.label(format!("Disk delta: {} read / {} written over {} ms",mib(last.read_bytes),mib(last.written_bytes),last.elapsed_ms));
                        let peak = p.samples.iter().map(|x| x.cpu_percent).fold(0.,f32::max);
                        ui.label(format!("Peak CPU {:.1}%   |   Peak RSS {}",peak,mib(p.samples.iter().map(|x|x.rss_bytes).max().unwrap_or(0))));
                    }
                } else { ui.label("Select a process below to capture its CPU, RSS and I/O deltas."); }
                ui.horizontal(|ui| {
                    ui.label("Filter"); ui.text_edit_singleline(&mut self.query);
                    ui.checkbox(&mut self.sort_memory,"Sort by RSS");
                });
                let q = self.query.to_lowercase();
                let mut processes: Vec<_> = s.processes.iter().filter(|p| p.name.to_lowercase().contains(&q) || p.pid.to_string().contains(&q)).collect();
                if self.sort_memory { processes.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes)); }
                egui::Grid::new("process_grid").striped(true).min_col_width(84.).show(ui, |ui| {
                    for h in ["Process / select","PID","CPU %","RSS","Read","Write"] {ui.strong(h);} ui.end_row();
                    for p in processes {
                        if ui.selectable_label(self.selected.load(Ordering::Relaxed)==p.pid,p.name.as_str()).clicked() { self.selected.store(p.pid,Ordering::Relaxed); }
                        ui.monospace(p.pid.to_string()); ui.label(format!("{:.1}",p.cpu_percent));ui.label(mib(p.memory_bytes));ui.label(mib(p.read_bytes));ui.label(mib(p.written_bytes));ui.end_row();
                    }
                });
                ui.separator(); ui.label(RichText::new("AEGIS 0.4.0  •  No server or network connection required").color(MUTED));
            });
        });
        if self.smoke {
            let ready = self.shown.history.len()>=5 && self.shown.profile.as_ref().is_some_and(|p|p.samples.len()>=2);
            if ready && self.started.elapsed()>=Duration::from_secs(9) {
                self.passed.store(true,Ordering::Relaxed); ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.started.elapsed()>Duration::from_secs(20) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
fn main() -> eframe::Result<()> {
    let smoke = std::env::args().any(|a| a=="--smoke");
    let passed = Arc::new(AtomicBool::new(false));
    let flag = passed.clone();
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1100.,760.]).with_min_inner_size([760.,520.]), ..Default::default() };
    let result = eframe::run_native("AEGIS — System Intelligence",options,Box::new(move |cc|Ok(Box::new(Desktop::new(cc,smoke,flag)))));
    if smoke && !passed.load(Ordering::Relaxed) { std::process::exit(1); }
    result
}
