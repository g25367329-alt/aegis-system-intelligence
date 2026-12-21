<div align="center">

# AEGIS
**Performance Intelligence**

Real-time observability. Reproducible diagnostics. No cloud dependency.

[![CI](https://github.com/g25367329-alt/aegis-system-intelligence/actions/workflows/ci.yml/badge.svg)](https://github.com/g25367329-alt/aegis-system-intelligence/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-60e8c0)](LICENSE)

</div>

Investigate frame spikes on Windows, compare two workloads, and inspect nearby CPU, RAM and NVIDIA readings. AEGIS runs locally with a native Rust desktop UI, a CLI and an optional loopback dashboard.

[Windows x64 ZIP](https://github.com/g25367329-alt/aegis-system-intelligence/releases/latest/download/aegis-windows-x86_64.zip) · [Linux x64](https://github.com/g25367329-alt/aegis-system-intelligence/releases/latest/download/aegis-linux-x86_64.tar.gz) · [Verification run](https://github.com/g25367329-alt/aegis-system-intelligence/actions/runs/50842720396)

![Performance Lab](docs/aegis-frames.png)

*Native Linux CI screenshot using synthetic frame intervals for repeatable chart verification. Live capture is Windows-only.*

<details>
<summary>Explore the desktop with live Linux runner telemetry</summary>

![Command center](docs/aegis-native.png)

![Capture lab](docs/aegis-capture.png)

![Processes](docs/aegis-processes.png)

</details>

## Performance Intelligence 0.7.1

- **Performance lab** — select a rendering PID in Processes, choose Use PID and record 30 seconds with Intel PresentMon on Windows. Keep PresentMon.exe next to aegis-desktop.exe. Windows may require Performance Log Users membership or elevated tracing permissions. CSV import also works on Linux.
- **Benchmark** — record A and B separately, compare average FPS, low FPS and P99, then copy the comparison. The longest process/swap-chain stream by interval count wins. Use the same workload. For direct captures, the eight longest spikes can be matched by QPC to nearby CPU and RAM samples (1.25 s tolerance) and GPU 0 (2.5 s). Independent CSV imports do not guess host timestamps. FrameTime and CPUFrameTime are fallbacks for CSV without MsBetweenPresents. These are submission or CPU cadence metrics, not displayed FPS.
- **Low FPS** — 1000 divided by mean milliseconds of the slowest 1% or 0.1% (rounded up, minimum 100 or 1000 intervals respectively). Spikes exceed both twice the median and 33.333 ms. Long charts retain the maximum per bucket. Comparison uses all valid intervals.
- **System timeline** — zoom CPU, RAM, GPU and VRAM history. On Windows, opt in to a 30-second FerrisETW trace of process start and exit events. The last 256 callback times and PIDs stay in memory.
- **GPU** — nvml-wrapper reads NVIDIA sensors every two seconds without invoking nvidia-smi. Missing sensors stay unavailable. Clock-limit flags may include idle states. Freeze view pauses host display only.
- **Dependencies** — [Intel PresentMon](https://github.com/GameTechDev/PresentMon), [FerrisETW](https://github.com/n4r1b/ferrisetw), [nvml-wrapper](https://github.com/rust-nvml/nvml-wrapper), [egui_plot](https://github.com/emilk/egui_plot), [Lucide](https://github.com/lucide-icons/lucide). SVG strokes recolored for dark mode. See bundled notices.

## Quick start
 
[Windows x64](https://github.com/g25367329-alt/aegis-system-intelligence/releases/latest/download/aegis-windows-x86_64.zip) · [Linux x64](https://github.com/g25367329-alt/aegis-system-intelligence/releases/latest/download/aegis-linux-x86_64.tar.gz) · [Checksums](https://github.com/g25367329-alt/aegis-system-intelligence/releases/latest/download/SHA256SUMS.txt)

Extract the archive and launch **aegis-desktop**. For the browser dashboard, run **aegis serve**.

To build from source, install stable Rust and run the following commands.

```bash
git clone https://github.com/g25367329-alt/aegis-system-intelligence.git
cd aegis-system-intelligence
cargo build --release
cargo run --release -- serve
```

Open **http://127.0.0.1:8765**. The first live sample appears after approximately one second.

Get a platform binary from [Releases](https://github.com/g25367329-alt/aegis-system-intelligence/releases) or a successful [GitHub Actions build](https://github.com/g25367329-alt/aegis-system-intelligence/actions). Extract the archive and run `aegis serve` (Windows: `aegis.exe serve`).

## Features

| Capability | Implementation |
|---|---|
| CPU / RAM / swap | Live system-wide utilization |
| Network | Receive and transmit byte rates across visible interfaces |
| Processes | Top CPU and memory candidates, PID, RSS and disk byte deltas |
| Storage | Volume capacity and free space |
| Native desktop | Rust/egui live telemetry and PID profiling |
| Process profiling | Targeted CPU, RSS, disk deltas, bounded trace and identity checking |
| Pressure analysis | Sustained CPU/RAM and storage-capacity indicators |
| NVIDIA GPU | Optional live and recorded GPU utilization, VRAM and temperature via NVML |
| SQLite archive | Opt-in persistent history with configurable retention and browser replay |
| Anomalies | Rolling z-score with warm-up and minimum variance floors |
| Dashboard | Live timeline, pause, window selection, process filters and sorting |
| Diagnostics | JSON Lines recordings, local export and session import |
| CLI | Live monitor, finite recording, streaming summary and benchmark |
| Privacy | Loopback-only HTTP service with Host validation; no outbound telemetry |

## Incident intelligence 0.6.1

- **Native typography:** embedded Inter regular and bold (SIL OFL; license in assets), themed controls and chart hover details.
- **Incident desk:** rolling CPU/RAM timeline, CPU P95, peak observations, anomaly event detail and live PID profiling.
- **Capture lab:** save the displayed window, or independently record 30, 60 or 120 samples for baseline and incident. Freezing the screen does not stop recording.
- **Compare:** measured changes in CPU P95, peak CPU and peak RAM; incident process candidates ranked by observed peak CPU.
- **Export:** two JSONL recordings, machine-readable evidence JSON and a Markdown comparison report in a new local directory.
- **[Editable Figma design](https://www.figma.com/design/6ENR5JICroRlCHSZlhaWWM)** — example values, not captured telemetry. The native application uses real samples.

The recorded process list is limited to observed top CPU/RAM candidates; PID reuse inside a window may conflate observations. Anomaly and pressure signals are not proof of causation. Sessions stay in memory until exported.

## Desktop 0.5.0

A native dashboard with four dedicated views, fixed dark colors, live CPU/RAM history, graphics and disk details, process inspection, and pressure diagnostics. The original shield icon is embedded in the Windows executable and used for the native window. Graphics polling starts without a console window on Windows. The desktop refreshes when new telemetry arrives or when interacting with the window.

## Comparing sessions in 0.4.0

Record the same workload twice under comparable conditions, then open **Sessions → Compare recordings** or run the commands below.

```bash
aegis record --samples 60 --output baseline.jsonl
aegis record --samples 60 --output candidate.jsonl
aegis compare baseline.jsonl candidate.jsonl
```

The report subtracts baseline from candidate. CPU uses the arithmetic mean across host samples. RAM, GPU utilization, VRAM and temperature use peaks. Percentage changes are in percentage points. GPU peaks cover all devices and may come from different cards. Missing sensors yield null deltas. Browser comparison accepts up to 32 MiB per file.

**Processes** displays up to 300 host samples of GPU load history for each device in the latest reading. Recordings and opt-in SQLite archives retain the original hardware poll timestamps. Earlier JSONL files still open. Two distinct polls at or above 95% GPU load or VRAM allocation trigger a pressure indicator. Check workload timing before inferring a cause.

## New in 0.3.0 — Desktop & Process Intelligence

Run the **native desktop application** (`aegis-desktop.exe` on Windows or `./aegis-desktop` on Linux) without a browser or local HTTP server. The desktop includes live CPU and RAM plots, network throughput, pressure indicators, a searchable process list, and a targeted process profile. Select a process to track its CPU, RSS and disk byte deltas independently of ranking changes.

The CLI supports direct PID profiling, including processes outside the displayed top list:

```bash
aegis profile --pid 1234 --samples 30 --interval-ms 1000
cargo run --features desktop --bin aegis-desktop
```

The versioned live diagnostics API and web dashboard show sustained CPU/RAM utilization and low free capacity indicators. These are transparent heuristic rules, **not** causal attribution or OS scheduler traces. GPU and SQLite history remain available in the web dashboard/CLI; desktop is a dedicated live telemetry and PID profiling surface.

## Added in 0.2.0

Enable persistent history (off by default):

```bash
aegis serve --database aegis.db --retain-hours 24
aegis gpu
```

Open **Processes** to inspect live NVIDIA telemetry and **Sessions** to replay up to the latest 3,600 archived CPU/RAM/network samples. NVIDIA monitoring requires a working driver with NVML. Missing or unsupported sensors are explicitly identified; values are not simulated.

The SQLite database remains local and can contain process names. Retention is 1–168 hours; expired samples are removed on each successful write. SQLite may retain freed pages for reuse rather than shrinking the file immediately.

## Architecture

```mermaid
flowchart LR
    OS[Operating system] --> C[sysinfo collector]
    C --> M[Versioned sample model]
    M --> D[Rolling anomaly detector]
    D --> R[Bounded sample ring]
    R --> API[Loopback read-only HTTP API]
    API --> UI[Embedded dashboard]
    D --> CLI[Terminal monitor]
    D --> JSONL[JSON Lines recorder]
    JSONL --> Replay[Streaming summary]
```

The server embeds its assets in the binary. Sampling is isolated from HTTP requests by a bounded, shared ring buffer. The browser only reads telemetry; record/export/import operations remain local. The ring stores at most 300 samples. Process candidates are the union of the top 30 by CPU and memory; it is not an exhaustive process inventory.

## Command-line interface

```bash
# Live terminal monitor
cargo run --release -- watch

# Capture 60 samples without overwriting existing files
cargo run --release -- record --samples 60 --output session.jsonl

# Streaming summary: mean / peak CPU, peak RAM, anomaly count
cargo run --release -- replay session.jsonl

# Measure collector latency on this host
cargo run --release -- benchmark --samples 20

# Local dashboard on a different port
cargo run --release -- serve --port 8766
```

## Verification

```bash
cargo test --all-targets
cargo build --release
python scripts/smoke.py
```

CI builds and tests both Linux and Windows, runs a real sampling/record/replay/benchmark smoke test, validates HTTP routes and Host rejection, and uploads platform binaries. The Linux job also exercises the browser UI against the actual Rust collector and captures desktop/mobile QA screenshots. The CI badge is the source of truth for build status. Benchmark results are measured on the executing machine; no synthetic numbers are advertised.

## Engineering notes

- **Anomaly detection** uses a rolling 60-observation baseline and 3.5 z-score threshold, ignoring observations until five valid baseline samples exist. Alerts indicate statistical spikes, not root-cause attribution.
- **Process CPU** can exceed 100% because the value represents percent of one logical CPU. Aggregate CPU is bounded to 0–100%.
- **Network rates** use byte deltas divided by elapsed sample time. Virtual interfaces can be counted, so aggregate traffic is not unique internet throughput.
- **Recordings** include local process names and resource usage. Treat exported files as diagnostic data; share them only after review.
- AMD/Intel GPU support, per-device disk throughput, native installers, stack sampling and kernel tracing remain planned. Physical NVIDIA hardware validation requires a real NVIDIA-enabled machine; CI tests parsing and endpoint behavior.

See [architecture and tradeoffs](docs/architecture.md) and [contribution guide](CONTRIBUTING.md).

## License

MIT. See [LICENSE](LICENSE).
