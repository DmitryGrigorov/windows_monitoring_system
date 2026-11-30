// UI overflow test: walks every window, card and tab of a running Material HUD (in Russian and in
// English) and reports text that does not fit:
//   clipped  — the element's own text is wider than its box and gets cut without an ellipsis;
//   cut      — the text sticks out of an ancestor that hides overflow (overflow: hidden / clip);
//   circle   — the text sticks out of a round container (a Pomodoro ring and the like);
//   overlap  — two pieces of text are drawn over each other;
//   window   — the text goes beyond the window edge (capsule, cards, reminders).
// Start the app with DevTools (see cdp.mjs), then:
//   node --experimental-websocket scripts/check-overflow.mjs [--lang ru|en|both] [--json]
// Exit code 1 when something is found. The config and the Pomodoro state are restored afterwards.
import { connect } from "./cdp.mjs";

const args = process.argv.slice(2);
const langArg = args.includes("--lang") ? args[args.indexOf("--lang") + 1] : "both";
const langs = langArg === "both" ? ["ru", "en"] : [langArg];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const I = "window.__TAURI_INTERNALS__";

/** Runs in the page. `strictWindow`: also report text beyond the viewport. */
const detector = (strictWindow) => {
  const out = [];
  const seen = new Set();
  const say = (kind, el, extra) => {
    const text = (el.innerText || el.textContent || "").trim().split("\n")[0].slice(0, 40);
    const key = kind + "|" + text + "|" + extra;
    if (!text || seen.has(key)) return;
    seen.add(key);
    out.push({ kind, text, extra });
  };
  const visible = (el) => {
    const cs = getComputedStyle(el);
    if (cs.visibility === "hidden" || cs.display === "none" || Number(cs.opacity) === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  };
  // Rect of the element's own text (not of its box).
  const textRect = (el) => {
    const range = document.createRange();
    let rect = null;
    for (const n of el.childNodes) {
      if (n.nodeType !== 3 || !n.textContent.trim()) continue;
      range.selectNodeContents(n);
      for (const r of range.getClientRects()) {
        if (!r.width) continue;
        rect = rect ? { left: Math.min(rect.left, r.left), top: Math.min(rect.top, r.top), right: Math.max(rect.right, r.right), bottom: Math.max(rect.bottom, r.bottom) } : { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
      }
    }
    return rect;
  };
  const leaves = [];
  for (const el of document.body.querySelectorAll("*")) {
    if (["SCRIPT", "STYLE", "SVG", "PATH", "INPUT", "TEXTAREA", "OPTION"].includes(el.tagName.toUpperCase())) continue;
    if (el.closest("svg, [aria-hidden=true], #shot-frame")) continue;
    if (!visible(el)) continue;
    const tr = textRect(el);
    if (!tr) continue;
    const cs = getComputedStyle(el);

    // clipped: own text wider than the box, cut without an ellipsis
    if (cs.overflowX !== "visible" && el.scrollWidth > el.clientWidth + 1 && cs.textOverflow !== "ellipsis") say("clipped", el, `needs ${el.scrollWidth}px, has ${el.clientWidth}px`);

    // Walk up: what is really visible of the text (`vis`), cut without an ellipsis, round containers.
    const vis = { ...tr };
    let ellipsis = cs.textOverflow === "ellipsis";
    let p = el.parentElement;
    let scrolled = false;
    let circleDone = false;
    for (let d = 0; p && d < 10; d++, p = p.parentElement) {
      const ps = getComputedStyle(p);
      const pr = p.getBoundingClientRect();
      if (ps.textOverflow === "ellipsis") ellipsis = true;
      if (/(auto|scroll)/.test(ps.overflowX + ps.overflowY)) scrolled = true;
      if (/(hidden|clip|auto|scroll)/.test(ps.overflowX)) {
        const over = Math.max(vis.right - pr.right, pr.left - vis.left);
        if (over > 1.5 && !scrolled && !ellipsis && /(hidden|clip)/.test(ps.overflowX)) say("cut", el, `by ${Math.round(over)}px`);
        vis.left = Math.max(vis.left, pr.left);
        vis.right = Math.min(vis.right, pr.right);
      }
      if (/(hidden|clip|auto|scroll)/.test(ps.overflowY)) {
        vis.top = Math.max(vis.top, pr.top);
        vis.bottom = Math.min(vis.bottom, pr.bottom);
      }
      // a round container: itself round, or it holds a circular progress ring of its own size
      if (!circleDone) {
        const ring = [...p.children].find((c) => c.classList && [...c.classList].some((n) => n.includes("MuiCircularProgress")) && Math.abs(c.getBoundingClientRect().width - pr.width) < 4);
        const round = ps.borderRadius.includes("50%") || parseFloat(ps.borderRadius) >= Math.min(pr.width, pr.height) / 2 - 1;
        if ((ring || round) && Math.abs(pr.width - pr.height) < 4 && pr.width >= 60) {
          circleDone = true;
          const cx = pr.left + pr.width / 2;
          const cy = pr.top + pr.height / 2;
          const R = pr.width / 2 - (ring ? pr.width * 0.07 : 2); // inside the stroke
          const far = Math.max(...[[tr.left, tr.top], [tr.right, tr.top], [tr.left, tr.bottom], [tr.right, tr.bottom]].map(([x, y]) => Math.hypot(x - cx, y - cy)));
          if (far > R + 1) say("circle", el, `out of the ring by ${Math.round(far - R)}px`);
        }
      }
    }
    if (vis.right - vis.left > 1 && vis.bottom - vis.top > 1) leaves.push({ el, tr: vis });
    if (strictWindow && (tr.right > innerWidth + 1 || tr.left < -1 || tr.bottom > innerHeight + 1)) say("window", el, `window ${innerWidth}x${innerHeight}, text to ${Math.round(tr.right)},${Math.round(tr.bottom)}`);
  }
  // overlap: text over text
  for (let i = 0; i < leaves.length; i++) {
    for (let j = i + 1; j < leaves.length; j++) {
      const a = leaves[i];
      const b = leaves[j];
      if (a.el.contains(b.el) || b.el.contains(a.el)) continue;
      const w = Math.min(a.tr.right, b.tr.right) - Math.max(a.tr.left, b.tr.left);
      const h = Math.min(a.tr.bottom, b.tr.bottom) - Math.max(a.tr.top, b.tr.top);
      if (w > 3 && h > 3) say("overlap", a.el, `with «${(b.el.innerText || "").trim().slice(0, 24)}» by ${Math.round(w)}x${Math.round(h)}px`);
    }
  }
  return JSON.stringify(out);
};

const findings = [];
async function check(page, where, strictWindow = false) {
  const res = await page.eval(`(${detector.toString()})(${strictWindow})`);
  if (typeof res !== "string") {
    findings.push({ where, kind: "error", text: JSON.stringify(res).slice(0, 120), extra: "" });
    return;
  }
  for (const f of JSON.parse(res)) findings.push({ where, ...f });
}

const band = await connect("view=band");
const emit = (event, payload) => band.eval(`${I}.invoke('plugin:event|emit',{event:${JSON.stringify(event)},payload:${JSON.stringify(payload)}})`);
const original = await band.eval(`${I}.invoke('get_config')`);
const setCfg = (patch) => band.eval(`(async()=>{const c=await ${I}.invoke('get_config');(${patch})(c);await ${I}.invoke('set_config',{cfg:c});return 1})()`);
const pomoIdle = (await band.eval(`${I}.invoke('store_read',{name:'pomodoro'}).then(s=>JSON.stringify(s)).catch(()=>'null')`)) ?? "null";
const pomoRunning = /"running":true/.test(String(pomoIdle));

try {
  for (const lang of langs) {
    await setCfg(`c=>{c.system.language='${lang}'}`);
    await sleep(2500);
    const tag = (s) => `[${lang}] ${s}`;

    await check(band, tag("capsule"), true);

    for (const kind of ["time", "pomodoro", "cpu", "gpu", "ram", "power", "net", "disk"]) {
      await emit("preview-pin", { kind, x: 200, w: 90 });
      await sleep(1500);
      const pv = await connect("view=preview");
      await check(pv, tag(`card ${kind}`), true);
      pv.close();
    }
    await emit("preview-hide", null);

    // Planner: every tab; the Pomodoro tab also in its phases (only when no session is running).
    for (const tab of ["calendar", "pomodoro", "zones"]) {
      await band.eval(`${I}.invoke('open_window',{name:'planner',by:'${tab}'})`);
      await sleep(2200);
      const pl = await connect("view=planner");
      await check(pl, tag(`planner ${tab}`));
      if (tab === "pomodoro" && !pomoRunning) {
        for (const cmd of ["focus", "break", "reset"]) {
          await emit("pomodoro-cmd", { cmd });
          await sleep(900);
          await check(pl, tag(`planner pomodoro (${cmd})`));
          await emit("preview-pin", { kind: "pomodoro", x: 200, w: 90 });
          await sleep(1200);
          const pv = await connect("view=preview");
          await check(pv, tag(`card pomodoro (${cmd})`), true);
          pv.close();
          await emit("preview-hide", null);
          await check(band, tag(`capsule (${cmd})`), true);
        }
      }
      pl.close();
    }

    for (const tab of ["cpu", "gpu", "ram", "net", "disk", "power", "processes"]) {
      await band.eval(`${I}.invoke('open_window',{name:'htop',by:'${tab}'})`);
      await sleep(tab === "cpu" ? 3500 : 1500);
      const mon = await connect("view=htop");
      await check(mon, tag(`monitor ${tab}`));
      mon.close();
    }

    await band.eval(`${I}.invoke('open_window',{name:'settings'})`);
    await sleep(1500);
    const st = await connect("view=settings");
    const n = await st.eval("document.querySelectorAll('nav button').length");
    for (let i = 0; i < n; i++) {
      const name = await st.eval(`(()=>{const b=document.querySelectorAll('nav button')[${i}];b.click();return b.innerText.trim()})()`);
      if (/Material HUD|Version|Доступна/.test(String(name))) continue;
      await sleep(900);
      await check(st, tag(`settings ${name}`));
    }
    st.close();

    await emit("notify-test", { title: lang === "ru" ? "Еженедельная синхронизация команды разработки" : "Weekly sync of the development team" });
    await sleep(1500);
    const nt = await connect("view=notify");
    await check(nt, tag("reminder"), true);
    nt.close();
    await emit("notify-action", { id: "", action: "dismissAll" });
  }
} finally {
  if (!pomoRunning) await emit("pomodoro-cmd", { cmd: "reset" });
  await emit("preview-hide", null);
  await band.eval(`${I}.invoke('set_config',{cfg:${JSON.stringify(original)}})`);
}

if (args.includes("--json")) console.log(JSON.stringify(findings, null, 1));
else {
  let last = "";
  for (const f of findings) {
    if (f.where !== last) console.log("\n" + f.where);
    last = f.where;
    console.log(`  ${f.kind.padEnd(8)} «${f.text}» — ${f.extra}`);
  }
  console.log(`\n${findings.length ? findings.length + " problem(s)" : "OK: nothing overflows"}`);
}
process.exit(findings.length ? 1 : 0);
