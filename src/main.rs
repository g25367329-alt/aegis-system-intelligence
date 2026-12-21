use aegis::{archive::Archive, collector::Collector, diagnosis, gpu, model::Sample, profiler::Profiler, session};
use clap::{Parser, Subcommand};
use std::{
    collections::VecDeque,
    error::Error,
    fs::{File, OpenOptions},
    io::{BufReader, BufWriter, IsTerminal, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server, StatusCode};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Live terminal monitor. Zero samples means run until interrupted.
    Watch {
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(250..=60000))]
        interval_ms: u64,
        #[arg(long, default_value_t = 0)]
        samples: u64,
    },
    /// Capture a finite local JSON Lines session. Refuses to overwrite a file.
    Record {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=86400))]
        samples: u64,
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(250..=60000))]
        interval_ms: u64,
    },
    /// Summarize a recorded session using bounded memory.
    Replay { input: PathBuf },
    /// Compare two JSONL recordings. Deltas are candidate minus baseline.
    Compare { baseline: PathBuf, candidate: PathBuf },
    /// Serve the local browser dashboard (loopback only).
    Serve {
        #[arg(long, default_value_t = 8765, value_parser = clap::value_parser!(u16).range(1..))]
        port: u16,
        /// Optional local SQLite database. Disabled by default.
        #[arg(long)]
        database: Option<PathBuf>,
        /// Number of hours of samples to retain in SQLite.
        #[arg(long, default_value_t = 24, value_parser = clap::value_parser!(u64).range(1..=168))]
        retain_hours: u64,
    },
    /// Query optional NVIDIA hardware telemetry as JSON.
    Gpu,
    /// Profile a specific PID using real CPU, RSS and disk byte delta samples.
    Profile {
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        pid: u32,
        #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(1..=3600))]
        samples: u64,
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(250..=60000))]
        interval_ms: u64,
    },
    /// Measure collector cost; results are from this machine, not a fixture.
    Benchmark {
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u64).range(2..=1000))]
        samples: u64,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Watch { interval_ms, samples } => {
            let mut c = Collector::new(15);
            let mut i = 0;
            loop {
                thread::sleep(Duration::from_millis(interval_ms));
                let s = c.sample();
                print_sample(&s, std::io::stdout().is_terminal())?;
                i += 1;
                if samples > 0 && i >= samples { break; }
            }
        }
        Command::Record { output, samples, interval_ms } => {
            let file = OpenOptions::new().write(true).create_new(true).open(&output)?;
            let mut out = BufWriter::new(file);
            let mut c = Collector::new(30);
            let graphics = gpu::monitor();
            for _ in 0..samples {
                thread::sleep(Duration::from_millis(interval_ms));
                let mut sample = c.sample();
                sample.gpu = gpu::read(&graphics, sample.timestamp_ms);
                session::write_sample(&mut out, &sample)?;
                out.flush()?;
            }
            eprintln!("Recorded {samples} samples to {}", output.display());
        }
        Command::Compare { baseline, candidate } => {
            let a = session::summarize(BufReader::new(File::open(baseline)?))?;
            let b = session::summarize(BufReader::new(File::open(candidate)?))?;
            println!("{}", serde_json::to_string_pretty(&session::compare(&a, &b)?)?);
        }
        Command::Replay { input } => {
            let summary = session::summarize(BufReader::new(File::open(input)?))?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        Command::Serve { port, database, retain_hours } => serve(port, database, retain_hours)?,
        Command::Gpu => println!("{}", serde_json::to_string_pretty(&gpu::query())?),
        Command::Profile { pid, samples, interval_ms } => {
            let mut profile = Profiler::new(pid, samples as usize);
            for _ in 0..samples {
                if profile.finished() { break; }
                thread::sleep(Duration::from_millis(interval_ms));
                profile.poll();
            }
            println!("{}", serde_json::to_string_pretty(profile.report())?);
        }
        Command::Benchmark { samples } => {
            let mut c = Collector::new(30);
            let mut durations = Vec::new();
            for _ in 0..samples {
                thread::sleep(Duration::from_millis(250));
                let start = Instant::now();
                let _ = c.sample();
                durations.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            durations.sort_by(f64::total_cmp);
            let median = durations[(durations.len() - 1) / 2];
            let p95 = durations[(durations.len() * 95).div_ceil(100) - 1];
            println!("{}", serde_json::json!({"samples": samples, "median_ms": median, "p95_ms": p95,
                "max_ms": durations.last(), "scope": "collector wall time; includes system refresh and ranking"}));
        }
    }
    Ok(())
}

fn print_sample(s: &Sample, interactive: bool) -> Result<()> {
    let mut out = std::io::stdout().lock();
    if interactive { write!(out, "\x1b[2J\x1b[H\x1b[38;5;49m")?; }
    writeln!(out, "AEGIS / SYSTEM INTELLIGENCE")?;
    if interactive { write!(out, "\x1b[0m")?; }
    writeln!(out, "CPU {:5.1}%  |  RAM {:5.1}%  |  RX {:.1} KiB/s  TX {:.1} KiB/s",
        s.cpu_percent, s.memory_percent(), s.network_rx_bps/1024.0, s.network_tx_bps/1024.0)?;
    writeln!(out, "{:>8}  {:>8}  {:>12}  PROCESS", "PID", "CPU %", "RSS MiB")?;
    for p in s.processes.iter().take(12) {
        let name: String = p.name.chars().take(38).collect();
        writeln!(out, "{:>8}  {:>8.1}  {:>12.1}  {}", p.pid, p.cpu_percent,
            p.memory_bytes as f64 / 1048576.0, name)?;
    }
    for event in &s.events { writeln!(out, "ANOMALY {} z={:.1}", event.metric, event.score)?; }
    out.flush()?;
    Ok(())
}

fn serve(port: u16, database: Option<PathBuf>, retain_hours: u64) -> Result<()> {
    let server = Server::http(("127.0.0.1", port))?;
    let history = Arc::new(Mutex::new(VecDeque::<Sample>::with_capacity(300)));
    let archive = Arc::new(Mutex::new(database.as_ref().map(|p| Archive::open(p, retain_hours)).transpose()?));
    let archive_error = Arc::new(Mutex::new(false));
    let archive_worker = Arc::clone(&archive);
    let error_worker = Arc::clone(&archive_error);
    let gpu_state = gpu::monitor();
    let graphics = gpu_state.clone();
    let worker = Arc::clone(&history);
    thread::spawn(move || {
        let mut c = Collector::new(30);
        loop {
            thread::sleep(Duration::from_secs(1));
            let mut sample = c.sample();
            sample.gpu = gpu::read(&graphics, sample.timestamp_ms);
            if let Ok(mut storage) = archive_worker.lock() {
                if let Some(db) = storage.as_mut() {
                    let failed = db.write(&sample).is_err();
                    if let Ok(mut flag) = error_worker.lock() { *flag = failed; }
                }
            }
            let Ok(mut h) = worker.lock() else { break; };
            if h.len() >= 300 { h.pop_front(); }
            h.push_back(sample);
        }
    });
    eprintln!("AEGIS is listening on http://127.0.0.1:{port}");
    let expected_host = format!("127.0.0.1:{port}");
    let localhost = format!("localhost:{port}");
    for request in server.incoming_requests() {
        let host_ok = request.headers().iter().any(|h| h.field.equiv("Host")
            && (h.value.as_str() == expected_host || h.value.as_str() == localhost));
        let (status, content_type, body) = if !host_ok {
            (403, "text/plain", "Invalid host".to_string())
        } else if request.method() != &Method::Get {
            (405, "text/plain", "Method not allowed".to_string())
        } else {
            match request.url() {
                "/" => (200, "text/html; charset=utf-8", include_str!("../web/index.html").to_string()),
                "/app.js" => (200, "text/javascript; charset=utf-8", include_str!("../web/app.js").to_string()),
                "/style.css" => (200, "text/css; charset=utf-8", include_str!("../web/style.css").to_string()),
                "/api/samples" => {
                    let h = history.lock().map_err(|_| std::io::Error::other("collector unavailable"))?;
                    (200, "application/json", serde_json::to_string(&*h)?)
                }
                path if path.starts_with("/api/samples?after=") => {
                    match path.trim_start_matches("/api/samples?after=").parse::<u64>() {
                        Ok(after) => {
                            let h = history.lock().map_err(|_| std::io::Error::other("collector unavailable"))?;
                            let delta: Vec<_> = h.iter().filter(|s| s.timestamp_ms > after).collect();
                            (200, "application/json", serde_json::to_string(&delta)?)
                        }
                        Err(_) => (400, "text/plain", "Invalid timestamp".to_string()),
                    }
                }
                "/api/diagnostics" => {
                    let h = history.lock().map_err(|_| std::io::Error::other("collector unavailable"))?;
                    let recent: Vec<_> = h.iter().rev().take(12).cloned().collect::<Vec<_>>().into_iter().rev().collect();
                    (200, "application/json", serde_json::to_string(&diagnosis::analyze(&recent))?)
                }
                "/api/gpu" => {
                    let g = gpu_state.lock().map_err(|_| std::io::Error::other("GPU worker unavailable"))?;
                    (200, "application/json", serde_json::to_string(&*g)?)
                }
                "/api/storage" => {
                    let a = archive.lock().map_err(|_| std::io::Error::other("archive unavailable"))?;
                    let failed = *archive_error.lock().map_err(|_| std::io::Error::other("archive unavailable"))?;
                    let count = a.as_ref().and_then(|db| db.count().ok());
                    let status = if a.is_none() { "disabled" } else if failed || count.is_none() { "error" } else { "ok" };
                    (200, "application/json", serde_json::json!({"status":status,"samples":count,"retain_hours":retain_hours}).to_string())
                }
                "/api/archive" => {
                    let a = archive.lock().map_err(|_| std::io::Error::other("archive unavailable"))?;
                    match a.as_ref() {
                        None => (409, "application/json", "{\"error\":\"archive disabled\"}".to_string()),
                        Some(db) => match db.latest(3600) {
                            Ok(samples) => (200, "application/json", serde_json::to_string(&samples)?),
                            Err(_) => (503, "application/json", "{\"error\":\"archive unavailable\"}".to_string()),
                        }
                    }
                }
                "/health" => (200, "application/json", "{\"status\":\"ok\"}".to_string()),
                _ => (404, "text/plain", "Not found".to_string()),
            }
        };
        let response = Response::from_string(body).with_status_code(StatusCode(status))
            .with_header(Header::from_bytes("Content-Type", content_type).expect("static content type"))
            .with_header(Header::from_bytes("Cache-Control", "no-store").expect("static header"))
            .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").expect("static header"))
            .with_header(Header::from_bytes("Content-Security-Policy", "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'").expect("static header"));
        let _ = request.respond(response);
    }
    Ok(())
}
