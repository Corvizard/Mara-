// Run JavaScript in the real desktop app's webview (Linux, debug builds) and print the
// result as JSON. Uses WebKitGTK's remote inspector, since Arch ships no WebKitWebDriver
// and there is no input tool on Wayland. See docs/dev/WORKFLOW.md "Real webview".
//
//   WEBKIT_INSPECTOR_HTTP_SERVER=127.0.0.1:9222 just run-sync     # or target/debug/mara-app
//   node scripts/dev/wk-eval.mjs 9222 'document.title'
//   node scripts/dev/wk-eval.mjs 9222 'await window.__TAURI_INTERNALS__.invoke("sync_now"); return 1'
//   node scripts/dev/wk-eval.mjs 9222 --shot /tmp/page.png    # a picture of the page only
//
// The expression runs inside an async function: use `return` in multi-statement code.
// State put on `window` (helpers, counters) persists between calls.
const [port, expr] = process.argv.slice(2);
if (!port || !expr) {
  console.error("usage: node scripts/dev/wk-eval.mjs <inspector port> '<expression>'");
  process.exit(2);
}
const html = await (await fetch(`http://127.0.0.1:${port}/`)).text();
const path = html.match(/ws=' \+ window\.location\.host \+ '([^']+)'/)?.[1];
if (!path) throw new Error("no inspectable page (is the app running with the env var set?)");

const ws = new WebSocket(`ws://127.0.0.1:${port}${path}`);
let nextId = 0;
const pending = new Map();
let target;
const ready = new Promise((resolve) => {
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.method === "Target.targetCreated" && msg.params.targetInfo.type === "page") {
      target = msg.params.targetInfo.targetId;
      resolve();
    } else if (msg.method === "Target.dispatchMessageFromTarget") {
      const inner = JSON.parse(msg.params.message);
      pending.get(inner.id)?.(inner);
    }
  };
});
await new Promise((r) => (ws.onopen = r));
await ready;

// WebKit's protocol wraps page commands in Target.sendMessageToTarget.
function send(method, params) {
  const id = ++nextId;
  const message = JSON.stringify({ id, method, params });
  ws.send(JSON.stringify({ id: 1000 + id, method: "Target.sendMessageToTarget", params: { targetId: target, message } }));
  return new Promise((r) => pending.set(id, r));
}

if (expr === "--shot") {
  // The page's own pixels (WebKit's Page.snapshotRect): no screen capture, so no other
  // windows end up in the picture.
  const file = process.argv[4];
  const size = await send("Runtime.evaluate", { expression: "JSON.stringify([innerWidth, innerHeight])", returnByValue: true });
  const [width, height] = JSON.parse(size.result.result.value);
  const shot = await send("Page.snapshotRect", { x: 0, y: 0, width, height, coordinateSystem: "Viewport" });
  const { writeFileSync } = await import("node:fs");
  writeFileSync(file, Buffer.from(shot.result.dataURL.split(",")[1], "base64"));
  ws.close();
  console.log(file);
  process.exit(0);
}

const body = /\breturn\b/.test(expr) ? expr : `return (${expr})`;
// WebKit's Runtime.evaluate has no awaitPromise: evaluate, then await the promise object.
// emulateUserGesture: the code may do what needs a user action (clipboard, focus).
const evaluated = await send("Runtime.evaluate", { expression: `(async () => { ${body} })()`, emulateUserGesture: true });
const promise = evaluated.result?.result?.objectId;
const awaited = promise ? await send("Runtime.awaitPromise", { promiseObjectId: promise, returnByValue: true }) : evaluated;
const res = awaited.result;
ws.close();
if (res?.wasThrown || res?.result?.subtype === "error") {
  console.log("THROWN", JSON.stringify(res.result));
  process.exit(1);
}
console.log(JSON.stringify(res?.result?.value ?? res?.result ?? awaited));
process.exit(0);
