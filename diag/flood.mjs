import { exec } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";
import { run, targets, temporaryDirectory } from "../apps/desktop/scripts/app.mjs";
const sh = promisify(exec);
const [exe, id, port] = process.argv.slice(2);
const data = temporaryDirectory("data");
writeFileSync(join(data, "preferences.json"), '{"theme":"dark","language":"en"}');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
await run(exe, +port, { QNE_DATA_DIR: data, QNE_DEV_MODULES: join(import.meta.dirname, "modules") }, async (shell, app) => {
  await sleep(1500);
  const t0 = Date.now();
  const log = (...a) => console.log(id, Date.now() - t0, ...a);
  const ps = `$a=Get-CimInstance Win32_Process;$b=$a|?{$_.ParentProcessId -eq ${app.pid}};$r=(Get-Process -Id ${app.pid}).Responding;$o=($a|?{$b.ProcessId -contains $_.ProcessId -or $b.ProcessId -contains $_.ParentProcessId}|%{$t=if($_.CommandLine -match 'type=(\\S+)'){$matches[1]}else{'browser'};$t+$_.ProcessId+':'+[int]($_.WorkingSetSize/1MB)+'MB/'+[int](($_.UserModeTime+$_.KernelModeTime)/10000)+'ms'}) -join ' ';$f=(Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory;"responding=$r freeMB=$([int]($f/1KB)) $o"`;
  const enc = Buffer.from(ps, "utf16le").toString("base64");
  let done = false;
  const sampler = (async () => {
    while (!done) {
      const m = await sh(`powershell -NoProfile -EncodedCommand ${enc}`).catch((e) => ({ stdout: String(e) }));
      log(m.stdout.trim());
      await sleep(500);
    }
  })();
  const http = (async () => {
    while (!done) {
      const s = Date.now();
      const t = await targets(+port);
      log("targets", t.map((x) => x.type).join(","), "in", Date.now() - s);
      await sleep(1000);
    }
  })();
  await shell.evaluate(`{window.pauses=[];let last=performance.now();setInterval(()=>{const n=performance.now();if(n-last>200)window.pauses.push([Math.round(last-window.t0),Math.round(n-last)]);last=n},10);
    window.got=0;addEventListener("message",()=>window.got++);
    new MutationObserver(()=>{if(document.querySelector('[role=alert]')&&!window.at)window.at=Math.round(performance.now()-window.t0)}).observe(document.body,{subtree:true,childList:true});
    window.t0=performance.now();[...document.querySelectorAll("button")].find(b=>b.textContent.includes("test.${id}")).click()}`);
  log("click answered");
  const end = Date.now() + 45000;
  while (Date.now() < end) {
    const s = Date.now();
    try {
      const v = await shell.evaluate("JSON.stringify([window.at??null, window.got, window.pauses, document.querySelector('[role=alert]')?.textContent])");
      if (Date.now() - s > 200) log("evaluate slow", Date.now() - s, v);
      if (JSON.parse(v)[0] !== null) { log("ALERT", v); break; }
    } catch (e) { log("evaluate failed after", Date.now() - s, e.message); }
    await sleep(200);
  }
  await sleep(3000);
  try { log("END", await shell.evaluate("JSON.stringify([window.at??null, window.got, window.pauses])")); } catch (e) { log("END", e.message); }
  done = true;
  await Promise.all([sampler, http]);
});
process.exit(0);
