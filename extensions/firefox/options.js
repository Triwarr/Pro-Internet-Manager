"use strict";

const $ = id => document.getElementById(id);

async function load() {
  const settings = await browser.storage.local.get({ apiPort: 18500, takeover: false, startApp: false, pasteKey: "" });
  $("port").value = settings.apiPort;
  $("takeover").checked = Boolean(settings.takeover);
  $("startApp").checked = Boolean(settings.startApp);
  $("key").value = settings.pasteKey;
}

function show(text, error) {
  $("status").textContent = text;
  $("status").className = "status" + (error ? " error" : "");
}

// Returns false when the pasted key is not a key.
async function save() {
  const port = Math.max(1024, Math.min(65535, Number($("port").value) || 18500));
  const pasteKey = $("key").value.trim().toLowerCase();
  if (pasteKey && !/^[0-9a-f]{64}$/.test(pasteKey)) {
    show("That is not a connection key. Copy it in the app: Options > Browser extension.", true);
    return false;
  }
  await browser.storage.local.set({ apiPort: port, takeover: $("takeover").checked, startApp: $("startApp").checked, pasteKey });
  show("Saved.");
  return true;
}

async function test() {
  if (!(await save())) return;
  show("Testing\u2026");
  const answer = await browser.runtime.sendMessage({ type: "hello" });
  if (answer && answer.ok) show("Connected, with a safe connection.");
  else show((answer && answer.error) || "Not reachable.", true);
}

document.addEventListener("DOMContentLoaded", async () => {
  await load();
  $("save").addEventListener("click", save);
  $("test").addEventListener("click", test);
});
