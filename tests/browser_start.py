#!/usr/bin/env python3
"""Tests "start the app from the browser" on Windows, Linux and Mac.

browser_start.py <app> [--firefox]
The app must not be running. First like a browser does it: a message through a pipe. With --firefox also
with the real extension in Firefox (needs: pip install selenium, Firefox and geckodriver).
"""
import json, os, pathlib, struct, subprocess, sys, tempfile, time, urllib.request, zipfile

exe = str(pathlib.Path(sys.argv[1]).resolve())
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def running():
    try:
        return "version" in opener.open("http://127.0.0.1:18500/version", timeout=2).read().decode()
    except OSError:
        return False


def wait(check, seconds=40):
    end = time.time() + seconds
    while time.time() < end:
        if check():
            return True
        time.sleep(0.5)
    return False


def stop():
    if os.name == "nt":
        subprocess.run(["taskkill", "/f", "/im", os.path.basename(exe)], capture_output=True)
    else:
        subprocess.run(["pkill", "-f", exe])
    assert wait(lambda: not running(), 15), "the app does not stop"
    time.sleep(1)


def ok(text, good, more=""):
    print("OK:" if good else "FAILED:", text, more, flush=True)
    if not good:
        sys.exit(1)


ok("the app is not running", not running())
message = json.dumps({"start": True}).encode()
command = [exe, "chrome-extension://abcdefghijklmnopabcdefghijklmnop/", "--parent-window=0"]
if os.name == "nt":
    # The way Chrome does it.
    command = f'cmd.exe /d /s /c ""{exe}" chrome-extension://abcdefghijklmnopabcdefghijklmnop/ --parent-window=0"'
done = subprocess.run(command, input=struct.pack("=I", len(message)) + message, stdout=subprocess.PIPE, timeout=60)
answer = json.loads(done.stdout[4:]) if len(done.stdout) > 4 else None
ok("a message starts the app", answer == {"ok": True}, answer)
ok("the app goes on", running())

if "--firefox" in sys.argv:
    from selenium import webdriver
    from selenium.webdriver.common.by import By

    folder = pathlib.Path(__file__).resolve().parent.parent / "extensions/firefox"
    package = pathlib.Path(tempfile.mkdtemp()) / "extension.xpi"
    with zipfile.ZipFile(package, "w") as z:
        for file in folder.rglob("*"):
            if file.is_file():
                z.write(file, file.relative_to(folder).as_posix())
    page = "11111111-2222-3333-4444-555555555555"
    options = webdriver.FirefoxOptions()
    options.add_argument("-headless")
    options.set_preference("extensions.webextOptionalPermissionPrompts", False)
    options.set_preference("extensions.webextensions.uuids", json.dumps({"rust-download-manager@local": page}))
    service = webdriver.FirefoxService(env=dict(os.environ, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS="1"), service_args=["--allow-system-access"])
    browser = webdriver.Firefox(options=options, service=service)
    try:
        browser.install_addon(str(package), temporary=True)
        browser.set_context("chrome")
        browser.execute_script("gBrowser.selectedTab = gBrowser.addTrustedTab(arguments[0])", f"moz-extension://{page}/options.html")
        browser.set_context("content")
        time.sleep(3)
        browser.switch_to.window(browser.window_handles[-1])
        status = lambda: browser.find_element(By.ID, "status").text
        browser.find_element(By.ID, "startApp").click()
        ok("switched on in the extension", wait(lambda: status().startswith("Done"), 15), status())
        stop()
        send = "const done = arguments[0]; browser.runtime.sendMessage({ type: 'send', url: 'http://127.0.0.1:9/test.zip' }).then(done, e => done(String(e)))"
        browser.set_script_timeout(60)
        answer = browser.execute_async_script(send)
        ok("a download starts the app", isinstance(answer, dict) and answer.get("ok"), answer)
        browser.find_element(By.ID, "startApp").click()
        ok("switched off again", wait(lambda: status().startswith("Switched off"), 15), status())
    finally:
        browser.quit()
    time.sleep(2)
    ok("the app goes on without the browser", running())
stop()
