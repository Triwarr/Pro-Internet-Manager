"use strict";
const $ = id => document.getElementById(id);
const STORE = "pim-key";
let key = null;
let show = "active";
let jobs = [];
let timer = null;

const read = () => { try { return localStorage.getItem(STORE); } catch { return null; } };
const write = value => { try { value ? localStorage.setItem(STORE, value) : localStorage.removeItem(STORE); } catch {} };

async function call(method, path, body) {
  const stop = new AbortController();
  const limit = setTimeout(() => stop.abort(), 12000);
  try {
    const response = await fetch("/api/" + path, {
      method, signal: stop.signal, cache: "no-store",
      headers: Object.assign({}, key ? { Authorization: "Bearer " + key } : {}, body ? { "Content-Type": "application/json" } : {}),
      body: body ? JSON.stringify(body) : undefined
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw Object.assign(new Error(data.error || "The computer answered " + response.status), { status: response.status });
    return data;
  } finally {
    clearTimeout(limit);
  }
}

function lost(title, text) {
  clearTimeout(timer);
  $("connected").hidden = true;
  $("lost").hidden = false;
  if (title) $("lost-title").textContent = title;
  if (text) $("lost-text").textContent = text;
  $("state").textContent = "Not connected";
}

function size(bytes) {
  if (!bytes) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let n = 0;
  while (bytes >= 1024 && n < 4) { bytes /= 1024; n++; }
  return bytes.toFixed(n > 1 ? 1 : 0) + " " + units[n];
}

function info(job) {
  const parts = [job.status];
  if (job.total) parts.push(job.done > 0 && job.state !== "done" ? size(job.done) + " of " + size(job.total) : size(job.total));
  if (job.state === "downloading" && job.speed) parts.push(size(job.speed) + "/s");
  if (job.state === "downloading" && job.eta) parts.push(job.eta);
  return parts.join(" · ");
}

// The rows stay the same elements, so a tap never lands on another download.
const rows = new Map();
function row(job) {
  let r = rows.get(job.id);
  if (!r) {
    const li = document.createElement("li");
    const name = document.createElement("span"), text = document.createElement("span"), button = document.createElement("button"), bar = document.createElement("progress");
    name.className = "name"; text.className = "info"; bar.max = 100;
    button.type = "button";
    button.addEventListener("click", () => act(job.id, button));
    li.append(name, text, button, bar);
    r = { li, name, text, button, bar };
    rows.set(job.id, r);
  }
  r.name.textContent = job.name;
  r.text.textContent = info(job);
  r.text.classList.toggle("error", job.state === "error");
  const running = job.state === "downloading" || job.state === "queued";
  r.action = running ? "pause" : "resume";
  r.button.hidden = job.state === "done" || job.state === "waiting";
  r.button.textContent = running ? "Pause" : job.state === "error" ? "Retry" : "Resume";
  r.button.setAttribute("aria-label", r.button.textContent + " " + job.name);
  r.bar.hidden = job.state === "done" || job.state === "waiting";
  r.bar.value = job.progress;
  r.bar.setAttribute("aria-label", "Progress of " + job.name);
  return r.li;
}

function draw() {
  const visible = jobs.filter(j => show === "all" || (j.state === "done") === (show === "done"));
  const list = $("list");
  const wanted = visible.map(row);
  wanted.forEach((li, i) => { if (list.children[i] !== li) list.insertBefore(li, list.children[i] || null); });
  while (list.children.length > wanted.length) list.lastChild.remove();
  for (const id of rows.keys()) if (!jobs.some(j => j.id === id)) rows.delete(id);
  $("empty").hidden = visible.length > 0;
  $("empty").textContent = show === "done" ? "Nothing finished yet." : show === "all" ? "The list is empty. Add a link above." : "No active downloads. Add a link above.";
}

async function act(id, button) {
  button.disabled = true;
  try {
    await call("POST", rows.get(id).action, { id });
  } catch (error) {
    say(error.message, true);
  }
  setTimeout(() => { button.disabled = false; poll(); }, 700);
}

function say(text, error) {
  $("message").textContent = text;
  $("message").classList.toggle("error", Boolean(error));
}

async function poll() {
  clearTimeout(timer);
  if (document.hidden) return;
  let next = 2000;
  try {
    const data = await call("GET", "list");
    jobs = data.jobs;
    const speed = jobs.reduce((sum, j) => sum + (j.state === "downloading" ? j.speed : 0), 0);
    $("state").textContent = "Connected" + (speed ? " · " + size(speed) + "/s" : "") + (data.slow ? " · slow mode" : "");
    draw();
  } catch (error) {
    if (error.status === 401) {
      write(null);
      key = null;
      return lost("This phone was removed", null);
    }
    $("state").textContent = error.status ? error.message : "The computer does not answer. Trying again…";
    next = error.status === 429 ? 60000 : 5000;
  }
  timer = setTimeout(poll, next);
}

$("add").addEventListener("submit", async event => {
  event.preventDefault();
  const url = $("url").value.trim();
  if (!url) return $("url").focus();
  try {
    await call("POST", "add", { url });
    $("url").value = "";
    say("Sent to the computer.");
    setTimeout(poll, 700);
  } catch (error) {
    say(error.message, true);
  }
});

document.querySelectorAll("nav button").forEach(button => button.addEventListener("click", () => {
  show = button.dataset.show;
  document.querySelectorAll("nav button").forEach(b => b.setAttribute("aria-pressed", String(b === button)));
  draw();
}));
document.addEventListener("visibilitychange", () => { if (!document.hidden && key) poll(); });

async function start() {
  const code = new URLSearchParams(location.hash.slice(1)).get("connect");
  if (location.hash) history.replaceState(null, "", location.pathname);
  key = read();
  if (code) {
    try {
      const answer = await call("POST", "pair", { code });
      key = answer.key;
      write(key);
      if (read() !== key) say("This browser does not keep the connection (private mode?). You will need a new code next time.", true);
    } catch (error) {
      if (!key) return lost("This phone is not connected", error.message);
    }
  }
  if (!key) return lost();
  $("connected").hidden = false;
  poll();
}
// A new code can be scanned while this page is open.
window.addEventListener("hashchange", start);
start();
