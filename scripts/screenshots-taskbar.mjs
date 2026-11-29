// README screenshots of the taskbar mode (capsule, hover cards, reminder, planner, settings).
// Run against a Material HUD started with DevTools on port 9333 (see cdp.mjs):
//   node --experimental-websocket scripts/screenshots-taskbar.mjs
// The UI is switched to English for the capture and the config is restored afterwards.
// Transparent windows (band, preview, notify) are shot with a transparent background and composed
// inside the settings window onto the Live Preview "wallpaper" above a taskbar-like strip.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { connect } from "./cdp.mjs";

const out = join(import.meta.dirname, "..", "docs");
mkdirSync(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const I = "window.__TAURI_INTERNALS__";

const band = await connect("view=band");
const settings = await connect("view=settings");
const original = await band.eval(`${I}.invoke('get_config')`);
const setCfg = (patch) => band.eval(`(async()=>{const c=await ${I}.invoke('get_config');(${patch})(c);await ${I}.invoke('set_config',{cfg:c});return 1})()`);
const emit = (event, payload) => band.eval(`${I}.invoke('plugin:event|emit',{event:${JSON.stringify(event)},payload:${JSON.stringify(payload)}})`);

const BACKDROP =
  "radial-gradient(circle at 20% 30%, #ff7a59 0, transparent 40%), radial-gradient(circle at 80% 20%, #3fb6ff 0, transparent 45%), radial-gradient(circle at 60% 85%, #9cff6b 0, transparent 40%), linear-gradient(135deg, #20304a, #4a2040)";

async function transparentShot(page) {
  await page.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  const shot = await page.send("Page.captureScreenshot", { format: "png" });
  await page.send("Emulation.setDefaultBackgroundColorOverride");
  return shot.result.data;
}

/** Compose: wallpaper (optional card image above) + a 48 px taskbar strip with the capsule. */
async function compose(file, { bandImg, cardImg, cardLeft = 16, width = 900, wallH = 0 }) {
  const size = await settings.eval(`new Promise(async (res)=>{
    document.getElementById('shot-frame')?.remove();
    const load=(src)=>new Promise(r=>{const i=new Image();i.onload=()=>r(i);i.src=src});
    const f=document.createElement('div');f.id='shot-frame';
    f.style.cssText='position:fixed;left:0;top:0;z-index:99999;width:${width}px;line-height:0;background:${BACKDROP};display:flex;flex-direction:column';
    const wall=document.createElement('div');wall.style.cssText='position:relative;height:${wallH}px';
    ${cardImg ? `const ci=await load('data:image/png;base64,${cardImg}');ci.style.cssText='position:absolute;left:${cardLeft}px;bottom:0';wall.appendChild(ci);` : ""}
    f.appendChild(wall);
    const bar=document.createElement('div');bar.style.cssText='height:48px;background:rgba(28,28,30,.92);display:flex;align-items:center;padding-left:8px';
    const bi=await load('data:image/png;base64,${bandImg}');bar.appendChild(bi);f.appendChild(bar);
    document.body.appendChild(f);const b=f.getBoundingClientRect();res({w:Math.ceil(b.width),h:Math.ceil(b.height)});
  })`);
  await sleep(200);
  await settings.shot(join(out, file), { x: 0, y: 0, width: size.w, height: size.h });
  await settings.eval(`document.getElementById('shot-frame').remove()`);
}

try {
  await setCfg(`c=>{c.system.language='en'}`);
  await sleep(2500);
  const bandImg = await transparentShot(band);
  await compose("taskbar-capsule.png", { bandImg, width: 760, wallH: 24 });

  // preview-pin: the cursor watchdog would close a normal card at once (the real cursor is elsewhere).
  for (const kind of ["time", "cpu", "ram"]) {
    await emit("preview-pin", { kind, x: kind === "time" ? 40 : kind === "cpu" ? 220 : 380, w: 90 });
    await sleep(1800);
    const pv = await connect("view=preview");
    const cardImg = await transparentShot(pv);
    pv.close();
    const h = await (await connect("view=preview")).eval("document.getElementById('root').getBoundingClientRect().height");
    await compose(`taskbar-hover-${kind}.png`, { bandImg, cardImg, cardLeft: kind === "time" ? 0 : kind === "cpu" ? 150 : 300, width: 760, wallH: Math.ceil(h) + 8 });
    await emit("preview-hide", null);
    await sleep(400);
  }

  await emit("notify-test", { title: "Team sync" });
  await sleep(1500);
  const nt = await connect("view=notify");
  const nimg = await transparentShot(nt);
  await settings.eval(`new Promise((res)=>{document.getElementById('shot-frame')?.remove();const f=document.createElement('div');f.id='shot-frame';f.style.cssText='position:fixed;left:0;top:0;z-index:99999;padding:24px;display:inline-block;line-height:0;background:${BACKDROP}';const i=new Image();i.onload=()=>{f.appendChild(i);document.body.appendChild(f);res(1)};i.src='data:image/png;base64,${nimg}'})`);
  await sleep(200);
  const nsz = await settings.eval(`(()=>{const b=document.getElementById('shot-frame').getBoundingClientRect();return {w:Math.ceil(b.width),h:Math.ceil(b.height)}})()`);
  await settings.shot(join(out, "reminder.png"), { x: 0, y: 0, width: nsz.w, height: nsz.h });
  await settings.eval(`document.getElementById('shot-frame').remove()`);
  await emit("notify-action", { id: "", action: "dismissAll" });

  for (const tab of ["calendar", "pomodoro", "zones"]) {
    await band.eval(`${I}.invoke('open_window',{name:'planner',by:'${tab}'})`);
    await sleep(2500);
    const pl = await connect("view=planner");
    await pl.shot(join(out, `planner-${tab}.png`));
    pl.close();
  }

  // System monitor: the section a capsule card opens
  for (const tab of ["cpu", "ram"]) {
    await band.eval(`${I}.invoke('open_window',{name:'htop',by:'${tab}'})`);
    await sleep(4000);
    const mon = await connect("view=htop");
    await mon.shot(join(out, `monitor-${tab}.png`));
    mon.close();
  }

  // Settings → Taskbar tab (first tab)
  await settings.eval(`document.querySelectorAll('[role=tab]')[0].click()`);
  await sleep(800);
  await settings.shot(join(out, "settings-taskbar.png"));
  console.log("saved to", out);
} finally {
  await band.eval(`${I}.invoke('set_config',{cfg:${JSON.stringify(original)}})`);
  process.exit(0);
}
