"""Browser integration test against the actual compiled collector (not a mock)."""
import json
import pathlib
import subprocess
import time
import tempfile
import urllib.request
from playwright.sync_api import sync_playwright, expect

root = pathlib.Path(__file__).resolve().parents[1]
out = root / "qa"
out.mkdir(exist_ok=True)
port = 18766
base = f"http://127.0.0.1:{port}"
tmp = tempfile.TemporaryDirectory()
process = subprocess.Popen([str(root / "target/release/aegis"), "serve", "--port", str(port), "--database", str(pathlib.Path(tmp.name) / "browser.db")])
try:
    for _ in range(60):
        try:
            with urllib.request.urlopen(base + "/api/samples", timeout=1) as r:
                if json.load(r):
                    break
        except OSError:
            pass
        time.sleep(0.25)
    else:
        raise AssertionError("collector did not start")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        page = browser.new_page(viewport={"width":1487,"height":1058}, device_scale_factor=1, accept_downloads=True)
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(base)
        page.get_by_text("Local collector", exact=True).wait_for(timeout=15000)
        page.locator("#process-rows tr").first.wait_for()
        assert page.locator("#cpu").inner_text() != "—"
        expect(page.locator("#diagnostics-status")).to_contain_text("live samples", timeout=15000)
        pid = page.locator("#process-rows tr").first.locator("td").nth(1).inner_text()
        page.locator("#search").fill(pid)
        assert page.locator("#process-rows tr").count() >= 1
        assert pid in page.locator("#process-rows").inner_text()
        page.locator("#search").fill("")
        page.locator("#pause").click()
        assert page.locator("#status").inner_text() == "Paused"
        page.locator("#pause").click()
        page.locator("#window").select_option("30")
        assert "samples" in page.locator("#timeline-subtitle").inner_text()
        page.get_by_role("button", name="Processes", exact=True).click()
        assert page.locator("#all-process-rows tr").count() > 0
        assert page.locator("#gpu-panel").is_visible()
        page.locator("#processes button[data-sort='memory_bytes']").click()
        assert "▾" in page.locator("#processes button[data-sort='memory_bytes']").inner_text()
        page.get_by_role("button", name="Sessions", exact=True).click()
        page.locator("#archive-load").click(timeout=15000)
        page.get_by_text("Local session replay", exact=True).wait_for()
        page.get_by_role("button", name="Sessions", exact=True).click()
        page.locator("#back-live").click()
        page.get_by_role("button", name="Sessions", exact=True).click()
        with page.expect_download() as downloaded:
            page.locator("#export-history").click()
        data = pathlib.Path(downloaded.value.path()).read_bytes()
        assert json.loads(data.splitlines()[0])["schema_version"] == 1
        fixture = json.loads(data.splitlines()[0])
        fixture.pop("gpu", None)
        def recording(name, samples):
            return {"name": name+".jsonl","mimeType":"text/plain","buffer":"\n".join(map(json.dumps,samples)).encode()}
        baseline = recording("baseline",[dict(fixture,cpu_percent=25)])
        samples = [dict(fixture,cpu_percent=15,timestamp_ms=i*5000,gpu={"status":"ok","timestamp_ms":i*5000,"devices":[{"name":"Fixture GPU","index":0,"utilization_percent":i*20,"memory_used_mib":2048}]}) for i in [1,2]]
        candidate = recording("candidate",samples)
        page.locator("#baseline").set_input_files(baseline)
        page.locator("#candidate").set_input_files(candidate)
        page.locator("#compare").click()
        expect(page.locator("#comparison")).to_contain_text("-10.0 pp")
        expect(page.locator("#comparison")).to_contain_text("2048.0 MiB")
        page.locator("#import").set_input_files(candidate)
        expect(page.locator("#page-title")).to_have_text("Session replay")
        page.get_by_role("button", name="Processes", exact=True).click()
        expect(page.locator("#gpu-devices")).to_contain_text("2 distinct readings")
        page.get_by_role("button", name="Sessions", exact=True).click()
        page.locator("#back-live").click()
        page.get_by_role("button", name="Sessions", exact=True).click()
        page.locator("#import").set_input_files({"name":"test.jsonl","mimeType":"text/plain","buffer":data})
        page.get_by_text("Local session replay", exact=True).wait_for()
        expect(page.locator("#page-title")).to_have_text("Session replay")
        page.get_by_role("button", name="Sessions", exact=True).click()
        page.locator("#back-live").click()
        assert page.locator("#page-title").inner_text() == "Live telemetry"
        page.get_by_text("Local collector", exact=True).wait_for()
        page.locator("#record").click()
        assert "Stop" in page.locator("#record").inner_text()
        with page.expect_download() as recording:
            page.locator("#record").click()
        assert pathlib.Path(recording.value.path()).read_text().strip()
        page.locator("#notice").evaluate("(el) => { el.hidden = true }")
        page.locator("#window").select_option("60")
        page.locator("#overview button[data-sort='cpu_percent']").click()
        page.wait_for_timeout(12000)
        page.screenshot(path=str(out / "aegis-desktop.png"), full_page=True)
        page.set_viewport_size({"width":390,"height":844})
        page.screenshot(path=str(out / "aegis-mobile.png"), full_page=True)
        assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
        assert not errors, errors
        print("PASS: live dashboard, process filter and sort, pause/resume, chart window, recording, import/replay, export, mobile layout")
        browser.close()
finally:
    process.terminate()
    process.wait(timeout=10)
    tmp.cleanup()
