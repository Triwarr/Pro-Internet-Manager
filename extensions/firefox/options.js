"use strict";

const $ = id => document.getElementById(id);

const NATIVE = { permissions: ["nativeMessaging"] };

async function load() {
  const settings = await browser.storage.local.get({ apiPort: 18500, takeover: false });
  $("port").value = settings.apiPort;
  $("takeover").checked = Boolean(settings.takeover);
  const stored = await browser.storage.local.get({ startApp: false });
  $("startApp").checked = stored.startApp && await browser.permissions.contains(NATIVE);
}

async function save() {
  const port = Math.max(1024, Math.min(65535, Number($("port").value) || 18500));
  await browser.storage.local.set({ apiPort: port, takeover: $("takeover").checked });
  $("status").textContent = "Saved.";
  $("status").className = "status";
}

function show(text, error) {
  $("status").textContent = text;
  $("status").className = "status" + (error ? " error" : "");
}

// The app writes (or removes) the file that tells the browser where it is, so it must run now.
async function toggleStart() {
  const box = $("startApp");
  const on = box.checked;
  try {
    // First, because the browser only asks right after a click.
    if (on && !(await browser.permissions.request(NATIVE))) {
      box.checked = false;
      return show("Without this permission the browser cannot start the app.", true);
    }
    const port = Math.max(1024, Math.min(65535, Number($("port").value) || 18500));
    let response;
    try {
      response = await fetch("http://127.0.0.1:" + port + "/native", {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ on })
      });
    } catch (_) {
      if (on) throw new Error("Start Pro Internet Manager once by hand, then tick this again.");
    }
    if (on && !response.ok) throw new Error(response.status === 404 ? "This needs Pro Internet Manager 0.7.0 or newer." : "The app could not set this up (see its log).");
    await browser.storage.local.set({ startApp: on });
    if (!on) await browser.permissions.remove(NATIVE);
    show(on ? "Done. A download now starts the app when it is not running." : "Switched off.");
  } catch (error) {
    box.checked = !on;
    if (on) await browser.permissions.remove(NATIVE).catch(() => {});
    show(error.message, true);
  }
}

async function test() {
  const port = Math.max(1024, Math.min(65535, Number($("port").value) || 18500));
  try {
    const response = await fetch("http://127.0.0.1:" + port + "/ping", { cache: "no-store" });
    $("status").textContent = response.ok ? "Connected on port " + port + "." : "No valid response.";
    $("status").className = "status" + (response.ok ? "" : " error");
  } catch (error) {
    $("status").textContent = "Not reachable: " + error.message;
    $("status").className = "status error";
  }
}

document.addEventListener("DOMContentLoaded", async () => {
  await load();
  $("save").addEventListener("click", save);
  $("test").addEventListener("click", test);
  $("startApp").addEventListener("change", toggleStart);
});
