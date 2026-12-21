"""Cross-platform smoke test using only Python's standard library."""
import json
import os
import pathlib
import subprocess
import sys
import time
import tempfile
import urllib.request
import urllib.error

exe = pathlib.Path("target/release/aegis" + (".exe" if sys.platform == "win32" else "")).resolve()
base = "http://127.0.0.1:18765"
tmp = tempfile.TemporaryDirectory()
database = pathlib.Path(tmp.name) / "history.db"
proc = subprocess.Popen([str(exe), "serve", "--port", "18765", "--database", str(database)])
try:
    for _ in range(40):
        try:
            with urllib.request.urlopen(base + "/api/samples", timeout=1) as r:
                samples = json.load(r)
            if samples:
                break
        except (OSError, urllib.error.URLError):
            pass
        time.sleep(0.25)
    else:
        raise AssertionError("collector did not produce live samples")
    s = samples[-1]
    assert 0 <= s["cpu_percent"] <= 100
    assert s["memory_total_bytes"] > 0
    assert s["schema_version"] == 1
    assert "gpu" in s and "status" in s["gpu"]
    assert isinstance(s["processes"], list)
    for endpoint, expected in [("/", b"AEGIS"), ("/app.js", b"/api/samples"), ("/style.css", b"--bg")]:
        with urllib.request.urlopen(base + endpoint, timeout=3) as r:
            assert expected in r.read()
    try:
        urllib.request.urlopen(urllib.request.Request(base + "/api/samples", headers={"Host": "invalid.test"}), timeout=3)
    except urllib.error.HTTPError as e:
        assert e.code == 403
    else:
        raise AssertionError("invalid Host was accepted")
    with urllib.request.urlopen(base + "/api/gpu") as r:
        gpu = json.load(r)
        assert gpu["status"] in ("initializing", "ok", "unavailable", "no_devices", "error", "timeout")
        assert isinstance(gpu["devices"], list)
    with urllib.request.urlopen(base + "/api/storage") as r:
        storage = json.load(r)
        assert storage["status"] == "ok" and storage["samples"] >= 1
    with urllib.request.urlopen(base + "/api/archive") as r:
        archived = json.load(r)
        assert archived and archived[-1]["schema_version"] == 1
        assert archived[0]["gpu"]["status"]
    with urllib.request.urlopen(base + "/api/diagnostics") as r:
        d = json.load(r)
        assert d["status"] in ("warming_up", "no_rule_triggered", "indicators_detected")
        assert isinstance(d["findings"], list)
    report = json.loads(subprocess.check_output([str(exe), "profile", "--pid", str(os.getpid()), "--samples", "2", "--interval-ms", "300"], text=True))
    assert report["status"] == "ok" and len(report["samples"]) == 2
    assert report["pid"] == os.getpid() and report["samples"][0]["rss_bytes"] > 0
    print("PASS: live targeted PID profile and diagnostic API")
    print("PASS: SQLite history and NVIDIA status")
    print("PASS: live samples, UI assets, loopback Host validation")
finally:
    proc.terminate()
    proc.wait(timeout=10)

    assert database.exists()
    import sqlite3
    from contextlib import closing
    with closing(sqlite3.connect(database)) as db:
        assert db.execute("SELECT COUNT(*) FROM samples").fetchone()[0] >= 1
    tmp.cleanup()
