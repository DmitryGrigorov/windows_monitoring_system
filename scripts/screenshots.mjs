// Captures README screenshots into docs/ from a running Material HUD (see cdp.mjs).
// Restores the original config at the end.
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

try {
  // Overlay levels (auto-switch off so the level stays put; dark theme for contrast).
  await setCfg(`c=>{c.profile.auto.enabled=false;c.window.clickThrough=false;c.window.hoverMode='off';c.profile.custom=false}`);
  for (const lvl of [1, 2, 3, 4]) {
    await setCfg(`c=>{c.profile.level=${lvl}}`);
    await sleep(3500); // graphs fill, window settles (shrink delay is 2.5 s)
    await overlay.shot(join(out, `overlay-level${lvl}.png`));
    console.log("overlay level", lvl);
  }

  // Settings tabs.
  const settings = await connect("view=settings");
  const tabs = ["profiles", "theme", "layout", "system"];
  for (let i = 0; i < tabs.length; i++) {
    await settings.eval(`document.querySelectorAll('[role=tab]')[${i}].click()`);
    await sleep(800);
    await settings.shot(join(out, `settings-${tabs[i]}.png`));
    console.log("settings", tabs[i]);
  }
  settings.close();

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
}
