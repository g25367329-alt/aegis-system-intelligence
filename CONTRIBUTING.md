# Contributing to AEGIS

1. Create a branch with a narrowly scoped change.
2. Run `cargo fmt`, `cargo test --all-targets`, and `cargo build --release`.
3. Run `python scripts/smoke.py` against the release binary.
4. Include tests for counter resets, invalid input and platform-specific behavior when applicable.
5. Update the schema documentation if the recording format changes. Never silently change metric units.
6. Do not include real diagnostic recordings, credentials, personal process data, or benchmark claims without reproducible evidence.

Security reports should not include private telemetry in public Issues.
