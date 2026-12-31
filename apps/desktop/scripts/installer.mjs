// Installs, updates and removes Qne with the built installer.
// Usage, only on a computer that is thrown away:
// node scripts/installer.mjs <folder of the installer> <qne-desktop.exe built with dev-modules>
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { PROFILE, powershell, run, temporaryDirectory, until } from "./app.mjs";
import { serveUpdates } from "./updates.mjs";

if (!process.env.CI) {
  console.error("This installs Qne and deletes its data. It runs only on CI.");
  process.exit(2);
}

const MAX_BYTES = 20_000_000; // Specification, section 31.
const { LOCALAPPDATA, APPDATA } = process.env;
const program = join(LOCALAPPDATA, "Qne");
const exe = join(program, "qne-desktop.exe");
const data = join(LOCALAPPDATA, "com.kaiwen.qne");
const shortcut = join(APPDATA, "Microsoft/Windows/Start Menu/Programs/Qne.lnk");
const kept = join(data, "profile", "kept.txt");
const KEY = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Qne";

const [folder, development] = process.argv.slice(2);
const found = readdirSync(folder).filter((name) => name.endsWith("-setup.exe"));
assert.equal(found.length, 1, "one installer");
const setup = join(folder, found[0]);
assert.ok(statSync(setup).size < MAX_BYTES, "the installer is small enough");

// The setup of WebView2 in it came from the network when it was built.
const webview = join(LOCALAPPDATA, "tauri/MicrosoftEdgeWebview2Setup.exe");
const signature = powershell(`$signed = Get-AuthenticodeSignature '${webview}'
  "$($signed.Status) $($signed.SignerCertificate.Subject)"`);
assert.match(signature, /^Valid CN=Microsoft Corporation,/);

const start = (file, ...args) => {
  const { status, error } = spawnSync(file, args, { timeout: 120_000 });
  if (error) throw error;
  return status;
};
const install = (...args) => start(setup, "/S", ...args);
// It starts a copy of itself and returns at once, so wait for the last thing it does.
const uninstall = async (...args) => {
  start(join(program, "uninstall.exe"), "/S", ...args);
  await until("the program is removed", () => !existsSync(program)).catch((error) => {
    const left = existsSync(program) ? readdirSync(program, { recursive: true }) : [];
    const busy = powershell(`(Get-Process | Where-Object Path -like '${program}*').Path`);
    // Once only the empty folder was left, and nobody knows what had held it.
    const names = powershell(`(Get-Process | Where-Object Name -match 'qne|webview|uninst|Un_|Au_' |
      ForEach-Object { "$($_.Name) $($_.Id)" }) -join ', '`);
    let folder = "is gone now";
    try {
      if (existsSync(program)) rmdirSync(program);
      if (existsSync(program)) folder = "is still there";
    } catch ({ code }) {
      folder = `cannot be removed: ${code}`;
    }
    throw new Error(
      `${error.message}; left: ${left.join(", ")}; still running: ${busy}; ` +
        `others: ${names}; the folder ${folder}`,
    );
  });
  await until("Windows no longer lists it", () => value("DisplayVersion") === "");
};
const value = (name) =>
  powershell(`(Get-ItemProperty '${KEY}' -ErrorAction SilentlyContinue).${name}`).trim();
const original = () => readFileSync(exe).subarray(0, 2).toString() === "MZ";

assert.ok(!existsSync(program) && !existsSync(data), "nothing of Qne is here yet");

assert.equal(install(), 0);
assert.ok(original());
const version = value("DisplayVersion");
assert.match(version, /^\d+\.\d+\.\d+$/);
assert.equal(value("Publisher"), "Kaiwen Technologies");
// Windows shows notifications only for a program with this ID on its shortcut (ADR-0015).
const id =
  powershell(`$folder = (New-Object -ComObject Shell.Application).Namespace('${join(shortcut, "..")}')
  $folder.ParseName('Qne.lnk').ExtendedProperty('System.AppUserModel.ID')`).trim();
assert.equal(id, "com.kaiwen.qne");
console.log(`installed ${version}`);

mkdirSync(join(data, "profile"), { recursive: true });
writeFileSync(kept, "kept");

// An older installer changes nothing.
powershell(`Set-ItemProperty '${KEY}' DisplayVersion '99.0.0'`);
writeFileSync(exe, "newer");
assert.notEqual(install(), 0, "refused");
assert.equal(readFileSync(exe, "utf8"), "newer");
console.log("an older version is refused");

powershell(`Set-ItemProperty '${KEY}' DisplayVersion '0.0.0-old'`);
assert.equal(install("/UPDATE"), 0);
assert.ok(original(), "the program was replaced");
assert.equal(value("DisplayVersion"), version);

// A running Qne is closed first.
const env = { ...process.env, QNE_DATA_DIR: temporaryDirectory("installer") };
const running = spawn(exe, { env, stdio: "ignore" });
const ended = new Promise((resolve) => running.once("exit", resolve));
await until("Qne runs", () => existsSync(join(env.QNE_DATA_DIR, "qne.lock")));
assert.equal(install("/UPDATE"), 0);
await ended;
assert.ok(original() && existsSync(shortcut));
assert.equal(readFileSync(kept, "utf8"), "kept");
console.log("updated, also while it runs");

// Qne updates itself. The one that does it is a build that trusts the keys of this test, but the
// installer is the real one.
powershell(`Set-ItemProperty '${KEY}' DisplayVersion '0.0.0-old'`);
writeFileSync(exe, "older");
const { releases, served, url, env: updates } = await serveUpdates();
served.installer = readFileSync(setup);
releases.publish("99.0.0", served.installer, url);
const own = { ...PROFILE, ...updates, QNE_DATA_DIR: temporaryDirectory("update") };
await run(development, 9500, own, async (shell, app) => {
  const found = "document.body.textContent.includes('99.0.0')";
  await until("the new version is found", () => shell.evaluate(found));
  // Its answer may never come, because Qne ends.
  await shell.evaluate(`void window.__TAURI_INTERNALS__
    .invoke("install_qne_update", { version: "99.0.0" })
    .catch((error) => { document.body.textContent = "refused: " + error; })`);
  await until("Qne has ended", () => app.exitCode !== null, 60_000);
  assert.equal(app.exitCode, 0);
});
await until("the program is replaced", () => original(), 120_000);
const started = `Get-Process qne-desktop -ErrorAction SilentlyContinue |
  Where-Object Path -eq '${exe}'`;
await until("Qne starts again", () => powershell(`(${started}).Id`) !== "", 60_000);
assert.equal(value("DisplayVersion"), version);
assert.equal(readFileSync(kept, "utf8"), "kept");
// Stopping returns before the program has ended, and until then Windows keeps its file.
powershell(`${started} | ForEach-Object { Stop-Process $_ -Force; $_.WaitForExit(20000) }`);
console.log("Qne updated itself and started again");

await uninstall();
assert.ok(!existsSync(shortcut));
assert.equal(readFileSync(kept, "utf8"), "kept", "the data stays");
console.log("uninstalled, and the data is kept");

assert.equal(install(), 0);
await uninstall("/DELETEAPPDATA");
await until("the data is deleted", () => !existsSync(data));
console.log("uninstalled with the data, because it was asked for");
// The server is still listening.
process.exit(0);
