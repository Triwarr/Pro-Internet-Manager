// Sends a download to the running app the way the browser extension does it, encrypted with the key.
// node send.js <url>
const crypto = require("crypto"), fs = require("fs"), os = require("os"), path = require("path");
const base = process.platform === "win32" ? process.env.APPDATA
  : process.platform === "darwin" ? path.join(os.homedir(), "Library/Application Support")
  : process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config");
const key = Buffer.from(fs.readFileSync(path.join(base, "Pro Internet Manager", "browser-key"), "utf8").trim(), "hex");

(async () => {
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv("aes-256-gcm", key, iv).setAAD(Buffer.from("pim-request"));
  const text = JSON.stringify({ time: Math.floor(Date.now() / 1000), url: process.argv[2] });
  const data = Buffer.concat([cipher.update(text), cipher.final(), cipher.getAuthTag()]);
  const response = await fetch("http://127.0.0.1:18500/sealed", { method: "POST", body: JSON.stringify({ iv: iv.toString("hex"), data: data.toString("hex") }) });
  if (!response.ok) throw new Error("HTTP " + response.status);
  const answer = await response.json(), sealed = Buffer.from(answer.data, "hex");
  const open = crypto.createDecipheriv("aes-256-gcm", key, Buffer.from(answer.iv, "hex")).setAAD(Buffer.from("pim-answer:" + iv.toString("hex"))).setAuthTag(sealed.subarray(-16));
  const result = JSON.parse(Buffer.concat([open.update(sealed.subarray(0, -16)), open.final()]));
  console.log(JSON.stringify(result));
  process.exit(result.ok ? 0 : 1);
})().catch(error => { console.error(String(error)); process.exit(1); });
