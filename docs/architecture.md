# Architecture and tradeoffs

## Data flow and invariants

The collector is the only source of samples. Every sample has schema_version=1, an epoch timestamp, actual elapsed interval, system CPU in [0,100], memory in bytes and network deltas normalized to bytes/sec. Sysinfo supplies platform-specific observations. The first CPU refresh is delayed at least 250 ms, so the percentage is not based on two immediate readings.

The browser receives an immutable JSON snapshot of the last 300 samples. The worker samples once per second; a failed HTTP request cannot stop it. No telemetry leaves the machine automatically. The server binds to 127.0.0.1, rejects non-local Host values and non-GET requests, does not expose a filesystem, applies a same-origin CSP, and disables response caching. It is not designed for remote multi-user deployment.

## Statistical detector

For an observation x, compute mean and population standard deviation from the previous observations only. Score = (x - mean) / max(standard deviation, floor). Raise an event when score >= 3.5; insert x after evaluation. Floors: CPU 2 percentage points, memory 1 percentage point, network 65536 B/s. The history is capped at 60 measurements. This is a simple transparent detector, not machine learning, and sustained workload changes adapt into the baseline.

## Session format

UTF-8 NDJSON, one complete Sample object per line. Each record includes schema_version and timestamp_ms. CLI replay streams input and reports invalid line numbers; no database required. The dashboard can export up to 300 historical samples or record up to 3600 samples, and import files up to 32 MiB. It presents the final observed sample and selected history window.

## Scope

AEGIS 0.1 focuses on a usable cross-platform collector, stable data format, local dashboard, diagnostics and CI. It intentionally excludes privilege escalation, process termination, packet inspection, cloud uploads and invented performance claims. GPU, profiling and durable storage should be introduced as isolated adapters with hardware-specific tests.


## Optional providers (0.2)

A separate polling thread invokes NVIDIA's driver utility at five-second intervals; a three-second timeout prevents a stalled process from blocking system collection. Schema v1 now includes an optional gpu snapshot. Cached readings retain their poll timestamp and expire after 15 seconds.

The optional SQLite archive stores schema-v1 samples by timestamp, prunes expired records transactionally, and exposes a bounded replay endpoint. Storage errors are exposed in the status endpoint. The in-memory live buffer remains active even if a database write fails. The archive is disabled unless a path is supplied.


## 0.3 — Targeted profiling and desktop

The targeted profiler refreshes a specific PID, checks its OS-reported start time on every poll and stops if access is lost or identity changes. The first refresh initializes the CPU/disk baseline; subsequent observations use actual elapsed time. The CLI outputs JSON and the desktop keeps 120 observations. This is resource-level profiling, not stack sampling.

The native egui/glow desktop is an optional Cargo feature and connects directly to the Rust collector via an in-process bounded snapshot buffer. No HTTP service is required. The web diagnostics endpoint computes findings over up to 12 recent live samples. CPU and RAM rules trigger at 90% or higher in at least 75% of at least five observations; low-capacity findings use the latest volume sample. Rules identify potential pressure, not causation.
