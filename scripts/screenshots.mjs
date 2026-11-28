// Captures README screenshots into docs/ from a running Material HUD (see cdp.mjs).
// The UI is switched to English (the README is in English); the original config is restored at the end.
//   node --experimental-websocket scripts/screenshots.mjs
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { connect } from "./cdp.mjs";

const out = join(import.meta.dirname, "..", "docs");
mkdirSync(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const overlay = await connect("overlay");
const I = "window.__TAURI_INTERNALS__";
const original = await overlay.eval(`${I}.invoke('get_config')`);
const setCfg = (patch) =>
  overlay.eval(`(async()=>{const c=await ${I}.invoke('get_config');(${patch})(c);await ${I}.invoke('set_config',{cfg:c});return 1})()`);

// The overlay window is transparent, which looks poor on GitHub. Shoot the card
// with a transparent background, then compose it onto the same "wallpaper" as the
// Settings Live Preview, with a 24 px margin, inside the (larger) settings window.
const BACKDROP =
  "radial-gradient(circle at 20% 30%, #ff7a59 0, transparent 40%), radial-gradient(circle at 80% 20%, #3fb6ff 0, transparent 45%), radial-gradient(circle at 60% 85%, #9cff6b 0, transparent 40%), linear-gradient(135deg, #20304a, #4a2040)";
const PAD = 24;
const settings = await connect("view=settings");

async function framedShot(file) {
  // Hide the hover toolbar in case the real mouse cursor rests over the overlay.
  await overlay.eval(`document.querySelectorAll('.MuiIconButton-root').forEach((b)=>b.parentElement.style.visibility='hidden')`);
  await overlay.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  const shot = await overlay.send("Page.captureScreenshot", { format: "png" });
  await overlay.send("Emulation.setDefaultBackgroundColorOverride");
  const size = await settings.eval(`new Promise((res)=>{document.getElementById('shot-frame')?.remove();const f=document.createElement('div');f.id='shot-frame';f.style.cssText='position:fixed;left:0;top:0;z-index:99999;padding:${PAD}px;display:inline-block;line-height:0;background:${BACKDROP}';const img=new Image();img.onload=()=>{f.appendChild(img);document.body.appendChild(f);const b=f.getBoundingClientRect();res({w:Math.ceil(b.width),h:Math.ceil(b.height)})};img.src='data:image/png;base64,${shot.result.data}'})`);
  await sleep(200);
  await settings.shot(file, { x: 0, y: 0, width: size.w, height: size.h });
  await settings.eval(`document.getElementById('shot-frame').remove()`);
}

try {
  // Overlay levels (auto-switch off so the level stays put; dark theme for contrast).
  await setCfg(`c=>{c.profile.auto.enabled=false;c.window.clickThrough=false;c.window.hoverMode='off';c.profile.custom=false;c.system.language='en'}`);
  await sleep(1500); // windows remount in English
  for (const lvl of [1, 2, 3, 4]) {
    await setCfg(`c=>{c.profile.level=${lvl}}`);
    await sleep(3500); // graphs fill, window settles (shrink delay is 2.5 s)
    await framedShot(join(out, `overlay-level${lvl}.png`));
    console.log("overlay level", lvl);
  }

  // Settings tabs.
  // Each tab shows the Live Preview at a different level (its 1–4 toggle buttons).
  const tabs = ["profiles", "theme", "layout", "system"];
  const previewLevel = { profiles: 4, theme: 3, layout: 2, system: 1 };
  for (let i = 0; i < tabs.length; i++) {
    await settings.eval(`document.querySelectorAll('[role=tab]')[${i}].click()`);
    await sleep(500);
    await settings.eval(`(()=>{const b=[...document.querySelectorAll('button[value]')].find(b=>b.value==='${previewLevel[tabs[i]]}'&&b.closest('[class*=MuiToggleButtonGroup]')&&b.parentElement.children.length===4);b&&b.click();return !!b})()`);
    await sleep(1200);
    await settings.shot(join(out, `settings-${tabs[i]}.png`));
    console.log("settings", tabs[i]);
  }

  // htop window.
  await overlay.eval(`${I}.invoke('open_window',{name:'htop'})`);
  await sleep(4000);
  const htop = await connect("view=htop");
  await sleep(1500);
  await htop.shot(join(out, "htop.png"));
  console.log("htop");
  // Inspector drawer for the first row.
  await htop.eval(`(()=>{const r=document.querySelector('[data-pid], tbody tr');r&&r.click();return 1})()`);
  await htop.eval(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'l'}))`);
  await sleep(2000);
  await htop.shot(join(out, "htop-inspector.png"));
  console.log("htop inspector");
  await htop.eval(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))`);
  htop.close();
} finally {
  await overlay.eval(`${I}.invoke('set_config',{cfg:${JSON.stringify(original)}})`);
  console.log("config restored");
  overlay.close();
  settings.close();
}
