// Dev helper: drive a running Material HUD WebView over CDP.
// Start the app with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333, then:
//   node --experimental-websocket scripts/cdp.mjs <urlSubstring> <outPng|-> [js expression]
// urlSubstring: "overlay", "view=settings", "view=htop", "view=processes".
import { writeFileSync } from "node:fs";

export async function connect(match, port = 9333) {
  const list = await (await fetch(`http://localhost:${port}/json`)).json();
  const page = list.find((p) => p.type === "page" && p.url.includes(match));
  if (!page) throw new Error(`no page matching "${match}"`);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    }
  };
  await new Promise((r) => (ws.onopen = r));
  const send = (method, params = {}) =>
    new Promise((res) => {
      const i = ++id;
      pending.set(i, res);
      ws.send(JSON.stringify({ id: i, method, params }));
    });
  return {
    send,
    async eval(expression) {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      return r.result?.result?.value ?? r.result;
    },
    async shot(out, clip) {
      const r = await send("Page.captureScreenshot", { format: "png", ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
      writeFileSync(out, Buffer.from(r.result.data, "base64"));
    },
    close: () => ws.close(),
  };
}

if (import.meta.url === `file:///${process.argv[1].replace(/\\/g, "/")}`) {
  const [, , match, out, expr] = process.argv;
  const c = await connect(match);
  if (expr) console.log(JSON.stringify(await c.eval(expr), null, 1).slice(0, 4000));
  if (out && out !== "-") {
    await c.shot(out);
    console.log("saved", out);
  }
  c.close();
}
