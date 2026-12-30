#!/usr/bin/env python3
"""Takes docs/screenshots/phone.png: the phone page with sample data. Needs: pip install playwright pillow, and Chrome."""
import io, json, pathlib, sys
from PIL import Image
from playwright.sync_api import sync_playwright

root = pathlib.Path(__file__).resolve().parent.parent
page_files = root / "app/src/phone"
GB, MB = 1024**3, 1024**2
def job(id, name, state, status, progress, total, speed=0, eta=""):
    return dict(id=id, name=name, state=state, status=status, progress=progress, done=int(total * progress / 100), total=int(total), speed=int(speed), eta=eta)
jobs = [
    job(1, "ubuntu-26.10-desktop-amd64.iso", "downloading", "Downloading", 66, 6.2 * GB, 13.1 * MB, "2m 44s left"),
    job(2, "holiday-video.mp4", "downloading", "Downloading", 31, 1.8 * GB, 4.2 * MB, "5m 02s left"),
    job(3, "project-backup.zip", "paused", "Paused", 57, 7.3 * GB),
    job(4, "lecture-week-08.mp3", "queued", "Waiting", 0, 52 * MB),
    job(5, "debian-13.3.0-amd64-netinst.iso", "done", "Finished", 100, 784 * MB),
    job(6, "photos-2026.zip", "done", "Finished", 100, 2.4 * GB),
    job(7, "concert-1080p.mp4", "done", "Finished", 100, 1.1 * GB),
]
def answer(route):
    path = route.request.url.split("/", 3)[3]
    if path == "api/list":
        return route.fulfill(content_type="application/json", body=json.dumps({"jobs": jobs, "slow": False}))
    name = path or "index.html"
    kind = {"html": "text/html", "js": "text/javascript", "css": "text/css"}[name.split(".")[-1]]
    route.fulfill(content_type=kind + "; charset=utf-8", body=(page_files / name).read_text())
with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=sys.argv[1] if len(sys.argv) > 1 else None)
    context = browser.new_context(viewport={"width": 390, "height": 700}, device_scale_factor=2, is_mobile=True, has_touch=True)
    context.add_init_script("localStorage.setItem('pim-key', 'sample')")
    page = context.new_page()
    page.route("**/*", answer)
    page.goto("https://phone.example/")
    page.wait_for_selector("#list li")
    shots = [page.screenshot()]
    page.click("[data-show=done]")
    page.wait_for_timeout(300)
    shots.append(page.screenshot())
    browser.close()
pictures = [Image.open(io.BytesIO(s)).convert("RGB") for s in shots]
w, h = pictures[0].size
out = Image.new("RGB", (2 * w + 120, h + 80), "#1b2218")
for i, picture in enumerate(pictures):
    out.paste(picture, (40 + i * (w + 40), 40))
out.save(root / "docs/screenshots/phone.png")
