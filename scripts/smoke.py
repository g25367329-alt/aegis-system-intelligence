"""Cross-platform smoke test using only Python's standard library."""
import json
import pathlib
import subprocess
import sys
import time
import urllib.request
import urllib.error

exe = pathlib.Path("target/release/aegis" + (".exe" if sys.platform == "win32" else "")).resolve()
base = "http://127.0.0.1:18765"
proc = subprocess.Popen([str(exe), "serve", "--port", "18765"])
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
    print("PASS: live samples, UI assets, loopback Host validation")
finally:
    proc.terminate()
    proc.wait(timeout=10)
