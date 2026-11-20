// UI test: drives the built Mara UI in headless Chromium against an in-memory stand-in
// for the Rust commands (same contract as app/src-tauri/src/notes.rs).
// Run with `npm run test:ui` (builds first) or `just test-ui`.
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { preview } from "vite";
import * as Y from "yjs";

const appDir = fileURLToPath(new URL("..", import.meta.url));

// --- stand-in for the Rust side: notes are Y.Docs kept here, like NoteStore + State.
const notes = new Map(); // id -> Y.Doc
const blobs = new Map(); // "<note>/<blob>" -> Buffer (like the container's blob records)
let openId = null;
let counter = 0;
function rust(cmd, args, headers) {
  switch (cmd) {
    case "list_notes":
      return [...notes].reverse().map(([id, d]) => ({ id, title: d.getMap("meta").get("title") ?? "" }));
    case "create_note": {
      const id = `n${++counter}`;
      const d = new Y.Doc();
      d.getMap("meta").set("title", args.title);
      notes.set(id, d);
      return id;
    }
    case "open_note":
      openId = args.id;
      return { bytes: [...Y.encodeStateAsUpdate(notes.get(args.id))] };
    case "apply_update":
      if (headers["note-id"] !== openId) throw new Error("note is not open");
      Y.applyUpdate(notes.get(openId), Uint8Array.from(args));
      return null;
    case "add_blob": {
      if (headers["note-id"] !== openId) throw new Error("note is not open");
      const data = Buffer.from(args);
      if (data[0] !== 0x89 || data.subarray(1, 4).toString("latin1") !== "PNG") {
        throw new Error("unsupported image type");
      }
      const id = createHash("sha256").update(data).digest("hex");
      blobs.set(`${openId}/${id}`, data);
      return id;
    }
    case "delete_note":
      notes.delete(args.id);
      return null;
    default:
      throw new Error(`unknown command ${cmd}`);
  }
}

const server = await preview({ root: appDir, preview: { port: 4317, strictPort: true }, logLevel: "error" });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1200, height: 800 } });
const problems = [];
page.on("pageerror", (e) => problems.push(`pageerror: ${e.message}`));
page.on("console", (m) => m.type() === "error" && problems.push(`console: ${m.text()}`));

// Stand-in for the mara:// protocol handler.
await page.route("**/__mara/**", (route) => {
  const key = decodeURIComponent(new URL(route.request().url()).pathname.replace("/__mara/", ""));
  const data = blobs.get(key);
  return data ? route.fulfill({ body: data, contentType: "image/png" }) : route.fulfill({ status: 404 });
});
await page.exposeFunction("__rust", (cmd, args, headers) => rust(cmd, args, headers));
await page.addInitScript(() => {
  window.__TAURI_INTERNALS__ = {
    async invoke(cmd, args, options) {
      const raw = args instanceof Uint8Array || args instanceof ArrayBuffer;
      const res = await window.__rust(cmd, raw ? [...new Uint8Array(args)] : args, options?.headers ?? {});
      return res && res.bytes ? new Uint8Array(res.bytes).buffer : res;
    },
    transformCallback: () => 0,
    // Like the real one: the path is percent-encoded ("/" becomes %2F).
    convertFileSrc: (p, protocol) => `/__${protocol}/${encodeURIComponent(p)}`,
  };
});

let failures = 0;
const check = (name, ok, detail = "") => {
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${ok ? "" : `  ${detail}`}`);
  if (!ok) failures++;
};
const settle = () => page.waitForTimeout(150);
const firstNote = () => notes.get([...notes.keys()][0]);
const itemsOf = (d) => [...d.getMap("items").values()];

await page.goto("http://localhost:4317/");
await page.waitForSelector("#notes li");
check("first run creates one note", notes.size === 1);

await page.fill("#title", "Test note");
await settle();
check("title saved", firstNote().getMap("meta").get("title") === "Test note");
check("sidebar shows title", (await page.textContent("#notes li .name")) === "Test note");

const surface = await page.$("#surface");
const sb = await surface.boundingBox();
await page.mouse.dblclick(sb.x + 300, sb.y + 200);
await page.keyboard.type("hello world");
await settle();
let items = itemsOf(firstNote());
check("double-click creates a text item", items.length === 1);
check("typed text saved", items[0]?.get("text").toString() === "hello world", items[0]?.get("text").toString());

// Click empty space (deselect, blur), then drag the item by 100,50.
await page.mouse.click(sb.x + 700, sb.y + 500);
const x0 = items[0].get("x");
const y0 = items[0].get("y");
const ib = await (await page.$(".item")).boundingBox();
await page.mouse.move(ib.x + 20, ib.y + 15);
await page.mouse.down();
await page.mouse.move(ib.x + 70, ib.y + 40, { steps: 5 });
await page.mouse.move(ib.x + 120, ib.y + 65, { steps: 5 });
await page.mouse.up();
await settle();
check(
  "drag moves the item",
  items[0].get("x") === x0 + 100 && items[0].get("y") === y0 + 50,
  `${items[0].get("x")},${items[0].get("y")} from ${x0},${y0}`,
);
check("drag does not focus the text", !(await page.evaluate(() => document.activeElement instanceof HTMLTextAreaElement)));

// Click (no drag) edits; type more at the end.
const ib2 = await (await page.$(".item")).boundingBox();
await page.mouse.click(ib2.x + 20, ib2.y + 15);
check("click focuses the text", await page.evaluate(() => document.activeElement instanceof HTMLTextAreaElement));
await page.keyboard.press("End");
await page.keyboard.type("!");
await settle();
check("editing appends text", items[0].get("text").toString() === "hello world!", items[0].get("text").toString());

// Resize via the handle.
const w0 = items[0].get("w");
const hb = await (await page.$(".item.selected .handle")).boundingBox();
await page.mouse.move(hb.x + hb.width / 2, hb.y + hb.height / 2);
await page.mouse.down();
await page.mouse.move(hb.x + hb.width / 2 + 80, hb.y + hb.height / 2, { steps: 5 });
await page.mouse.up();
await settle();
check("resize widens the item", Math.abs(items[0].get("w") - (w0 + 80)) <= 2, `${w0} -> ${items[0].get("w")}`);

// Draw a stroke.
await page.keyboard.press("Escape");
await page.keyboard.press("d");
check("D selects draw tool", (await page.getAttribute("#surface", "data-tool")) === "draw");
await page.mouse.move(sb.x + 500, sb.y + 400);
await page.mouse.down();
await page.mouse.move(sb.x + 650, sb.y + 450, { steps: 10 });
await page.mouse.up();
await settle();
const strokes = firstNote().getArray("strokes");
check("draw saves one stroke", strokes.length === 1);

// Erase across it, then undo and redo the erase.
await page.keyboard.press("e");
await page.mouse.move(sb.x + 575, sb.y + 380);
await page.mouse.down();
await page.mouse.move(sb.x + 575, sb.y + 470, { steps: 10 });
await page.mouse.up();
await settle();
check("erase removes the stroke", strokes.length === 0);
await page.keyboard.press("Control+z");
await settle();
check("undo restores the stroke", strokes.length === 1);
await page.keyboard.press("Control+Shift+z");
await settle();
check("redo erases it again", strokes.length === 0);
await page.keyboard.press("Control+z");
await settle();

// Empty text box is discarded.
await page.keyboard.press("v");
await page.mouse.dblclick(sb.x + 200, sb.y + 500);
await settle();
const before = itemsOf(firstNote()).length;
await page.keyboard.press("Escape");
await settle();
check("empty text box is removed", before === 2 && itemsOf(firstNote()).length === 1, `${before} -> ${itemsOf(firstNote()).length}`);

// Zoom with Ctrl+wheel.
await page.mouse.move(sb.x + 400, sb.y + 300);
await page.keyboard.down("Control");
await page.mouse.wheel(0, -100);
await page.keyboard.up("Control");
await settle();
const style = await page.getAttribute("#world", "style");
check("ctrl+wheel zooms", !/scale\(1\)/.test(style), style);

// Space (pan) must not re-activate a focused toolbar button.
await page.click("#tools [data-tool='erase']");
await page.keyboard.press("v");
await page.keyboard.down(" ");
await page.keyboard.up(" ");
check("space does not click the focused toolbar button", (await page.getAttribute("#surface", "data-tool")) === "select");

// Images: add a 200x100 PNG through the toolbar's file input.
const png = Buffer.from(
  await page.evaluate(async () => {
    const c = new OffscreenCanvas(200, 100);
    const g = c.getContext("2d");
    g.fillStyle = "#3e63dd";
    g.fillRect(0, 0, 200, 100);
    return [...new Uint8Array(await (await c.convertToBlob({ type: "image/png" })).arrayBuffer())];
  }),
);
await page.setInputFiles("#image-input", { name: "blue.png", mimeType: "image/png", buffer: png });
await page.waitForSelector(".item.image img");
await page.waitForFunction(() => document.querySelector(".item.image img").naturalWidth > 0);
const imageItem = () => itemsOf(firstNote()).find((m) => m.get("kind") === "image");
check("image added and stored once", !!imageItem() && blobs.size === 1);
check(
  "image keeps its proportions (2:1)",
  imageItem().get("w") === 2 * imageItem().get("h"),
  `${imageItem().get("w")}x${imageItem().get("h")}`,
);
check(
  "image loads through its mara: URL",
  (await page.evaluate(() => document.querySelector(".item.image img").naturalWidth)) === 200,
);
const iw0 = imageItem().get("w");
const ihb = await (await page.$(".item.image.selected .handle")).boundingBox();
await page.mouse.move(ihb.x + ihb.width / 2, ihb.y + ihb.height / 2);
await page.mouse.down();
await page.mouse.move(ihb.x + ihb.width / 2 + 100, ihb.y + ihb.height / 2 + 7, { steps: 5 });
await page.mouse.up();
await settle();
// 100 screen px = 100 / zoom canvas units (an earlier check zoomed in).
const zoom = Number(/scale\(([\d.]+)\)/.exec(await page.getAttribute("#world", "style"))[1]);
check(
  "image resize keeps proportions",
  Math.abs(imageItem().get("w") - (iw0 + 100 / zoom)) <= 1 && Math.abs(imageItem().get("w") - 2 * imageItem().get("h")) <= 1,
  `${imageItem().get("w")}x${imageItem().get("h")}`,
);
await page.keyboard.press("Control+z"); // undo the resize
await page.keyboard.press("Control+z"); // undo adding the image
await settle();
check("undo removes the image", !imageItem());
await page.keyboard.press("Control+Shift+z");
await settle();
check("redo brings it back", !!imageItem());
await page.setInputFiles("#image-input", { name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("hello") });
await page.waitForSelector("#toast.show");
check(
  "non-image is refused with a message",
  (await page.textContent("#toast")).includes("notes.txt") && blobs.size === 1,
);

// Touch-screen path: toolbar buttons instead of keys.
check("delete button is disabled with nothing selected", await page.isDisabled("#delete-item"));
await page.click(".item.image", { position: { x: 10, y: 10 } });
check("selecting enables the delete button", !(await page.isDisabled("#delete-item")));
await page.click("#delete-item");
await settle();
check("delete button removes the selected item", !imageItem());
await page.click("#undo");
await settle();
check("undo button restores it", !!imageItem());
await page.click("#redo");
await settle();
check("redo button deletes it again", !imageItem());
await page.click("#undo");
await settle();

// Restart: reload the page; everything comes back from the "Rust" copy.
await page.reload();
await page.waitForSelector(".item");
check("text survives reopen", (await page.inputValue(".item textarea")) === "hello world!");
check("stroke survives reopen", (await page.$$("#ink path:not(#ink-live)")).length === 1);
check("image survives reopen", (await page.$$(".item.image img")).length === 1);
check("title survives reopen", (await page.inputValue("#title")) === "Test note");

// Second note, switch back and forth.
await page.click("#new-note");
await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 2);
await settle();
check("new note opens empty", (await page.$$(".item")).length === 0 && (await page.inputValue("#title")) === "");
await page.click("#notes li:has-text('Test note')");
await page.waitForSelector(".item");
check("switching back shows the first note", (await page.inputValue(".item textarea")) === "hello world!");

// Delete the empty note (two clicks).
const untitled = page.locator("#notes li:has-text('Untitled')");
await untitled.hover();
await untitled.locator(".delete").click();
await untitled.locator(".delete").click();
await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 1);
check("two-click delete removes a note", notes.size === 1);

check("no page errors", problems.length === 0, problems.join(" | "));
await browser.close();
await new Promise((r) => server.httpServer.close(r));
console.log(failures ? `\n${failures} FAILED` : "\nall passed");
process.exit(failures ? 1 : 0);
