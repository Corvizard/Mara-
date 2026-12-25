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
// Folders (ADR 0014): a note's folder is meta.folder; empty folders are kept apart.
const edited = new Map(); // id -> logical edit time (the list sorts by it, newest first)
let clock = 0;
const markEdited = (id) => edited.set(id, ++clock);
const folderOf = (id) => notes.get(id).getMap("meta").get("folder") ?? "";
const setFolder = (id, f) => {
  if (f) notes.get(id).getMap("meta").set("folder", f);
  else notes.get(id).getMap("meta").delete("folder");
  markEdited(id);
};
const opened = []; // URLs the app asked the system to open (opener plugin)
const exported = []; // files "saved" by Export (plan 0019)
const localFiles = { media: "/home/u/Mara media", here: new Set(), pick: [] };
const emptyFolders = new Set();
const native = []; // what Rust finds on the clipboard or in a drop
const folderName = (name) => {
  const n = name.trim();
  if (!n || n.includes("/")) throw new Error("bad folder name");
  return n;
};
function rust(cmd, args, headers) {
  switch (cmd) {
    case "list_notes":
      return [...notes]
        .map(([id, d]) => ({ id, title: d.getMap("meta").get("title") ?? "", folder: folderOf(id), edited: edited.get(id) ?? 0 }))
        .sort((a, b) => b.edited - a.edited);
    case "create_note": {
      const id = `n${++counter}`;
      const d = new Y.Doc();
      d.getMap("meta").set("title", args.title);
      if (args.folder) d.getMap("meta").set("folder", folderName(args.folder));
      notes.set(id, d);
      markEdited(id);
      return id;
    }
    case "duplicate_note": {
      const id = `n${++counter}`;
      const d = new Y.Doc();
      Y.applyUpdate(d, Y.encodeStateAsUpdate(notes.get(args.id)));
      d.getMap("meta").set("title", args.title);
      notes.set(id, d);
      markEdited(id);
      return id;
    }
    // Pasted and dropped files the webview withholds on Linux (plan 0031).
    case "native_media":
      return native.splice(0);
    case "native_media_read":
      if (args.index !== 0) throw new Error("nothing to read");
      return { bytes: [...png] };
    case "list_folders":
      return [...new Set([...emptyFolders, ...[...notes.keys()].map(folderOf).filter(Boolean)])].sort((a, b) =>
        a.toLowerCase().localeCompare(b.toLowerCase()),
      );
    case "create_folder": {
      const n = folderName(args.name);
      emptyFolders.add(n);
      return n;
    }
    case "move_note":
      if (args.id === openId) throw new Error("the open note is moved by the UI");
      setFolder(args.id, args.folder);
      return null;
    case "rename_folder": {
      const to = folderName(args.to);
      for (const id of notes.keys()) if (id !== openId && folderOf(id) === args.from) setFolder(id, to);
      emptyFolders.delete(args.from);
      emptyFolders.add(to);
      return to;
    }
    case "delete_folder":
      for (const id of notes.keys()) if (id !== openId && folderOf(id) === args.name) setFolder(id, "");
      emptyFolders.delete(args.name);
      return null;
    case "list_fonts":
      return ["DejaVu Sans", "Noto Serif", "Some Display"];
    case "plugin:window|set_title":
      return null;
    case "open_note":
      openId = args.id;
      return { bytes: [...Y.encodeStateAsUpdate(notes.get(args.id))] };
    case "apply_update":
      if (headers["note-id"] !== openId) throw new Error("note is not open");
      Y.applyUpdate(notes.get(openId), Uint8Array.from(args));
      markEdited(openId);
      return null;
    case "add_blob": {
      if (headers["note-id"] !== openId) throw new Error("note is not open");
      const data = Buffer.from(args);
      const isPng = data[0] === 0x89 && data.subarray(1, 4).toString("latin1") === "PNG";
      const isWebm = data.subarray(0, 4).equals(Buffer.from([0x1a, 0x45, 0xdf, 0xa3]));
      const isWav = data.subarray(0, 4).toString("latin1") === "RIFF" && data.subarray(8, 12).toString("latin1") === "WAVE";
      const isOgg = data.subarray(0, 4).toString("latin1") === "OggS";
      if (!isPng && !isWebm && !isWav && !isOgg) throw new Error("unsupported type");
      const id = createHash("sha256").update(data).digest("hex");
      blobs.set(`${openId}/${id}`, data);
      return id;
    }
    // Linked local files (plan 0016): a pretend device with two files.
    case "media_folder":
      return localFiles.media;
    case "choose_media_folder":
      localFiles.media = "/home/u/Other media";
      return localFiles.media;
    case "link_file":
      return localFiles.pick.shift() ?? null;
    case "file_status":
      return localFiles.here.has(args.fid) ? "ok" : "missing";
    case "read_file":
      if (!localFiles.here.has(args.fid)) throw new Error("not on this device");
      return { bytes: [...png] };
    case "open_file":
      opened.push(`file:${args.fid}`);
      return null;
    case "locate_file":
      localFiles.here.add(args.fid);
      return true;
    case "plugin:opener|open_url":
      opened.push(args.url);
      return null;
    case "delete_note":
      notes.delete(args.id);
      return null;
    // Export (plan 0019): the save dialog "saves" here.
    case "export_save":
      exported.push({ name: decodeURIComponent(headers["x-name"]), data: Buffer.from(args) });
      return decodeURIComponent(headers["x-name"]);
    default:
      throw new Error(`unknown command ${cmd}`);
  }
}

const server = await preview({ root: appDir, preview: { port: 4317, strictPort: true }, logLevel: "error" });
// A fake microphone, so recording can be tested (plan 0017).
const browser = await chromium.launch({ args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] });
const problems = [];

/** A page wired to the stand-in Rust side (all pages share the same notes). */
async function openPage(options) {
  const p = await browser.newPage(options);
  p.on("pageerror", (e) => problems.push(`pageerror: ${e.message}`));
  p.on("console", (m) => m.type() === "error" && problems.push(`console: ${m.text()}`));
  // Stand-in for the mara:// protocol handler.
  await p.route("**/__mara/**", (route) => {
    const key = decodeURIComponent(new URL(route.request().url()).pathname.replace("/__mara/", ""));
    const data = blobs.get(key);
    const head = data?.subarray(0, 4).toString("latin1");
    const type = !data ? "" : data[0] === 0x1a ? "video/webm" : head === "RIFF" ? "audio/wav" : head === "OggS" ? "audio/ogg" : "image/png";
    return data ? route.fulfill({ body: data, contentType: type }) : route.fulfill({ status: 404 });
  });
  await p.exposeFunction("__rust", (cmd, args, headers) => rust(cmd, args, headers));
  await p.addInitScript(() => {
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
  return p;
}

const page = await openPage({ viewport: { width: 1200, height: 800 } });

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
check("drag does not focus the text", !(await page.evaluate(() => !!document.activeElement?.closest(".item .cm-content"))));

// Click (no drag) edits; type more at the end.
const ib2 = await (await page.$(".item")).boundingBox();
await page.mouse.click(ib2.x + 20, ib2.y + 15);
check("click focuses the text", await page.evaluate(() => !!document.activeElement?.closest(".item .cm-content")));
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

/** The RGBA of pixel (x, y) of a PNG (decoded by the page). */
const pngPixel = (buf, x = 3, y = 3) =>
  page.evaluate(
    async ([b64, x, y]) => {
      const img = new Image();
      img.src = "data:image/png;base64," + b64;
      await img.decode();
      const c = document.createElement("canvas");
      c.width = img.width;
      c.height = img.height;
      const g = c.getContext("2d");
      g.drawImage(img, 0, 0);
      return [...g.getImageData(x, y, 1, 1).data];
    },
    [buf.toString("base64"), x, y],
  );
/** Export as PNG… with background `bg`; resolves to the saved file. */
const exportWith = async (bg) => {
  await page.click("#more-button");
  await page.click("#export-png");
  await page.click(`#export-panel [data-bg=${bg}]`);
  const n = exported.length;
  await page.click("#export-go");
  for (let i = 0; i < 50 && exported.length === n; i++) await page.waitForTimeout(100);
  return exported.length > n ? exported.at(-1) : null;
};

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
await page.setInputFiles("#media-input", { name: "blue.png", mimeType: "image/png", buffer: png });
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
await page.setInputFiles("#media-input", { name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("hello") });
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

// Rotation with the mouse: drag the rotate handle a quarter turn around the item's centre.
const textItem = () => itemsOf(firstNote()).find((m) => m.get("kind") === "text");
await page.keyboard.press("Escape");
await page.click(".item:not(.image)", { position: { x: 8, y: 8 } });
await page.waitForSelector(".item.selected:not(.image) .rotate");
{
  const ib = await (await page.$(".item.selected:not(.image)")).boundingBox();
  const hb = await (await page.$(".item.selected .rotate")).boundingBox();
  const cx = ib.x + ib.width / 2;
  const cy = ib.y + ib.height / 2;
  const hx = hb.x + hb.width / 2;
  const hy = hb.y + hb.height / 2;
  const radius = Math.hypot(hx - cx, hy - cy);
  await page.mouse.move(hx, hy);
  await page.mouse.down();
  for (let i = 1; i <= 9; i++) {
    const a = -Math.PI / 2 + (i / 9) * (Math.PI / 2); // from straight up to the right
    await page.mouse.move(cx + radius * Math.cos(a), cy + radius * Math.sin(a));
  }
  await page.mouse.up();
}
await settle();
check("rotate handle turns the item a quarter (snapped to 90°)", textItem().get("r") === 90, String(textItem().get("r")));
check("rotation is drawn", (await page.getAttribute(".item:not(.image)", "style")).includes("rotate(90deg)"));
await page.click("#undo");
await settle();
check("undo un-rotates", !textItem().get("r"), String(textItem().get("r")));

// Text on an arc (plan 0014): drag the bend handle up (arch), further (full circle), down (bowl).
{
  const bendDrag = async (dy) => {
    const hb = await (await page.$(".item.selected .bend")).boundingBox();
    const hx = hb.x + hb.width / 2;
    const hy = hb.y + hb.height / 2;
    await page.mouse.move(hx, hy);
    await page.mouse.down();
    for (let i = 1; i <= 6; i++) await page.mouse.move(hx, hy + (dy * i) / 6);
    await page.mouse.up();
    await settle();
  };
  const h0 = (await (await page.$(".item:not(.image)")).boundingBox()).height;
  await page.waitForSelector(".item.selected:not(.image) .bend");
  await bendDrag(-60);
  const b1 = textItem().get("bend");
  const shown = await page.evaluate(() => {
    const el = document.querySelector(".item:not(.image)");
    return {
      bent: el.classList.contains("bent"),
      path: el.querySelector("svg.arc textPath")?.textContent,
      ta: getComputedStyle(el.querySelector(".text-body")).display,
      svg: getComputedStyle(el.querySelector("svg.arc")).display,
    };
  });
  check("bend handle up arches the text", b1 > 0 && b1 < 360, String(b1));
  check("a bent box shows its text on an arc", shown.bent && shown.path === "hello world!" && shown.ta === "none" && shown.svg === "block", JSON.stringify(shown));
  const h1 = (await (await page.$(".item:not(.image)")).boundingBox()).height;
  await bendDrag(420); // down past straight, to a full-circle bowl
  check("bending far snaps to a full circle", textItem().get("bend") === -360, String(textItem().get("bend")));
  const h2 = (await (await page.$(".item:not(.image)")).boundingBox()).height;
  check("the box grows with the bend", h0 < h1 && h1 < h2, JSON.stringify([h0, h1, h2]));
  await page.click("#undo");
  await settle();
  check("undo takes one bend step back", textItem().get("bend") === b1, String(textItem().get("bend")));
  await page.click("#undo");
  await settle();
  check("undo to straight stores no bend key", !textItem().has("bend") && !(await page.$(".item.bent")));
  await page.click(".item:not(.image)", { position: { x: 8, y: 8 } });
  await page.waitForSelector(".item.selected:not(.image) .bend");
  await bendDrag(80);
  check("bend handle down makes a bowl", textItem().get("bend") < 0, String(textItem().get("bend")));
  // A click edits it straight; leaving it shows the arc again.
  await page.click(".item:not(.image)");
  await settle();
  const editing = await page.evaluate(() => {
    const el = document.querySelector(".item:not(.image)");
    return el.querySelector(".cm-content") === document.activeElement && getComputedStyle(el.querySelector("svg.arc")).display === "none";
  });
  check("a bent box is straight while typing", editing);
  await page.keyboard.press("End");
  await page.keyboard.type("?");
  await page.keyboard.press("Escape");
  await page.mouse.click(sb.x + 30, sb.y + sb.height - 30);
  await settle();
  check(
    "after typing, the arc shows the new text",
    (await page.textContent(".item.bent svg.arc textPath")) === "hello world!?",
    await page.textContent(".item svg.arc textPath"),
  );
  await page.click("#undo"); // the typing
  await page.click("#undo"); // the bowl
  await settle();
  check("undo back to the straight text", !textItem().has("bend") && textItem().get("text").toString() === "hello world!");
}

// Restart: reload the page; everything comes back from the "Rust" copy.
await page.reload();
await page.waitForSelector(".item");
check("text survives reopen", (await page.textContent(".item .text-body")) === "hello world!");
check("stroke survives reopen", (await page.$$("#ink path:not(#ink-live)")).length === 1);
check("image survives reopen", (await page.$$(".item.image img")).length === 1);
check("title survives reopen", (await page.inputValue("#title")) === "Test note");

// Second note, switch back and forth.
await page.click("#new-note");
await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 2);
await settle();
{
  const items = (await page.$$(".item")).length;
  const title = await page.inputValue("#title");
  check("new note opens empty", items === 0 && title === "", JSON.stringify({ items, title }));
}
await page.click("#notes li:has-text('Test note')");
await page.waitForSelector(".item");
check("switching back shows the first note", (await page.textContent(".item .text-body")) === "hello world!");

// Delete the empty note (two clicks).
const untitled = page.locator("#notes li:has-text('Untitled')");
await untitled.hover();
await untitled.locator(".delete").click();
await untitled.locator(".delete").click();
await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 1);
check("two-click delete removes a note", notes.size === 1);

// ---- Page size (plan 0007), in its own note. ----
await page.click("#new-note");
await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 2);
await settle();
const pageNote = () => notes.get([...notes.keys()].at(-1));
await page.click("#more-button");
await page.click("#page-button");
await page.fill("#page-w", "600");
await page.fill("#page-h", "400");
await page.click("#page-form button[type=submit]");
await settle();
check("page size saved in the note", JSON.stringify(pageNote().getMap("meta").get("page")) === '{"w":600,"h":400}');
const pb = await (await page.$("#page")).boundingBox();
check("page is drawn at its size", pb && Math.round(pb.width) === 600 && Math.round(pb.height) === 400, JSON.stringify(pb));

await page.mouse.dblclick(pb.x + 100, pb.y + 100);
await page.keyboard.type("edge");
await page.mouse.click(pb.x + 500, pb.y + 50);
const edge = () => itemsOf(pageNote())[0];
{
  const b = await (await page.$(".item")).boundingBox();
  await page.mouse.move(b.x + 20, b.y + 15);
  await page.mouse.down();
  await page.mouse.move(b.x + 250, b.y + 150, { steps: 5 });
  await page.mouse.move(b.x + 470, b.y + 315, { steps: 5 });
  await page.mouse.up();
}
await settle();
{
  const h = await page.evaluate(() => document.querySelector(".item").offsetHeight);
  const [x, y, w] = ["x", "y", "w"].map((k) => edge().get(k));
  check("an item dragged past the edge stops at it", x + w === 600 && y + h === 400, JSON.stringify({ x, y, w, h }));
}

await page.keyboard.press("d");
await page.mouse.move(pb.x + 300, pb.y + 200);
await page.mouse.down();
await page.mouse.move(pb.x + 500, pb.y + 200, { steps: 4 });
await page.mouse.move(pb.x + 750, pb.y + 200, { steps: 4 });
await page.mouse.up();
await page.keyboard.press("v");
await settle();
{
  const pts = pageNote().getArray("strokes").get(0)?.points ?? [];
  const xs = pts.filter((_, i) => i % 2 === 0);
  check("ink stops at the page edge", xs.length > 2 && Math.max(...xs) === 600, JSON.stringify(xs));
}

await page.mouse.move(pb.x + 300, pb.y + 200);
await page.mouse.wheel(5000, 5000);
await settle();
{
  const p = await (await page.$("#page")).boundingBox();
  const s = await (await page.$("#surface")).boundingBox();
  const seen = Math.min(p.x + p.width, s.x + s.width) - Math.max(p.x, s.x);
  check("panning can't lose the page", seen >= 50, JSON.stringify({ p, s }));
}

await page.click("#more-button");
await page.click("#page-button");
await page.fill("#page-w", "200");
await page.fill("#page-h", "200");
await page.click("#page-form button[type=submit]");
await settle();
check("shrinking the page keeps the item where it was", edge().get("x") === 360);
check("an item left outside is dimmed", (await page.$$(".item.outside")).length === 1);
check("a toast says so", (await page.textContent("#toast")).includes("1 item is outside"));

await page.click("#more-button");
await page.click("#page-button");
await page.click("[data-page='']");
await settle();
check(
  "Infinite removes the page",
  !pageNote().getMap("meta").has("page") && (await page.isHidden("#page")) && !(await page.$(".item.outside")),
);
await page.mouse.move(pb.x + 300, pb.y + 200);
await page.mouse.wheel(4000, 4000);
await page.keyboard.press("f");
await settle();
{
  const b = await (await page.$(".item")).boundingBox();
  const s = await (await page.$("#surface")).boundingBox();
  check(
    "F fits the content on screen",
    b.x >= s.x && b.y >= s.y && b.x + b.width <= s.x + s.width && b.y + b.height <= s.y + s.height,
    JSON.stringify({ b, s }),
  );
}
{
  const li = page.locator("#notes li.active");
  await li.hover();
  await li.locator(".delete").click();
  await li.locator(".delete").click();
  await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 1);
}

// ---- Note list: folders, search, sort, window title (plan 0010). ----
{
  const rows = () =>
    page.$$eval("#notes li:not([hidden])", (ls) =>
      ls.map((l) => (l.classList.contains("folder") ? "F:" : "") + (l.querySelector(".name")?.textContent ?? l.textContent)),
    );
  const same = async (want) => JSON.stringify(await rows()) === JSON.stringify(want);
  const testId = [...notes.keys()][0];

  await page.click("#new-folder");
  await page.fill("#notes .folder-name", "Work");
  await page.press("#notes .folder-name", "Enter");
  await page.waitForSelector("#notes li.folder[data-folder='Work']");
  check("an empty new folder is listed", (await rows())[0] === "F:Work");

  // "+" on a folder makes a note in it and opens it.
  const work = page.locator("#notes li.folder[data-folder='Work']");
  await work.hover();
  await work.locator(".add").click();
  await settle();
  await page.fill("#title", "Plan");
  await settle();
  const planId = [...notes.keys()].at(-1);
  check("a note made in a folder lives there", folderOf(planId) === "Work");
  check("the window title follows the note", (await page.title()) === "Plan — Mara", await page.title());
  check("folders list their notes, then top-level notes", await same(["F:Work", "Plan", "Test note"]), JSON.stringify(await rows()));

  // Search narrows by title and by folder name.
  await page.fill("#search", "test");
  check("search filters by title", await same(["Test note"]), JSON.stringify(await rows()));
  await page.fill("#search", "work");
  check("search matches folder names", await same(["F:Work", "Plan"]), JSON.stringify(await rows()));
  await page.fill("#search", "zzz");
  check("search says when nothing matches", (await rows())[0] === "No matching notes");
  await page.fill("#search", "");

  // "Move to…" moves a closed note (Rust) and the open note (its document).
  const testRow = page.locator("#notes li.note:has-text('Test note')");
  await testRow.hover();
  await testRow.locator(".menu").click();
  await page.click("#notes .row-menu button:has-text('Work')");
  await settle();
  check("the menu moves a closed note", folderOf(testId) === "Work");
  const planRow = page.locator("#notes li.note:has-text('Plan')");
  await planRow.hover();
  await planRow.locator(".menu").click();
  await page.click("#notes .row-menu button:has-text('Top level')");
  await settle();
  check("the menu moves the open note through its document", folderOf(planId) === "");

  // Drag a note onto a folder.
  await page.locator("#notes li.note:has-text('Plan')").dragTo(page.locator("#notes li.folder[data-folder='Work']"));
  await settle();
  check(
    "dragging onto a folder moves the note",
    folderOf(planId) === "Work",
    JSON.stringify({ plan: folderOf(planId), test: folderOf(testId), rows: await rows() }),
  );

  // Collapsing hides a folder's notes.
  await page.click("#notes li.folder[data-folder='Work'] .twisty");
  check("a collapsed folder hides its notes", await same(["F:Work"]), JSON.stringify(await rows()));
  await page.click("#notes li.folder[data-folder='Work'] .twisty");

  // Renaming moves every note, the open one included.
  await page.dblclick("#notes li.folder[data-folder='Work'] .name");
  await page.fill("#notes .folder-name", "Home");
  await page.press("#notes .folder-name", "Enter");
  await page.waitForSelector("#notes li.folder[data-folder='Home']");
  await settle();
  check("renaming a folder moves all its notes", folderOf(planId) === "Home" && folderOf(testId) === "Home");

  // An edit moves a note to the top of its list.
  await page.click("#notes li.note:has-text('Test note')");
  await page.waitForSelector(".item");
  await page.fill("#title", "Test note!");
  await settle();
  check("the last edited note comes first, at once", await same(["F:Home", "Test note!", "Plan"]), JSON.stringify(await rows()));
  await page.fill("#title", "Test note");
  await settle();

  // Deleting a folder keeps its notes (they move to the top level).
  const home = page.locator("#notes li.folder[data-folder='Home']");
  await home.hover();
  await home.locator(".delete").click();
  await home.locator(".delete").click();
  await settle();
  check(
    "deleting a folder keeps its notes",
    notes.size === 2 && folderOf(planId) === "" && folderOf(testId) === "" && !(await page.$("#notes li.folder")),
  );

  // Folder order and colours (plan 0031), per device.
  {
    const folderRows = async () => (await rows()).filter((r) => r.startsWith("F:")).map((r) => r.slice(2)).join();
    const menu = async (name, item) => {
      const row = page.locator(`#notes li.folder[data-folder='${name}']`);
      await row.hover();
      await row.locator(".menu").click();
      if (item) await page.click(`#notes .row-menu button:has-text('${item}')`);
      await settle();
    };
    const sortBy = async (how) => {
      await page.click("#sort-folders");
      await page.locator(`#notes .row-menu button:text-is('${how}')`).last().click(); // folders come second
      await settle();
    };
    for (const f of ["Alpha", "Beta", "Gamma"]) rust("create_folder", { name: f });
    setFolder(testId, "Alpha");
    const inBeta = rust("create_note", { title: "In beta", folder: "Beta" });
    await sortBy("Last edited");
    check("folders: last edited first, empty ones last", (await folderRows()) === "Beta,Alpha,Gamma", await folderRows());
    await sortBy("Name");
    check("folders: by name", (await folderRows()) === "Alpha,Beta,Gamma", await folderRows());
    await menu("Gamma", "Move up");
    check("folders: Move up keeps an own order", (await folderRows()) === "Alpha,Gamma,Beta", await folderRows());
    const beta = page.locator("#notes li.folder[data-folder='Beta']");
    await beta.dragTo(page.locator("#notes li.folder[data-folder='Alpha']"), { targetPosition: { x: 60, y: 3 } });
    await settle();
    check("folders: dragging reorders", (await folderRows()) === "Beta,Alpha,Gamma", await folderRows());
    await menu("Beta");
    await page.click("#notes .row-menu .swatch[title='#30a46c']");
    const tinted = () => page.$$eval("#notes li.tinted", (ls) => ls.map((l) => l.querySelector(".name").textContent).join());
    check("folders: a colour marks the folder and its notes", (await tinted()) === "Beta,In beta", await tinted());
    await page.dblclick("#notes li.folder[data-folder='Beta'] .name");
    await page.fill("#notes .folder-name", "Zeta");
    await page.press("#notes .folder-name", "Enter");
    await settle();
    check("folders: renaming keeps place and colour", (await folderRows()) === "Zeta,Alpha,Gamma" && (await tinted()) === "Zeta,In beta", await folderRows());
    await page.reload();
    await page.waitForSelector("#notes li.folder");
    check("folders: order and colour are remembered", (await folderRows()) === "Zeta,Alpha,Gamma" && (await tinted()) === "Zeta,In beta", await folderRows());

    // Duplicate a note from its menu; the copy opens.
    const before = notes.size;
    const row = page.locator("#notes li.note:has-text('In beta')");
    await row.click({ button: "right" });
    await page.click("#notes .row-menu button:has-text('Duplicate')");
    await page.waitForFunction(() => document.querySelector("#title").value === "In beta copy");
    const copyId = [...notes.keys()].at(-1);
    check("a note can be duplicated, in its folder", notes.size === before + 1 && folderOf(copyId) === "Zeta");

    // Order of the notes in a folder: last edited, name, or the user's own.
    {
      const ids = ["Note 2", "apple", "Note 10"].map((title) => rust("create_note", { title, folder: "Gamma" }));
      const inGamma = () => page.$$eval("#notes li.note[data-parent='Gamma']", (ls) => ls.map((l) => l.querySelector(".name").textContent).join());
      const row = (title) => page.locator(`#notes li.note:has(.name:text-is('${title}'))`);
      const expect = async (what, want) => check(`notes: ${what}`, (await inGamma()) === want, await inGamma());
      const sortNotesBy = async (how) => {
        await page.click("#sort-folders");
        await page.click(`#notes .row-menu button:text-is('${how}')`); // the notes' choices come first
        await settle();
      };
      await sortNotesBy("Last edited");
      await expect("last edited first", "Note 10,apple,Note 2");
      await sortNotesBy("Name");
      await expect("by name, numbers in order", "apple,Note 2,Note 10");
      await row("Note 10").dragTo(row("apple"), { targetPosition: { x: 60, y: 3 } });
      await settle();
      await expect("dragging to the upper half lands before", "Note 10,apple,Note 2");
      const h = (await row("Note 2").boundingBox()).height;
      await row("Note 10").dragTo(row("Note 2"), { targetPosition: { x: 60, y: h - 3 } });
      await settle();
      await expect("dragging to the lower half lands after", "apple,Note 2,Note 10");
      await row("Note 10").click({ button: "right" });
      await page.click("#notes .row-menu button:has-text('Move up')");
      await page.click("#notes .row-menu button:has-text('Move up')");
      await expect("Move up twice, without reopening the menu", "Note 10,apple,Note 2");
      await page.click("#notes .row-menu button:has-text('Move down')");
      await expect("Move down", "apple,Note 10,Note 2");
      await row("Note 2").click();
      await page.waitForFunction(() => document.querySelector("#title").value === "Note 2");
      await page.fill("#title", "Note 3");
      await settle();
      await expect("an edit leaves the own order alone", "apple,Note 10,Note 3");
      await row("In beta").dragTo(row("Note 10"), { targetPosition: { x: 60, y: 3 } });
      await settle();
      await expect("a note from another folder lands where it is dropped", "apple,In beta,Note 10,Note 3");
      await page.reload();
      await page.waitForSelector("#notes li.folder");
      await expect("the own order is remembered", "apple,In beta,Note 10,Note 3");
      await sortNotesBy("Last edited");
      await page.waitForFunction(() => document.querySelector("#title").value !== "");
      await row("apple").click();
      await page.waitForFunction(() => document.querySelector("#title").value === "apple");
      await page.fill("#title", "pear");
      await settle();
      check("notes: with last edited, an edit moves a note up at once", (await inGamma()).startsWith("pear,"), await inGamma());
      await page.click("#notes li.note:has-text('Test note')");
      await page.waitForFunction(() => document.querySelector("#title").value === "Test note");
      for (const id of ids) notes.delete(id);
    }

    // Back to how the next sections expect it.
    await page.click("#notes li.note:has-text('Test note')");
    await page.waitForFunction(() => document.querySelector("#title").value === "Test note");
    for (const id of [inBeta, copyId]) notes.delete(id);
    for (const name of ["Alpha", "Gamma", "Zeta"]) {
      const f = page.locator(`#notes li.folder[data-folder='${name}']`);
      if (!(await f.count())) continue;
      await f.hover();
      await f.locator(".delete").click();
      await f.locator(".delete").click();
      await settle();
    }
    check("folders: cleaned up", (await folderRows()) === "" && folderOf(testId) === "", await folderRows());
  }

  // Leave one note for the phone section.
  const plan = page.locator("#notes li.note:has-text('Plan')");
  await plan.hover();
  await plan.locator(".delete").click();
  await plan.locator(".delete").click();
  await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 1);
}

// ---- A dropped file never replaces the app, wherever it lands. ----
{
  const dropped = await page.evaluate(() =>
    ["#sidebar", "#main header", "#tools", "#surface"].filter((sel) => {
      const dt = new DataTransfer();
      dt.setData("text/uri-list", "file:///home/u/cat.png"); // what WebKitGTK gives: no files
      const ev = () => new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true });
      return document.querySelector(sel).dispatchEvent(ev()); // true: the webview would open it
    }),
  );
  check("a dropped file is refused everywhere", dropped.length === 0, dropped.join(", "));
  await settle();
  check("…and a file nobody can read is explained", (await page.textContent("#toast")).includes("Media button"));

  // A file the webview withholds (Linux) comes from Rust: dropped beside the canvas, pasted.
  const images = () => itemsOf(firstNote()).filter((m) => m.get("kind") === "image").length;
  const n0 = images();
  native.push({ name: "cat.png", mime: "image/png", size: png.length });
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.setData("text/uri-list", "file:///home/u/cat.png");
    document.querySelector("#sidebar").dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  await settle();
  check("a withheld file dropped on the note list lands on the canvas", images() === n0 + 1, `${n0} → ${images()}`);
  native.push({ name: "", mime: "image/png", size: png.length });
  await page.evaluate(() => {
    document.activeElement?.blur();
    window.dispatchEvent(new ClipboardEvent("paste", { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }));
  });
  await settle();
  check("a withheld image can be pasted", images() === n0 + 2, `${n0} → ${images()}`);
  await page.click("#undo");
  await page.click("#undo");
  await settle();
  check("…each one undo step", images() === n0, String(images()));
}

// ---- Canvas editing: selection, group moves, clipboard, zoom, shortcuts (plan 0011). ----
{
  const testId = [...notes.keys()][0];
  await page.click("#new-note");
  await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 2);
  await settle();
  const canvasId = [...notes.keys()].at(-1);
  const doc = () => notes.get(canvasId);
  const items = () => [...doc().getMap("items").values()];
  const strokeArr = () => doc().getArray("strokes").toArray();
  const cb = await (await page.$("#surface")).boundingBox();
  const at = (x, y) => ({ x: cb.x + x, y: cb.y + y });
  const selectedCount = () => page.evaluate(() => document.querySelectorAll(".item.selected, #ink path.selected").length);

  check("an empty note shows the hint", await page.isVisible("#hint"));

  // Two text boxes and a stroke.
  for (const [x, y, word] of [[200, 150, "alpha"], [520, 150, "beta"]]) {
    await page.mouse.dblclick(at(x, y).x, at(x, y).y);
    await page.keyboard.type(word);
    await page.keyboard.press("Escape");
    await settle();
  }
  await page.keyboard.press("d");
  await page.mouse.move(at(200, 320).x, at(200, 320).y);
  await page.mouse.down();
  await page.mouse.move(at(400, 330).x, at(400, 330).y, { steps: 8 });
  await page.mouse.up();
  await settle();
  await page.keyboard.press("v");
  check("the hint goes once there is content", !(await page.isVisible("#hint")));
  check(
    "setup: two items and a stroke",
    items().length === 2 && strokeArr().length === 1,
    JSON.stringify({ texts: items().map((m) => m.get("text")?.toString()), strokes: strokeArr().length }),
  );

  // Box select: a mouse drag on empty canvas.
  await page.mouse.move(at(120, 90).x, at(120, 90).y);
  await page.mouse.down();
  await page.mouse.move(at(800, 400).x, at(800, 400).y, { steps: 6 });
  await page.mouse.up();
  check("dragging a box selects items and strokes", (await selectedCount()) === 3, String(await selectedCount()));
  check("a group selection shows its box", await page.isVisible("#sel-box"));

  // Moving the group: everything shifts, in one undo step.
  const before = { xs: items().map((m) => m.get("x")), p0: strokeArr()[0].points[0] };
  const alpha = await (await page.$(".item:has(.text-body)")).boundingBox();
  await page.mouse.move(alpha.x + 20, alpha.y + 10);
  await page.mouse.down();
  await page.mouse.move(alpha.x + 70, alpha.y + 40, { steps: 6 });
  await page.mouse.up();
  await settle();
  check(
    "dragging moves the whole selection",
    items().every((m, i) => m.get("x") === before.xs[i] + 50) && strokeArr()[0].points[0] === before.p0 + 50,
    JSON.stringify({ xs: items().map((m) => m.get("x")), before }),
  );
  await page.keyboard.press("Control+z");
  await settle();
  check(
    "one undo puts the whole group back",
    items().every((m, i) => m.get("x") === before.xs[i]) && strokeArr()[0].points[0] === before.p0,
  );

  // Shift+click removes one element; clicking a stroke selects it.
  await page.keyboard.press("Control+a");
  check("Ctrl+A selects everything", (await selectedCount()) === 3);
  await page.click(".item:has(.text-body) >> nth=0", { modifiers: ["Shift"] });
  check("Shift+click removes an element from the selection", (await selectedCount()) === 2);
  await page.keyboard.press("Escape");
  await page.mouse.click(at(300, 325).x, at(300, 325).y);
  check("clicking a stroke selects it", (await page.$$("#ink path.selected")).length === 1 && (await selectedCount()) === 1);

  // Arrow keys nudge; each press is its own undo step.
  const x0 = strokeArr()[0].points[0];
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Shift+ArrowRight");
  await settle();
  check("arrows nudge (Shift: 10)", strokeArr()[0].points[0] === x0 + 12, `${strokeArr()[0].points[0]} vs ${x0}`);
  await page.keyboard.press("Control+z");
  await settle();
  check("undo takes back one nudge", strokeArr()[0].points[0] === x0 + 2);

  // Copy and paste in the same note: offset copies of everything.
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+v");
  await settle();
  check("paste copies items and strokes", items().length === 4 && strokeArr().length === 2, `${items().length}/${strokeArr().length}`);
  check("the pasted copy is the new selection", (await selectedCount()) === 3);
  const texts = items().map((m) => m.get("text").toString()).sort();
  check("pasted text boxes keep their text", JSON.stringify(texts) === JSON.stringify(["alpha", "alpha", "beta", "beta"]));
  await page.keyboard.press("Control+d");
  await settle();
  check("Ctrl+D duplicates the selection", items().length === 6 && strokeArr().length === 3);
  await page.keyboard.press("Delete");
  await settle();
  check("Delete removes a group selection", items().length === 4 && strokeArr().length === 2);
  await page.keyboard.press("Control+z");
  await settle();
  check("undo brings the group back", items().length === 6 && strokeArr().length === 3);

  // Plain text from another app becomes a text box.
  await page.keyboard.press("Escape");
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.setData("text/plain", "from another app");
    window.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true }));
  });
  await settle();
  check("pasting plain text makes a text box", items().some((m) => m.get("text").toString() === "from another app"));

  // Click a text box (it goes into editing) and copy with nothing highlighted: the whole
  // box is copied, editing ends, and Ctrl+V pastes a copy of the box.
  {
    const before = items().length;
    const id = await page.evaluate(
      () => [...document.querySelectorAll(".item")].find((el) => el.querySelector(".text-body")?.textContent === "from another app")?.dataset.id,
    );
    await page.click(`.item[data-id="${id}"]`);
    await settle();
    check("a click puts a text box into editing", await page.evaluate(() => !!document.activeElement?.closest(".item .cm-content")));
    await page.keyboard.press("End"); // caret only, nothing highlighted
    await page.keyboard.press("Control+c");
    check("Ctrl+C with just the caret ends editing", await page.evaluate(() => document.activeElement?.tagName !== "TEXTAREA"));
    await page.keyboard.press("Control+v");
    await settle();
    check("…and Ctrl+V pastes a copy of the whole box", items().length === before + 1, `${items().length} vs ${before + 1}`);
  }

  // Copy an image to another note: its bytes go into that note.
  await page.click("#notes li.note:has-text('Test note')");
  await page.waitForSelector(".item.image");
  await page.click(".item.image");
  await page.keyboard.press("Control+c");
  await page.click("#notes li.note:has-text('Untitled')");
  await page.waitForFunction(() => document.querySelectorAll(".item").length >= 7);
  await page.keyboard.press("Control+v");
  await settle();
  await settle();
  const pastedImage = items().find((m) => m.get("kind") === "image");
  check(
    "an image pasted into another note is stored in that note",
    !!pastedImage && blobs.has(`${canvasId}/${pastedImage.get("blob")}`),
    JSON.stringify([...blobs.keys()]),
  );
  check("the pasted image shows", (await page.$$(".item.image img")).length === 1);
  void testId;

  // Zoom keys and the zoom readout.
  await page.keyboard.press("Control+=");
  check("Ctrl+= zooms in", (await page.textContent("#zoom")) === "125%", await page.textContent("#zoom"));
  await page.keyboard.press("Control+-");
  await page.keyboard.press("Control+-");
  check("Ctrl+- zooms out", (await page.textContent("#zoom")) === "80%", await page.textContent("#zoom"));
  await page.keyboard.press("Control+0");
  check("Ctrl+0 resets to 100%", (await page.textContent("#zoom")) === "100%");
  await page.click("#zoom-in");
  await page.click("#zoom-in");
  check("+ steps by 10 points", (await page.textContent("#zoom")) === "120%", await page.textContent("#zoom"));
  await page.click("#zoom-out");
  check("− steps back", (await page.textContent("#zoom")) === "110%", await page.textContent("#zoom"));
  await page.click("#zoom");
  check("clicking the readout opens a field", (await page.isVisible("#zoom-input")) && !(await page.isVisible("#zoom")));
  await page.fill("#zoom-input", "250");
  await page.press("#zoom-input", "Enter");
  check("a typed value applies", (await page.textContent("#zoom")) === "250%" && !(await page.isVisible("#zoom-input")), await page.textContent("#zoom"));
  await page.click("#zoom");
  await page.fill("#zoom-input", "5000");
  await page.press("#zoom-input", "Enter");
  check("a typed value is clamped", (await page.textContent("#zoom")) === "800%", await page.textContent("#zoom"));
  await page.click("#zoom");
  await page.fill("#zoom-input", "40");
  await page.press("#zoom-input", "Escape");
  check("Escape keeps the zoom", (await page.textContent("#zoom")) === "800%" && (await page.isVisible("#zoom")));
  await page.keyboard.press("Control+0");

  // Note shortcuts.
  await page.keyboard.press("Control+\\");
  check("Ctrl+\\ hides the note list", await page.evaluate(() => document.body.classList.contains("no-sidebar")));
  await page.keyboard.press("Control+f");
  check(
    "Ctrl+F shows the list and focuses search",
    await page.evaluate(() => !document.body.classList.contains("no-sidebar") && document.activeElement?.id === "search"),
  );
  await page.keyboard.press("Escape");
  const count = notes.size;
  await page.keyboard.press("Control+n");
  await settle();
  check("Ctrl+N makes and opens a new note", notes.size === count + 1 && (await page.inputValue("#title")) === "");

  // ---- Text styling, whole box (plan 0012), on the new note. ----
  {
    const sdoc = () => notes.get([...notes.keys()].at(-1));
    const texts = () => [...sdoc().getMap("items").values()].filter((m) => m.get("kind") === "text");
    const byText = (t) => texts().find((m) => m.get("text").toString() === t);
    const typing = () => page.evaluate(() => !!document.activeElement?.closest(".item .cm-content"));
    await page.mouse.dblclick(at(200, 150).x, at(200, 150).y);
    await page.keyboard.type("styled");
    await settle();
    check("editing a text box shows the text controls", (await page.isVisible("#text-tools")) && !(await page.isVisible("#tools .width")));
    check(
      "the default text font is the bundled Inter",
      (await page.evaluate(() => getComputedStyle(document.activeElement).fontFamily)).includes("Mara Inter"),
    );
    await page.keyboard.press("Control+b");
    await settle();
    check("Ctrl+B bolds the box while typing", byText("styled")?.get("b") === true && (await typing()));
    const h0 = await page.evaluate(() => document.activeElement.offsetHeight);
    await page.selectOption("#size-preset", "36");
    await settle();
    check("a size preset applies", byText("styled")?.get("size") === 36);
    check("…and typing carries on in the box", await typing());
    check("…and the box grows to fit", (await page.evaluate(() => document.activeElement.offsetHeight)) > h0);
    await page.click('#tools .swatch[data-color="#e5484d"]');
    await settle();
    check("a swatch colours the text, not the ink", byText("styled")?.get("color") === "#e5484d" && !(await page.isVisible("#tools .width")));
    await page.click("#align"); // left → centre
    await settle();
    check("alignment applies", byText("styled")?.get("align") === "center");
    await page.fill("#size", "50");
    await page.press("#size", "Enter");
    await settle();
    check("a custom size applies", byText("styled")?.get("size") === 50);
    await page.fill("#size", "999");
    await page.press("#size", "Enter");
    await settle();
    check("a custom size is capped at 200", byText("styled")?.get("size") === 200);
    await page.selectOption("#font", "serif");
    await settle();
    check("a font applies", byText("styled")?.get("font") === "serif");
    await page.selectOption("#font", "sans");
    await settle();
    check("the default font stores no key", !byText("styled")?.has("font"));
    await page.keyboard.press("Escape");
    await settle();

    // A plain box keeps no style keys (so older notes are unchanged). On empty canvas:
    // a double-click on an existing box edits it rather than making a new one.
    await page.mouse.dblclick(sb.x + sb.width - 150, sb.y + sb.height - 160);
    await page.keyboard.type("plain");
    await page.keyboard.press("Escape");
    await settle();
    check(
      "an unstyled box has no style keys",
      ["font", "size", "color", "align", "b", "i", "u"].every((k) => !byText("plain")?.has(k)),
    );

    // Several boxes at once, one undo step.
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Control+i");
    await settle();
    check("Ctrl+I italicizes every selected box", texts().every((m) => m.get("i") === true));
    await page.keyboard.press("Control+z");
    await settle();
    check("one undo takes it back from all", texts().every((m) => !m.has("i")) && byText("styled")?.get("b") === true);
    await page.keyboard.press("Control+u");
    await settle();
    check("Ctrl+U underlines", texts().every((m) => m.get("u") === true));
    check(
      "the toolbar follows undo",
      await page.evaluate(() => document.querySelector('[data-style="u"]').classList.contains("active")),
    );

    // Copies keep their style.
    await page.keyboard.press("Escape");
    await page.click(`.item:has(.text-body[data-style*="200"])`);
    await page.keyboard.press("Escape"); // leave editing, keep the selection
    await page.click(`.item:has(.text-body[data-style*="200"])`);
    await page.keyboard.press("End");
    await page.keyboard.press("Control+d");
    await settle();
    const copies = texts().filter((m) => m.get("text").toString() === "styled");
    check(
      "a duplicate keeps the style",
      copies.length === 2 && copies.every((m) => m.get("b") && m.get("size") === 200 && m.get("color") === "#e5484d"),
      JSON.stringify(copies.map((m) => m.toJSON())),
    );

    // Styling a new, still empty box keeps it.
    await page.keyboard.press("Escape");
    await page.mouse.dblclick(at(600, 450).x, at(600, 450).y);
    await page.selectOption("#size-preset", "24");
    await page.keyboard.type("later");
    await settle();
    check("styling an empty new box keeps it for typing", byText("later")?.get("size") === 24);

    // Installed fonts: a searchable list, and a missing font is named, not lost.
    await page.selectOption("#font", { label: "More fonts…" });
    check("More fonts… opens the installed-font list", await page.isVisible("#font-panel"));
    await page.waitForFunction(() => document.querySelectorAll("#font-list button").length === 3);
    await page.keyboard.type("serif");
    check("the list filters as you type", (await page.$$("#font-list button")).length === 1);
    await page.keyboard.press("Enter");
    await settle();
    check("Enter picks the first match", byText("later")?.get("font") === "sys:Noto Serif" && !(await page.isVisible("#font-panel")));
    check("…and typing carries on in the box", await typing());
    check(
      "the picked font shows in the menu",
      (await page.evaluate(() => document.querySelector("#font").selectedOptions[0].textContent)) === "Noto Serif",
    );
    await page.keyboard.press("Escape");

    // A note made on a device with a font this one lacks.
    {
      const d = new Y.Doc();
      d.getMap("meta").set("title", "Fonts");
      const m = new Y.Map();
      d.getMap("items").set("g1", m);
      for (const [k, v] of [["kind", "text"], ["x", 100], ["y", 100], ["w", 200], ["z", 1], ["font", "sys:Gone Font"]]) m.set(k, v);
      m.set("text", new Y.Text("gone"));
      notes.set("nfonts", d);
      markEdited("nfonts");
      await page.click("#new-folder"); // any refresh of the list: cancel the new folder at once
      await page.press("#notes .folder-name", "Escape");
      await page.click("#notes li.note:has-text('Fonts')");
      await page.waitForSelector(".item");
      await page.click(".item");
      await settle();
      check(
        "a font missing on this device is marked, and kept",
        (await page.evaluate(() => document.querySelector("#font").selectedOptions[0].textContent)) === "Gone Font (not on this device)" &&
          d.getMap("items").get("g1").get("font") === "sys:Gone Font",
      );
      check(
        "…and the text falls back to the default font",
        (await page.evaluate(() => getComputedStyle(document.querySelector(".item .text-body")).fontFamily)).includes("Mara Inter"),
      );
      await page.keyboard.press("Escape");
      const li = page.locator("#notes li.note:has-text('Fonts')");
      await li.hover();
      await li.locator(".delete").click();
      await li.locator(".delete").click();
      await settle();
    }
  }

  // ---- Custom colours, layering (plan 0015), in a new note. ----
  {
    await page.click("#new-note");
    await settle();
    const cur = () => notes.get([...notes.keys()].at(-1));
    // The custom colour popover (no system window): type a hex value, Enter.
    const pick = async (c) => {
      await page.click("#custom-color");
      await page.fill("#cp-hex", c);
      await page.press("#cp-hex", "Enter");
    };
    const pixel = (x, y) =>
      page.screenshot({ clip: { x, y, width: 1, height: 1 } }).then((buf) =>
        page.evaluate(async (b64) => {
          const img = new Image();
          img.src = `data:image/png;base64,${b64}`;
          await img.decode();
          const c = new OffscreenCanvas(1, 1).getContext("2d");
          c.drawImage(img, 0, 0);
          return [...c.getImageData(0, 0, 1, 1).data.slice(0, 3)];
        }, buf.toString("base64")),
      );

    await page.setInputFiles("#media-input", { name: "blue.png", mimeType: "image/png", buffer: png });
    await page.waitForSelector(".item.image img");
    await page.waitForFunction(() => document.querySelector(".item.image img").naturalWidth > 0);
    await page.keyboard.press("Escape");
    await pick("#ff0000");
    check(
      "a picked colour becomes the ink colour and a swatch",
      (await page.getAttribute("#surface", "data-tool")) === "draw" &&
        (await page.$("#recent-colors .swatch.active[data-color='#ff0000']")) !== null,
    );
    const ib = await (await page.$(".item.image")).boundingBox();
    const cx = Math.round(ib.x + ib.width / 2);
    const cy = Math.round(ib.y + ib.height / 2);
    await page.mouse.move(cx - 60, cy);
    await page.mouse.down();
    await page.mouse.move(cx + 60, cy, { steps: 8 });
    await page.mouse.up();
    await settle();
    check("the stroke has the picked colour", cur().getArray("strokes").get(0)?.color === "#ff0000");
    const [r1, , b1] = await pixel(cx, cy);
    check("a drawing shows above an image", r1 > 200 && b1 < 80, JSON.stringify([r1, b1]));
    // Moving the image raises it among items, but never above drawings.
    await page.keyboard.press("v");
    await page.mouse.move(ib.x + 10, ib.y + 10);
    await page.mouse.down();
    await page.mouse.move(ib.x + 30, ib.y + 20, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.press("Escape");
    await settle();
    const [r2, , b2] = await pixel(cx, cy);
    check("…also after the image is moved (raised)", r2 > 200 && b2 < 80, JSON.stringify([r2, b2]));

    // The popover pops out of its swatch; the square sets saturation and brightness.
    {
      await page.click("#custom-color");
      const pb = await (await page.$("#color-panel")).boundingBox();
      const swb = await (await page.$("#custom-color")).boundingBox();
      check(
        "the custom colour popover opens above its swatch",
        pb && pb.y + pb.height <= swb.y && pb.x <= swb.x + swb.width && pb.x + pb.width >= swb.x,
        JSON.stringify({ pb, swb }),
      );
      const before = await page.inputValue("#cp-hex");
      const sq = await (await page.$("#cp-sv")).boundingBox();
      await page.mouse.click(sq.x + 5, sq.y + sq.height - 5); // near black
      const after = await page.inputValue("#cp-hex");
      check("the square changes the colour", /^#[0-9a-f]{6}$/.test(after) && after !== before && parseInt(after.slice(1, 3), 16) < 30, `${before} → ${after}`);
      // Hue on a near-black colour: lifted to a visible colour of that hue (it used to stay grey).
      // Dragged with the pointer, as a person does: the panel cancels presses to keep the
      // text focus, which once cancelled the slider's own drag (it couldn't move).
      const hb = await (await page.$("#cp-hue")).boundingBox();
      const at = (deg) => hb.x + 7 + ((hb.width - 14) * deg) / 359;
      await page.mouse.move(at(10), hb.y + hb.height / 2);
      await page.mouse.down();
      await page.mouse.move(at(60), hb.y + hb.height / 2, { steps: 4 });
      await page.mouse.move(at(120), hb.y + hb.height / 2, { steps: 4 });
      await page.mouse.up();
      const dragged = Number(await page.inputValue("#cp-hue"));
      check("the hue slider follows a drag", Math.abs(dragged - 120) <= 3, String(dragged));
      const green = await page.inputValue("#cp-hex");
      const [r, g, b] = [1, 3, 5].map((i) => parseInt(green.slice(i, i + 2), 16));
      check("hue on black gives a visible colour of that hue", g > 100 && g > r + 40 && g > b + 40, green);
      await page.keyboard.press("Escape");
      check("Escape closes the popover", !(await page.isVisible("#color-panel")));
    }

    // Rotate a selection (plan 0015): Ctrl+A, then a quarter turn on the selection's handle.
    {
      const stroke = () => cur().getArray("strokes").get(0);
      const img = () => itemsOf(cur()).find((m) => m.get("kind") === "image");
      const p0 = [...stroke().points];
      const at0 = [img().get("x"), img().get("y"), img().get("w"), img().get("h")];
      await page.mouse.click(sb.x + 40, sb.y + 40); // focus the canvas, nothing selected
      await page.keyboard.press("Control+a");
      await page.waitForSelector("#sel-rotate", { state: "visible" });
      const turnBy = async (quarters) => {
        const bb = await (await page.$("#sel-box")).boundingBox();
        const hb = await (await page.$("#sel-rotate")).boundingBox();
        const cx = bb.x + bb.width / 2;
        const cy = bb.y + bb.height / 2;
        const hx = hb.x + hb.width / 2;
        const hy = hb.y + hb.height / 2;
        const r = Math.hypot(hx - cx, hy - cy);
        const a0 = Math.atan2(hy - cy, hx - cx);
        await page.mouse.move(hx, hy);
        await page.mouse.down();
        for (let i = 1; i <= 9; i++) {
          const a = a0 + (i / 9) * quarters * (Math.PI / 2);
          await page.mouse.move(cx + r * Math.cos(a), cy + r * Math.sin(a));
        }
        await page.mouse.up();
        await settle();
      };
      await turnBy(1);
      const p1 = stroke().points;
      // The stroke was horizontal: a quarter turn makes it vertical (same x, spread in y).
      const xs = p1.filter((_, k) => k % 2 === 0);
      const ys = p1.filter((_, k) => k % 2 === 1);
      check(
        "the selection's rotate handle turns a drawing a quarter",
        Math.max(...xs) - Math.min(...xs) < 2 && Math.max(...ys) - Math.min(...ys) > 100,
        JSON.stringify(p1.slice(0, 6)),
      );
      const [x0, y0, w0, h0] = at0;
      // The offset from the image's centre to the drawing's centre turns by 90° too.
      const mid = (pts) => [
        (Math.min(...pts.filter((_, k) => k % 2 === 0)) + Math.max(...pts.filter((_, k) => k % 2 === 0))) / 2,
        (Math.min(...pts.filter((_, k) => k % 2 === 1)) + Math.max(...pts.filter((_, k) => k % 2 === 1))) / 2,
      ];
      const v0 = [mid(p0)[0] - (x0 + w0 / 2), mid(p0)[1] - (y0 + h0 / 2)];
      const v1 = [mid(p1)[0] - (img().get("x") + w0 / 2), mid(p1)[1] - (img().get("y") + h0 / 2)];
      check("…and the image with it", img().get("r") === 90, String(img().get("r")));
      check(
        "…around one centre (the image keeps its place relative to the drawing)",
        Math.abs(v1[0] + v0[1]) < 3 && Math.abs(v1[1] - v0[0]) < 3,
        JSON.stringify({ v0, v1 }),
      );
      await page.click("#undo");
      await settle();
      check(
        "one undo turns the whole selection back",
        JSON.stringify(stroke().points) === JSON.stringify(p0) && !img().get("r") && img().get("x") === x0 && img().get("y") === y0,
      );
      await page.keyboard.press("Escape");
    }

    // In text mode the picker colours the selected text.
    await page.mouse.dblclick(sb.x + 120, sb.y + sb.height - 200);
    await page.keyboard.type("custom");
    await pick("#123456");
    await settle();
    const t = itemsOf(cur()).find((m) => m.get("kind") === "text");
    check("a picked colour colours the text being typed", t?.get("color") === "#123456", JSON.stringify(t?.toJSON()));
    for (const c of ["#111111", "#222222", "#333333"]) await pick(c);
    const recent = await page.$$eval("#recent-colors .swatch", (bs) => bs.map((b) => b.dataset.color));
    check("the last 4 picked colours are kept", JSON.stringify(recent) === '["#333333","#222222","#111111","#123456"]', JSON.stringify(recent));
    await page.keyboard.press("Escape");
    await page.mouse.click(sb.x + 30, sb.y + sb.height - 120);
    check(
      "the drawing toolbar fits too",
      await page.$eval("#tools", (el) => el.scrollWidth <= el.clientWidth + 1),
      String(await page.$eval("#tools", (el) => `${el.scrollWidth} > ${el.clientWidth}`)),
    );
    await page.mouse.click(sb.x + 120, sb.y + sb.height - 200); // the text box again
    await page.mouse.click(sb.x + 120, sb.y + sb.height - 200);
    check(
      "the text toolbar still fits with 4 custom colours",
      await page.$eval("#tools", (el) => el.scrollWidth <= el.clientWidth + 1),
      String(await page.$eval("#tools", (el) => `${el.scrollWidth} > ${el.clientWidth}`)),
    );
    await page.keyboard.press("Escape");
    const li = page.locator("#notes li.note >> nth=0");
    await li.hover();
    await li.locator(".delete").click();
    await li.locator(".delete").click();
    await settle();
  }

  // ---- Web links (plan 0016), in a new note. Web requests are answered by the test. ----
  {
    await page.click("#new-note");
    await settle();
    const cur = () => notes.get([...notes.keys()].at(-1));
    const links = () => itemsOf(cur()).filter((m) => m.get("kind") === "link");
    const problems0 = problems.length; // this block makes some loads fail on purpose
    await page.route("https://example.test/cat.png", (r) => r.fulfill({ body: png, contentType: "image/png" }));
    await page.route("https://example.test/clip.mp4", (r) => r.abort());
    await page.route("https://i.ytimg.com/**", (r) => r.fulfill({ body: png, contentType: "image/png" }));
    await page.route("https://www.youtube-nocookie.com/**", (r) => r.fulfill({ body: "<p>player</p>", contentType: "text/html" }));
    const pasteText = (t) =>
      page.evaluate((t) => {
        const dt = new DataTransfer();
        dt.setData("text/plain", t);
        window.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true }));
      }, t);
    const last = () => page.locator(".item.link").last();

    await page.mouse.click(sb.x + 40, sb.y + 40);
    await pasteText("https://example.test/cat.png");
    await settle();
    await page.waitForFunction(() => document.querySelector(".item.link img")?.naturalWidth > 0);
    check("a pasted image URL becomes a link showing the image", links().length === 1 && links()[0].get("url") === "https://example.test/cat.png");

    await pasteText("https://example.test/clip.mp4");
    await page.waitForFunction(() => document.querySelectorAll(".link-card").length === 1);
    check("a video that can't load shows its URL instead", (await last().textContent()).includes("example.test/clip.mp4"));

    await pasteText("  https://www.youtube.com/watch?v=dQw4w9WgXcQ  ");
    await settle();
    check("a YouTube link shows its thumbnail and a play button", (await last().locator(".link-play").count()) === 1);
    await last().click({ position: { x: 40, y: 40 } }); // select it
    await last().click({ position: { x: 40, y: 40 } }); // a click on a selected video: still no player
    check("a single click doesn't play a video", (await last().locator("iframe").count()) === 0);
    await last().dblclick({ position: { x: 40, y: 40 } });
    await page.waitForSelector(".item.link iframe");
    check(
      "a double-click loads the privacy-enhanced player",
      (await page.getAttribute(".item.link iframe", "src")) === "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&enablejsapi=1",
    );
    {
      // A playing video still drags: the player takes no clicks.
      const b0 = await last().boundingBox();
      await page.mouse.move(b0.x + 60, b0.y + 60);
      await page.mouse.down();
      await page.mouse.move(b0.x + 120, b0.y + 90, { steps: 5 });
      await page.mouse.up();
      await settle();
      const b1 = await last().boundingBox();
      check("a playing video drags like anything else", Math.round(b1.x - b0.x) === 60 && Math.round(b1.y - b0.y) === 30, JSON.stringify([b0, b1]));
    }

    await page.keyboard.press("Escape");
    await pasteText("see https://example.test/cat.png");
    await settle();
    check("text with a URL in it stays text", itemsOf(cur()).some((m) => m.get("kind") === "text" && m.get("text").toString().startsWith("see ")));
    await pasteText("https://example.test/notes/page");
    await settle();
    check("a page link shows a card with its URL", (await last().locator(".link-card strong").textContent()) === "example.test");

    // A selected link offers to open the original in the browser.
    await last().click({ position: { x: 4, y: 4 } });
    await last().locator(".link-open").click();
    await settle();
    check("Open ↗ opens a selected link in the browser", opened.at(-1) === "https://example.test/notes/page", JSON.stringify(opened));

    // The toolbar's Link button: a popover, not a window.
    await page.keyboard.press("Escape");
    await page.click("#add-link");
    check("the Link button opens a popover", await page.isVisible("#link-panel"));
    await page.fill("#link-url", "not a link");
    await page.press("#link-url", "Enter");
    check("…which refuses something that isn't a URL", await page.isVisible("#link-panel"));
    const n0 = links().length;
    await page.fill("#link-url", "https://example.test/cat.png");
    await page.press("#link-url", "Enter");
    await settle();
    check("…and adds a link", links().length === n0 + 1 && !(await page.isVisible("#link-panel")));

    // A video file through the Media button: stored in the note, shown like YouTube.
    {
      const webm = Buffer.from(
        await page.evaluate(async () => {
          const c = document.createElement("canvas");
          c.width = 160;
          c.height = 90;
          const g = c.getContext("2d");
          const rec = new MediaRecorder(c.captureStream(10), { mimeType: "video/webm" });
          const parts = [];
          rec.ondataavailable = (e) => parts.push(e.data);
          rec.start();
          for (let i = 0; i < 6; i++) {
            g.fillStyle = i % 2 ? "#e5484d" : "#3e63dd";
            g.fillRect(0, 0, 160, 90);
            await new Promise((r) => setTimeout(r, 60));
          }
          await new Promise((r) => ((rec.onstop = r), rec.stop()));
          return [...new Uint8Array(await new Blob(parts).arrayBuffer())];
        }),
      );
      check("the toolbar button is called Media", (await page.textContent("#add-media")) === "Media");
      await page.setInputFiles("#media-input", { name: "clip.webm", mimeType: "video/webm", buffer: webm });
      await page.waitForSelector(".item.video video");
      const vid = itemsOf(cur()).find((m) => m.get("kind") === "video");
      check("an uploaded video is stored in the note", !!vid && blobs.has(`${cur() && [...notes.keys()].at(-1)}/${vid.get("blob")}`));
      check("…keeping its proportions (16:9)", vid && Math.abs(vid.get("w") / vid.get("h") - 16 / 9) < 0.02, `${vid?.get("w")}x${vid?.get("h")}`);
      check("…and shows a play button over its first frame", (await page.locator(".item.video .link-play").count()) === 1);
      // A point on the video that no text box covers (text stays above media).
      const onVideo = await page.evaluate(() => {
        const r = document.querySelector(".item.video").getBoundingClientRect();
        for (let y = r.top + 5; y < r.bottom; y += 5)
          for (let x = r.left + 5; x < r.right; x += 5)
            if (document.elementFromPoint(x, y)?.closest(".item.video")) return { x, y };
        return null;
      });
      await page.mouse.click(onVideo.x, onVideo.y);
      check("a click selects a video without playing it", await page.evaluate(() => document.querySelector(".item.video video").paused));
      await page.keyboard.press("k");
      await page.waitForFunction(() => document.querySelector(".item.video video").controls);
      check("K plays the selected video", await page.evaluate(() => !document.querySelector(".item.video video").paused || document.querySelector(".item.video video").ended));
      await page.keyboard.press("k");
      check("…and K again pauses it", await page.evaluate(() => document.querySelector(".item.video video").paused));
      check("a selected video shows a ▶ button", (await page.isVisible(".item.video .media-play")) && (await page.textContent(".item.video .media-play")) === "▶");
      await page.click(".item.video .media-play");
      await page.waitForFunction(() => !document.querySelector(".item.video video").paused || document.querySelector(".item.video video").ended);
      check("…which plays it", true);
      await page.waitForFunction(() => document.querySelector(".item.video .media-play").textContent === "▶", null, { timeout: 5000 });
      check("…and turns back to ▶ when it ends", true);
      check("a picture has no ▶ button", !(await page.isVisible(".item.link:not(.video):has(img) .media-play")));
      // Media stays under text, even when moved (raised) after the text was written.
      await page.mouse.dblclick(sb.x + 60, sb.y + 60);
      await page.keyboard.type("on top");
      await page.keyboard.press("Escape");
      await settle();
      const vb = await page.locator(".item.video").boundingBox();
      const tb = await page.locator(".item:has(.text-body)").last().boundingBox();
      await page.mouse.move(vb.x + 30, vb.y + 30);
      await page.mouse.down();
      await page.mouse.move(tb.x + 10, tb.y + 5, { steps: 6 }); // drag the video over the text
      await page.mouse.up();
      await settle();
      const onTop = await page.evaluate(({ x, y }) => !!document.elementFromPoint(x, y)?.closest(".item:has(.text-body)"), { x: tb.x + tb.width / 2, y: tb.y + tb.height / 2 });
      check("text stays above a video moved onto it", onTop);
      await page.keyboard.press("Escape");
    }

    // Audio (plan 0017): an uploaded WAV, then a recording from the (fake) microphone.
    {
      const rate = 8000;
      const samples = rate / 2;
      const wav = Buffer.alloc(44 + samples * 2);
      wav.write("RIFF", 0, "latin1");
      wav.writeUInt32LE(36 + samples * 2, 4);
      wav.write("WAVEfmt ", 8, "latin1");
      wav.writeUInt32LE(16, 16);
      wav.writeUInt16LE(1, 20);
      wav.writeUInt16LE(1, 22);
      wav.writeUInt32LE(rate, 24);
      wav.writeUInt32LE(rate * 2, 28);
      wav.writeUInt16LE(2, 32);
      wav.writeUInt16LE(16, 34);
      wav.write("data", 36, "latin1");
      wav.writeUInt32LE(samples * 2, 40);
      for (let i = 0; i < samples; i++) wav.writeInt16LE(Math.round(8000 * Math.sin(i / 4)), 44 + i * 2);
      await page.setInputFiles("#media-input", { name: "tone.wav", mimeType: "audio/wav", buffer: wav });
      await page.waitForSelector(".item.audio .audio-play");
      const aud = () => itemsOf(cur()).filter((m) => m.get("kind") === "audio");
      check("an uploaded audio file becomes a player named after it", aud().length === 1 && aud()[0].get("name") === "tone");
      await page.waitForFunction(() => document.querySelector(".item.audio .audio-time")?.textContent === "0:00");
      await page.locator(".item.audio").click({ position: { x: 150, y: 4 } });
      await page.locator(".item.audio .audio-play").click();
      await page.waitForFunction(() => document.querySelector(".item.audio .audio-play")?.textContent === "❚❚");
      check("play plays it", true);
      await page.waitForFunction(() => document.querySelector(".item.audio .audio-play")?.textContent === "▶", null, { timeout: 5000 });
      check("…to the end", true);
      await page.keyboard.press("Escape");

      await page.click("#record");
      check("Record opens a popover, not recording yet", (await page.isVisible("#record-panel")) && !(await page.$("#record-panel.recording")));
      await page.click("#rec-start");
      await page.waitForSelector("#record-panel.recording");
      await page.waitForTimeout(1300);
      check("the timer runs while recording", (await page.textContent("#rec-time")) !== "0:00");
      await page.click("#rec-stop");
      await page.waitForFunction(() => document.querySelectorAll(".item.audio").length === 2);
      check("Stop adds the recording as an audio note", aud().some((m) => m.get("name").startsWith("Recording")) && !(await page.isVisible("#record-panel")));
      await page.waitForFunction(() => document.querySelectorAll(".item.audio .audio-time")[1]?.textContent === "0:01");
      check("…and shows its length", true);
      await page.click("#record");
      await page.click("#rec-start");
      await page.waitForSelector("#record-panel.recording");
      await page.click("#rec-cancel");
      await settle();
      check("Cancel discards a recording", aud().length === 2);
    }

    // Linked local files (plan 0016): by reference; this device resolves, or Locate….
    {
      const files = () => itemsOf(cur()).filter((m) => m.get("kind") === "file");
      await page.click("#add-link");
      check("the Link popover offers local files and names the media folder", (await page.textContent("#media-path")) === "/home/u/Mara media");
      await page.click("#media-change");
      await page.waitForFunction(() => document.getElementById("media-path").textContent === "/home/u/Other media");
      check("…which can be changed", true);
      localFiles.pick.push({ fid: "f1", rel: "trip/cat.png", name: "cat.png", size: png.length, kind: "image" });
      localFiles.here.add("f1");
      await page.click("#link-file");
      await page.waitForFunction(() => document.querySelector(".item.file img")?.naturalWidth > 0);
      const f1 = files()[0];
      check(
        "a linked image shows, stored as a reference (no path)",
        f1?.get("fid") === "f1" && f1.get("rel") === "trip/cat.png" && f1.get("name") === "cat.png" && !f1.has("blob") && !f1.has("path"),
        JSON.stringify(f1?.toJSON()),
      );
      await page.locator(".item.file").first().click({ position: { x: 4, y: 4 } });
      await page.locator(".item.file .link-open").first().click();
      check("Open ↗ hands a linked file to its app", opened.at(-1) === "file:f1");
      await page.keyboard.press("Escape");
      localFiles.pick.push({ fid: "f2", rel: null, name: "plan.pdf", size: 52000, kind: "other" });
      await page.click("#add-link");
      await page.click("#link-file");
      await page.waitForFunction(() => document.querySelectorAll(".item.file").length === 2);
      const second = page.locator(".item.file").nth(1);
      await page.waitForFunction(() => document.querySelectorAll(".item.file")[1]?.textContent.includes("not on this device"));
      check("a file this device lacks shows its name and Locate…", (await second.textContent()).includes("plan.pdf"));
      await second.click({ position: { x: 4, y: 4 } });
      await second.locator("button", { hasText: "Locate…" }).click();
      await page.waitForFunction(() => document.querySelectorAll(".item.file")[1]?.textContent.includes("Open it in its app"));
      check("…and once located it can be opened", true);
      await page.keyboard.press("Escape");
    }

    // The Text tool (plan 0026): a click places a box there, a drag sets its width; then
    // back to Select. Keys S/D/E/T switch tools; Esc always returns to Select.
    {
      const texts = () => itemsOf(cur()).filter((m) => m.get("kind") === "text");
      const tool = () => page.$eval("#surface", (el) => el.dataset.tool);
      const n0 = texts().length;
      await page.keyboard.press("Escape");
      await page.click("#add-text");
      check("the Text button picks the Text tool", (await tool()) === "text");
      const r = await page.locator("#surface").boundingBox();
      const [x0, y0] = [r.x + r.width - 330, r.y + 40]; // top right: empty in this note
      await page.mouse.click(x0, y0);
      await page.keyboard.type("from a click");
      await page.keyboard.press("Escape");
      await settle();
      const clicked = texts().find((m) => m.get("text").toString() === "from a click");
      check("a click with the Text tool places a box ready to type", texts().length === n0 + 1 && clicked?.get("w") === 240, JSON.stringify(clicked?.toJSON()));
      check("…then Select is back", (await tool()) === "select");
      const s = parseFloat(await page.textContent("#zoom")) / 100;
      await page.keyboard.press("t");
      await page.mouse.move(x0, y0 + 80);
      await page.mouse.down();
      await page.mouse.move(x0 + 150, y0 + 120, { steps: 4 });
      await page.mouse.move(x0 + 300, y0 + 140, { steps: 4 });
      await page.mouse.up();
      await page.keyboard.type("from a drag");
      await page.keyboard.press("Escape");
      await settle();
      const dragged = texts().find((m) => m.get("text").toString() === "from a drag");
      check("a drag sets the new box's width", Math.abs((dragged?.get("w") ?? 0) - 300 / s) < 2 && dragged.get("x") < clicked.get("x") + 2, JSON.stringify(dragged?.toJSON()));
      const keys = [];
      for (const k of ["d", "e", "t", "s", "d", "v"]) {
        await page.keyboard.press(k);
        keys.push(await tool());
      }
      check("S/V, D, E, T switch tools", keys.join() === "draw,erase,text,select,draw,select", keys.join());
      await page.keyboard.press("d");
      await page.keyboard.press("Escape");
      check("Esc returns to Select", (await tool()) === "select");
    }

    // Offline: the card; back online: the image.
    await page.context().setOffline(true);
    await pasteText("https://example.test/cat.png#offline");
    await settle();
    check("offline, a link shows its URL", (await last().locator(".link-card").count()) === 1);
    await page.context().setOffline(false);
    await page.waitForFunction(() => [...document.querySelectorAll(".item.link")].at(-1).querySelector("img")?.naturalWidth > 0);
    check("back online, it loads", true);

    await page.keyboard.press("Control+d");
    await settle();
    check("a duplicated link keeps its URL", links().filter((m) => m.get("url") === "https://example.test/cat.png#offline").length === 2);

    await page.keyboard.press("Escape");
    await page.unrouteAll();
    for (let i = problems.length - 1; i >= problems0; i--) {
      if (problems[i].includes("Failed to load resource")) problems.splice(i, 1);
    }
    const li = page.locator("#notes li.note >> nth=0");
    await li.hover();
    await li.locator(".delete").click();
    await li.locator(".delete").click();
    await settle();
  }

  // ---- Markdown in a text box (plan 0018), in a new note. ----
  {
    await page.click("#new-note");
    await settle();
    const cur = () => notes.get([...notes.keys()].at(-1));
    const texts = () => itemsOf(cur()).filter((m) => m.get("kind") === "text");
    const valueOf = () => texts()[0]?.get("text").toString();
    const box = () => page.locator(".item:has(.text-body)").first();
    await page.mouse.dblclick(sb.x + 200, sb.y + 120);
    await page.keyboard.type("# Plan");
    await page.keyboard.press("Enter");
    await page.keyboard.type("Some **bold** and *soft* words");
    await page.keyboard.press("Enter");
    await page.keyboard.type("- one");
    await page.keyboard.press("Enter");
    await page.keyboard.type("two");
    await page.keyboard.press("Enter");
    await page.keyboard.press("Tab");
    await page.keyboard.type("nested");
    await page.keyboard.press("Enter");
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Enter"); // empty item: ends the list
    await page.keyboard.type("- [ ] task");
    await settle();
    check(
      "Markdown is stored as typed; Enter continues and ends lists, Tab nests",
      valueOf() === "# Plan\nSome **bold** and *soft* words\n- one\n- two\n    - nested\n- [ ] task",
      JSON.stringify(valueOf()),
    );
    const live = await box().evaluate((el) => ({
      h1: el.querySelector(".cm-line.md-h1")?.textContent,
      strong: el.querySelector(".md-strong")?.textContent,
    }));
    check("live preview: away from the caret the markup is hidden", live.h1 === "Plan" && live.strong === "bold", JSON.stringify(live));
    await page.keyboard.press("Control+Home");
    await page.keyboard.press("ArrowDown"); // the caret on the "Some **bold**…" line
    await settle();
    const here = await box().evaluate((el) => ({
      strong: el.querySelector(".md-strong")?.textContent,
      h1: el.querySelector(".cm-line.md-h1")?.textContent,
    }));
    check("…and shown on the caret's line", here.strong === "**bold**" && here.h1 === "Plan", JSON.stringify(here));
    await page.keyboard.press("Control+End");
    await settle();
    const editingH = (await box().boundingBox()).height;
    await page.keyboard.press("Escape");
    await settle();
    const still = await box().evaluate((el) => ({
      editor: !!el.querySelector(".cm-editor"),
      h1: el.querySelector(".md-line.md-h1")?.textContent,
      em: [...el.querySelectorAll(".md-em")].map((s) => s.textContent).join(""),
      task: el.querySelector(".md-task")?.textContent,
    }));
    const staticH = (await box().boundingBox()).height;
    check("leaving the box shows the same styling statically", !still.editor && still.h1 === "# Plan" && still.em === "*soft*" && still.task === "[ ]", JSON.stringify(still));
    check("…at the same size (nothing jumps)", Math.abs(editingH - staticH) < 1, `${editingH} vs ${staticH}`);

    // A checklist box ticks with one click, even unselected; undo unticks.
    await page.mouse.click(sb.x + 40, sb.y + 40);
    await page.locator(".md-task").click();
    await settle();
    check("clicking [ ] ticks the task", valueOf().endsWith("- [x] task"), JSON.stringify(valueOf()));
    await page.click("#undo");
    await settle();
    check("…and undo unticks it", valueOf().endsWith("- [ ] task"));

    // B/I/U on highlighted words: inline Markdown; again: removed.
    await box().click({ position: { x: 4, y: 4 } });
    await box().click({ position: { x: 4, y: 4 } });
    await page.keyboard.press("Control+End");
    await page.keyboard.type(" later");
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("Shift+ArrowLeft");
    await page.keyboard.press("Control+b");
    await settle();
    check("Ctrl+B on highlighted words wraps them in **", valueOf().endsWith("task **later**") && !texts()[0].get("b"), JSON.stringify(valueOf()));
    await page.keyboard.press("Control+b");
    await settle();
    check("…and again unwraps them", valueOf().endsWith("task later"));
    await page.keyboard.press("Control+u");
    await settle();
    check("Ctrl+U on words uses <u>", valueOf().endsWith("task <u>later</u>"), JSON.stringify(valueOf()));
    await page.keyboard.press("Escape");
    await settle();
    check("underline shows", (await box().locator(".md-u").allTextContents()).join("") === "<u>later</u>");
    // Typing undoes as one step after leaving the box.
    await page.keyboard.press("Control+z");
    await settle();
    check("undo takes back the inline underline", valueOf().endsWith("task later"), JSON.stringify(valueOf()));

    // Colour, size and font on highlighted words (plan 0030): one span, only those words.
    await box().click({ position: { x: 4, y: 4 } });
    await box().click({ position: { x: 4, y: 4 } });
    await page.keyboard.press("Control+End");
    for (let k = 0; k < 5; k++) await page.keyboard.press("Shift+ArrowLeft");
    await page.click('#tools .swatch[data-color="#e5484d"]');
    await settle();
    check(
      "a swatch colours just the highlighted words",
      valueOf().endsWith('task <span style="color:#e5484d">later</span>') && !texts()[0].get("color"),
      JSON.stringify(valueOf()),
    );
    await page.selectOption("#size-preset", "24");
    await page.selectOption("#font", "hand");
    await settle();
    check(
      "…size (relative to the box) and font join the same span",
      valueOf().endsWith(`task <span style="color:#e5484d;font-family:'Caveat';font-size:1.5em">later</span>`) && !texts()[0].get("size"),
      JSON.stringify(valueOf()),
    );
    check("…its markup stays hidden while the words are highlighted", !(await box().locator(".cm-content").textContent()).includes("<span"));
    await page.keyboard.press("Control+End");
    await settle();
    check("…and shows with a plain caret on the line, like other markup", (await box().locator(".cm-content").textContent()).includes("<span"));
    await page.keyboard.press("Escape");
    await settle();
    const words = await box()
      .locator(".md-span")
      .evaluate((el) => ({ text: el.textContent, color: getComputedStyle(el).color, size: getComputedStyle(el).fontSize, font: getComputedStyle(el).fontFamily }));
    check(
      "…and the finished box shows them, markup hidden",
      words.text === "later" && words.color === "rgb(229, 72, 77)" && words.size === "24px" && words.font.includes("Mara Caveat"),
      JSON.stringify(words),
    );
    // The box's own values take the style off: here the whole line, so the run is touched.
    await box().click({ position: { x: 4, y: 4 } });
    await box().click({ position: { x: 4, y: 4 } });
    await page.keyboard.press("Control+End");
    await page.keyboard.press("Shift+Home");
    await page.click('#tools .swatch[data-color="fg"]');
    await page.selectOption("#size-preset", "16");
    await page.selectOption("#font", "sans");
    await settle();
    check("the box's own colour, size and font remove the span", valueOf().endsWith("task later"), JSON.stringify(valueOf()));
    await page.keyboard.press("Control+z");
    await settle();
    check("…and undo puts it back", valueOf().includes("font-family:'Caveat'"), JSON.stringify(valueOf()));
    // Nothing highlighted: the whole box, as before.
    await page.keyboard.press("Control+End");
    await page.click('#tools .swatch[data-color="#3e63dd"]');
    await settle();
    check("with nothing highlighted a swatch colours the whole box", texts()[0].get("color") === "#3e63dd", String(texts()[0].get("color")));
    await page.click('#tools .swatch[data-color="fg"]');
    await page.keyboard.press("Escape");
    await settle();

    // Blocks: code and tables keep their text, styled as blocks.
    await page.mouse.dblclick(sb.x + 600, sb.y + 120);
    await page.keyboard.type("```");
    await page.keyboard.press("Enter");
    await page.keyboard.type("let x = 1");
    await page.keyboard.press("Enter");
    await page.keyboard.type("```");
    await page.keyboard.press("Enter");
    await page.keyboard.type("| a | b |");
    await page.keyboard.press("Enter");
    await page.keyboard.type("| - | - |");
    await page.keyboard.press("Enter");
    await page.keyboard.type("| 1 | 2 |");
    await page.keyboard.press("Escape");
    await settle();
    const blocks = await page.locator(".item:has(.text-body) >> nth=1").evaluate((el) => ({
      pre: el.querySelectorAll(".md-line.md-pre").length,
      table: el.querySelectorAll(".md-line.md-table").length,
    }));
    check("code blocks and tables are styled", blocks.pre === 3 && blocks.table === 3, JSON.stringify(blocks));

    const li = page.locator("#notes li.note >> nth=0");
    await li.hover();
    await li.locator(".delete").click();
    await li.locator(".delete").click();
    await settle();
  }

  // ---- Export and grid snapping (plan 0019) ----
  {
    await page.keyboard.press("Control+n");
    await settle();
    await page.fill("#title", "Export me");
    const note = () => notes.get([...notes.keys()].at(-1));
    const box = async (x, y, text) => {
      await page.mouse.dblclick(sb.x + x, sb.y + y);
      await page.keyboard.type(text);
      await page.keyboard.press("Escape");
      await settle();
    };
    // Two rows; in each, the right box is a few units off its left neighbour's top.
    await box(100, 100, "A");
    await box(400, 106, "B");
    await box(100, 300, "C");
    await box(400, 290, "D");
    await page.click("#more-button");
    await page.click("#export-md");
    await settle();
    const md = exported.at(-1);
    check("export Markdown: named after the note", md?.name === "Export me.md", md?.name);
    check(
      "export Markdown: title, then rows top to bottom, each left to right",
      md?.data.toString() === "# Export me\n\nA\n\nB\n\nC\n\nD\n",
      JSON.stringify(md?.data.toString()),
    );

    await page.click("#more-button");
    await page.click("#export-png");
    check("export PNG: Backdrop isn't offered without a canvas picture", !(await page.isVisible("#export-panel [data-bg=backdrop]")));
    await page.keyboard.press("Escape");
    const png = await exportWith("colour");
    const pw = png?.data.readUInt32BE(16);
    const ph = png?.data.readUInt32BE(20);
    const expect = await page.evaluate(() => {
      const r = [...document.querySelectorAll(".item")].map((e) => [e.offsetLeft, e.offsetTop, e.offsetLeft + e.offsetWidth, e.offsetTop + e.offsetHeight]);
      return [Math.max(...r.map((b) => b[2])) - Math.min(...r.map((b) => b[0])), Math.max(...r.map((b) => b[3])) - Math.min(...r.map((b) => b[1]))];
    });
    check(
      "export PNG: a PNG of everything plus a margin, at twice the size",
      png?.name === "Export me.png" && png.data.subarray(1, 4).toString() === "PNG" && Math.abs(pw - 2 * (expect[0] + 80)) <= 2 && Math.abs(ph - 2 * (expect[1] + 80)) <= 2,
      `${png?.name} ${pw}×${ph} vs ${expect}`,
    );

    const bgRgb = await page.evaluate(() => {
      const c = document.createElement("canvas").getContext("2d");
      c.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--bg").trim();
      c.fillRect(0, 0, 1, 1);
      return [...c.getImageData(0, 0, 1, 1).data];
    });
    const corner = await pngPixel(png.data);
    check("export PNG: Colour puts the theme's background behind the note", corner.every((v, i) => Math.abs(v - bgRgb[i]) <= 2), `${corner} vs ${bgRgb}`);
    const clear = await exportWith("none");
    const clearCorner = await pngPixel(clear.data);
    check("export PNG: Transparent leaves the background empty", clearCorner[3] === 0, String(clearCorner));
    await exportWith("colour"); // leave the remembered choice as it was

    // Grid snapping: off by default; the menu turns it on. No standing grid is drawn.
    check("grid: off by default", (await page.getAttribute("#grid-toggle", "aria-checked")) === "false");
    await page.click("#more-button");
    await page.click("#grid-toggle");
    check("grid: the menu turns it on", (await page.getAttribute("#grid-toggle", "aria-checked")) === "true");
    const a = () => itemsOf(note()).find((m) => m.get("text").toString() === "A");
    const ab = await (await page.$(".item:has-text('A') >> nth=0")).boundingBox();
    await page.mouse.move(ab.x + 10, ab.y + 10);
    await page.mouse.down();
    await page.mouse.move(ab.x + 40, ab.y + 30, { steps: 4 });
    await page.mouse.move(ab.x + 47, ab.y + 33, { steps: 2 });
    const shown = async () => page.$$eval(".snap-line", (ls) => ls.filter((l) => !l.hidden).length);
    check("grid: a snapped drag shows guide lines", (await shown()) === 2, String(await shown()));
    await page.mouse.up();
    await settle();
    check("grid: …which go away on release", (await shown()) === 0);
    check("grid: a moved box lands on the grid", a().get("x") % 20 === 0 && a().get("y") % 20 === 0, `${a().get("x")}, ${a().get("y")}`);
    const ab2 = await (await page.$(".item:has-text('A') >> nth=0")).boundingBox();
    await page.keyboard.down("Alt");
    await page.mouse.move(ab2.x + 10, ab2.y + 10);
    await page.mouse.down();
    await page.mouse.move(ab2.x + 20, ab2.y + 15, { steps: 2 });
    await page.mouse.move(ab2.x + 23, ab2.y + 17, { steps: 2 });
    await page.mouse.up();
    await page.keyboard.up("Alt");
    await settle();
    check("grid: Alt places freely", a().get("x") % 20 !== 0 || a().get("y") % 20 !== 0, `${a().get("x")}, ${a().get("y")}`);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.up("ArrowRight");
    await settle();
    check("grid: an arrow key steps to the next grid line", a().get("x") % 20 === 0, String(a().get("x")));
    await page.click("#more-button");
    await page.click("#grid-toggle");
    check("grid: …and the menu turns it off", (await page.getAttribute("#grid-toggle", "aria-checked")) === "false");

    const li = page.locator("#notes li.note:has-text('Export me')");
    await li.hover();
    await li.locator(".delete").click();
    await li.locator(".delete").click();
    await settle();
  }

  // Appearance (plan 0022): presets, one colour, the backdrop; kept over a reload.
  {
    const cssVar = (n) => page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), n);
    const sideVar = (n) => page.evaluate((n) => getComputedStyle(document.getElementById("sidebar")).getPropertyValue(n).trim(), n);
    const bg0 = await cssVar("--bg");
    await page.click("#more-button");
    await page.click("#appearance-button");
    check("appearance: the menu opens the panel", await page.isVisible("#appearance-panel"));
    check("appearance: System is the default", (await page.textContent("#theme-presets button[aria-pressed=true]")) === "System");
    await page.click("#theme-presets button:has-text('Sepia')");
    check("appearance: a preset sets the colours", (await cssVar("--bg")) === "#f5efe3", await cssVar("--bg"));
    await page.click("#theme-presets button:has-text('Dark')");
    check("appearance: Dark picks the dark set whatever the system says", (await cssVar("--bg")) === "#1c1c1b" && (await page.getAttribute("html", "data-theme")) === "dark");
    check("appearance: Colours and Backdrop start collapsed", (await page.$$eval("#appearance-panel details[open]", (d) => d.length)) === 0);
    // One colour through the colour popover: it opens from the swatch, and Use applies it.
    await page.click("#appearance-panel summary:has-text('Colours')");
    await page.click(".theme-row:has-text('Accent') .theme-swatch");
    check("appearance: a swatch opens the colour popover", await page.isVisible("#color-panel"));
    await page.fill("#cp-hex", "#ff8800");
    await page.click("#cp-use");
    check("appearance: the chosen colour is used", (await cssVar("--accent")) === "#ff8800");
    check("appearance: …and the panel stays open", await page.isVisible("#appearance-panel"));
    check("appearance: no preset matches a changed theme", !(await page.$("#theme-presets button[aria-pressed=true]")));
    // Backdrop: one picture, seen through the ticked parts.
    await page.click("#appearance-panel summary:has-text('Backdrop')");
    check("appearance: backdrop controls wait for a picture", !(await page.isVisible("#backdrop-controls")));
    await page.setInputFiles("#backdrop-input", { name: "blue.png", mimeType: "image/png", buffer: png });
    await page.waitForSelector("#backdrop-controls:not([hidden])");
    const before = (sel) => page.evaluate((sel) => getComputedStyle(document.querySelector(sel), "::before").backgroundImage, sel);
    check("appearance: a new backdrop shows on the sidebar, from the picture store", /^url\("blob:/.test(await before("#sidebar")) && (await page.$("#sidebar[data-backdrop]")) !== null, (await before("#sidebar")).slice(0, 40));
    check("appearance: the limits are shown", (await page.textContent("#appearance-panel details:has(#backdrop-list) .hint")).includes("3840 px"));
    check("appearance: the theme names the picture by id, not its bytes", !(await page.evaluate(() => localStorage.getItem("mara.theme"))).includes("data:image"));
    check("appearance: …and not on unticked parts", !(await page.$("#tools[data-backdrop]")) && (await before("#tools")) === "none");
    await page.click("#backdrop-parts button:has-text('Toolbar')");
    check("appearance: ticking Toolbar shows it there", (await page.$("#tools[data-backdrop]")) !== null);
    await page.fill("#backdrop-opacity", "0.6");
    check("appearance: opacity sets the layer's opacity", (await sideVar("--bd-opacity")) === "0.6");
    await page.click("#backdrop-fit button:has-text('Tile')");
    check("appearance: Tile repeats the picture", (await sideVar("--bd-repeat")) === "repeat");
    await page.click("#backdrop-fit button:has-text('Fill')");
    // A second picture: it starts on the first part no picture shows (the top bar), and
    // ticking Toolbar for it takes the toolbar from picture 1.
    await page.evaluate(async () => {
      const c = document.createElement("canvas");
      c.width = c.height = 40;
      const g = c.getContext("2d");
      g.fillStyle = "#c03";
      g.fillRect(0, 0, 40, 40);
      const blob = await new Promise((r) => c.toBlob(r, "image/png"));
      const dt = new DataTransfer();
      dt.items.add(new File([blob], "red.png", { type: "image/png" }));
      const input = document.getElementById("backdrop-input");
      input.files = dt.files;
      input.dispatchEvent(new Event("change"));
    });
    await page.waitForFunction(() => document.querySelectorAll(".backdrop-thumb").length === 2);
    check("appearance: a second picture starts on a free part", (await page.$("#main > header[data-backdrop]")) !== null && (await before("#main > header")) !== (await before("#sidebar")));
    check("appearance: …and is the one being edited", (await page.getAttribute(".backdrop-thumb >> nth=1", "aria-pressed")) === "true");
    await page.click("#backdrop-parts button:has-text('Toolbar')");
    check("appearance: ticking a part takes it from the other picture", (await before("#tools")) === (await before("#main > header")) && (await before("#sidebar")) !== (await before("#tools")));
    await page.click("#backdrop-remove");
    check("appearance: removing a picture frees its parts", (await page.$$eval(".backdrop-thumb", (t) => t.length)) === 1 && !(await page.$("#main > header[data-backdrop]")) && !(await page.$("#tools[data-backdrop]")));
    await page.click("#backdrop-parts button:has-text('Toolbar')");
    // Adjust by hand: a drag moves it, the wheel resizes it, Escape finishes.
    await page.click("#backdrop-adjust-button");
    check("appearance: Adjust shows the picture over the window", await page.isVisible("#backdrop-adjust"));
    const [x0, w0] = [parseFloat(await sideVar("--bd-x")), parseFloat(await sideVar("--bd-w"))];
    await page.mouse.move(500, 400);
    await page.mouse.down();
    await page.mouse.move(560, 420, { steps: 3 });
    await page.mouse.up();
    check("appearance: dragging moves the picture", Math.abs(parseFloat(await sideVar("--bd-x")) - x0 - 60) < 1, `${x0} → ${await sideVar("--bd-x")}`);
    await page.mouse.wheel(0, -200);
    check("appearance: the wheel makes it bigger", parseFloat(await sideVar("--bd-w")) > w0, `${w0} → ${await sideVar("--bd-w")}`);
    await page.keyboard.press("Escape");
    check("appearance: Escape finishes adjusting", !(await page.isVisible("#backdrop-adjust")));
    const x1 = parseFloat(await sideVar("--bd-x"));
    await page.reload();
    await page.waitForSelector("#notes li");
    // The picture is placed once it has decoded, just after start.
    await page.waitForFunction(() => getComputedStyle(document.getElementById("sidebar")).getPropertyValue("--bd-w").trim() !== "");
    check(
      "appearance: theme and backdrop survive a reload",
      (await cssVar("--accent")) === "#ff8800" && (await cssVar("--bg")) === "#1c1c1b" && (await page.$("#tools[data-backdrop]")) !== null && Math.abs(parseFloat(await sideVar("--bd-x")) - x1) < 1,
      `${await cssVar("--accent")} ${await cssVar("--bg")} ${x1} → ${await sideVar("--bd-x")}`,
    );
    // Export with the backdrop: the canvas picture (blue) shows behind the note.
    await page.click("#more-button");
    await page.click("#appearance-button");
    await page.click("#appearance-panel summary:has-text('Backdrop')");
    await page.click("#backdrop-parts button:has-text('Canvas')");
    await page.fill("#backdrop-opacity", "1");
    await page.dispatchEvent("#backdrop-opacity", "input");
    await page.waitForFunction(() => getComputedStyle(document.getElementById("surface")).getPropertyValue("--bd-w").trim() !== "");
    await page.click("#appearance-panel summary:has-text('Backdrop')"); // as the next steps expect it
    await page.keyboard.press("Escape");
    const withPic = await exportWith("backdrop");
    const picCorner = withPic && (await pngPixel(withPic.data));
    check("export PNG: Backdrop draws the canvas picture behind the note", !!picCorner && picCorner[2] > 150 && picCorner[2] > picCorner[0] + 60, String(picCorner));
    await exportWith("colour");
    // A large picture is kept at 3840 px on its long side; pictures saved as data URLs by
    // v0.3.9 move into the store at start.
    const stored = await page.evaluate(async () => {
      const big = new OffscreenCanvas(6000, 3000);
      big.getContext("2d").fillRect(0, 0, 10, 10);
      const file = new File([await big.convertToBlob({ type: "image/png" })], "big.png", { type: "image/png" });
      const dt = new DataTransfer();
      dt.items.add(file);
      const input = document.getElementById("backdrop-input");
      input.files = dt.files;
      input.dispatchEvent(new Event("change"));
      for (let i = 0; i < 100 && document.querySelectorAll(".backdrop-thumb").length < 2; i++) await new Promise((r) => setTimeout(r, 50));
      const id = JSON.parse(localStorage.getItem("mara.theme")).backdrops.at(-1).picture;
      const db = await new Promise((r) => (indexedDB.open("mara-pictures").onsuccess = (e) => r(e.target.result)));
      const blob = await new Promise((r) => (db.transaction("pictures").objectStore("pictures").get(id).onsuccess = (e) => r(e.target.result)));
      const bmp = await createImageBitmap(blob);
      return [bmp.width, bmp.height];
    });
    check("appearance: a large picture is kept at 3840 px", stored[0] === 3840 && stored[1] === 1920, String(stored));
    await page.evaluate(async () => {
      const c = new OffscreenCanvas(4, 4);
      const g = c.getContext("2d");
      g.fillStyle = "#00ff00";
      g.fillRect(0, 0, 4, 4);
      const url = await new Promise((r) => {
        const f = new FileReader();
        f.onload = () => r(f.result);
        c.convertToBlob({ type: "image/png" }).then((b) => f.readAsDataURL(b));
      });
      const t = JSON.parse(localStorage.getItem("mara.theme"));
      t.backdrops = [{ image: url, parts: ["sidebar"], fit: "cover", opacity: 0.5, x: 0, y: 0, scale: 1 }];
      localStorage.setItem("mara.theme", JSON.stringify(t));
    });
    await page.reload();
    await page.waitForSelector("#notes li");
    await page.waitForFunction(() => getComputedStyle(document.getElementById("sidebar"), "::before").backgroundImage.includes("blob:"));
    const migrated = JSON.parse(await page.evaluate(() => localStorage.getItem("mara.theme"))).backdrops;
    check("appearance: an old data-URL picture moves into the store", migrated.length === 1 && /^[0-9a-f-]{36}$/.test(migrated[0].picture) && !migrated[0].image, JSON.stringify(migrated).slice(0, 120));
    await page.click("#more-button");
    await page.click("#appearance-button");
    await page.click("#appearance-panel summary:has-text('Colours')");
    await page.click(".theme-row:has-text('Accent') .theme-reset");
    check("appearance: Reset gives the colour back to the base", (await cssVar("--accent")) === "#7b93f0");
    await page.click("#appearance-panel summary:has-text('Backdrop')");
    await page.click("#backdrop-remove");
    check("appearance: Remove takes the backdrop away", !(await page.$("[data-backdrop]:not(#backdrop-adjust)")) && (await before("#sidebar")) === "none");
    await page.click("#theme-presets button:has-text('System')");
    check("appearance: System restores the start", (await cssVar("--bg")) === bg0 && !(await page.getAttribute("html", "data-theme")));
    await page.keyboard.press("Escape");
    check("appearance: Escape closes the panel", !(await page.isVisible("#appearance-panel")));
  }

  // Leave one note for the phone section.
  for (let i = 0; i < 2; i++) {
    const li = page.locator("#notes li.note:has-text('Untitled') >> nth=0");
    await li.hover();
    await li.locator(".delete").click();
    await li.locator(".delete").click();
    await settle();
  }
  await page.waitForFunction(() => document.querySelectorAll("#notes li").length === 1);
}

// ---- Phone: narrow screen, real multi-finger touch (Chromium DevTools protocol). ----
const phone = await openPage({ viewport: { width: 400, height: 800 }, hasTouch: true, isMobile: true });
await phone.goto("http://localhost:4317/");
await phone.waitForSelector(".item");
const cdp = await phone.context().newCDPSession(phone);
const touch = (type, points) =>
  cdp.send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
const isSidebarHidden = () => phone.evaluate(() => document.body.classList.contains("no-sidebar"));

check("phone: note list starts closed", await isSidebarHidden());
{
  // A long title must not push the header buttons (Fit, Page; Sync in mara-sync) off screen.
  const { edges, width } = await phone.evaluate(() => ({
    edges: [...document.querySelectorAll("header button")].map((b) => b.getBoundingClientRect().right),
    width: innerWidth,
  }));
  check("phone: header buttons stay on screen", edges.length > 0 && edges.every((r) => r <= width), `${edges} > ${width}`);
}
await phone.tap("#toggle-sidebar");
check("phone: menu button opens the note list", !(await isSidebarHidden()));
await phone.touchscreen.tap(380, 600); // canvas, outside the list
await settle();
check("phone: tapping outside closes the note list", await isSidebarHidden());

// A note made on the desktop opens fitted to the phone's screen.
{
  const all = await Promise.all((await phone.$$(".item")).map((h) => h.boundingBox()));
  check(
    "phone: opening a note fits all its items on screen",
    all.length === 2 && all.every((b) => b.x >= 0 && b.y >= 0 && b.x + b.width <= 400 && b.y + b.height <= 800),
    JSON.stringify(all),
  );
}

// Two fingers starting on an item twist it.
{
  const b = await (await phone.$(".item:not(.image)")).boundingBox();
  // First finger on the item; the second starts below it and swings a quarter turn
  // (clockwise on screen) to its left, staying on the 400 px screen.
  const ax = b.x + 20;
  const ay = b.y + b.height / 2;
  const at = (a) => [ax + 100 * Math.cos(a), ay + 100 * Math.sin(a)];
  await touch("touchStart", [[ax, ay]]);
  await touch("touchStart", [[ax, ay], at(Math.PI / 2)]);
  for (let i = 1; i <= 9; i++) await touch("touchMove", [[ax, ay], at(Math.PI / 2 + (i / 9) * (Math.PI / 2))]);
  await touch("touchEnd", []);
}
await settle();
check("phone: two-finger twist on an item rotates it (90°)", textItem().get("r") === 90, String(textItem().get("r")));
check("phone: twisting doesn't move the item", (await phone.getAttribute(".item:not(.image)", "style")).includes("rotate(90deg)"));
check("phone: …or resize it (pinch dead zone)", !textItem().has("size"), String(textItem().get("size")));

// Two fingers on an item that move apart scale it (plan 0019): one undo step.
const pinchOn = async (selector, k) => {
  const b = await (await phone.$(selector)).boundingBox();
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const dir = cx < 200 ? 1 : -1; // the second finger goes where the screen has room
  await touch("touchStart", [[cx, cy]]);
  await touch("touchStart", [[cx, cy], [cx + dir * 50, cy]]);
  for (let i = 1; i <= 8; i++) await touch("touchMove", [[cx, cy], [cx + dir * 50 * (1 + ((k - 1) * i) / 8), cy]]);
  await touch("touchEnd", []);
  await settle();
};
{
  const img = () => itemsOf(firstNote()).find((m) => m.get("kind") === "image");
  const [w0, h0] = [img().get("w"), img().get("h")];
  await pinchOn(".item.image", 1.5);
  const [w1, h1] = [img().get("w"), img().get("h")];
  check(
    "phone: pinching an image scales it, keeping its proportions",
    Math.abs(w1 / w0 - 1.5) < 0.05 && Math.abs(w1 / h1 - w0 / h0) < 0.02,
    `${w0}×${h0} → ${w1}×${h1}`,
  );
  await phone.click("#undo");
  await settle();
  check("phone: …and one undo restores it", img().get("w") === w0 && img().get("h") === h0, `${img().get("w")}×${img().get("h")}`);

  const tw0 = textItem().get("w");
  await pinchOn(".item:not(.image)", 2);
  check(
    "phone: pinching a text box scales its font size and width together",
    textItem().get("size") === 32 && Math.abs(textItem().get("w") / tw0 - 2) < 0.05,
    `size ${textItem().get("size")}, w ${tw0} → ${textItem().get("w")}`,
  );
  await phone.click("#undo");
  await settle();
  check("phone: …and undo restores it", !textItem().has("size") && textItem().get("w") === tw0);
}

// Two fingers starting on a drawing twist it (plan 0015).
{
  const strokes = firstNote().getArray("strokes");
  const p0 = JSON.stringify(strokes.get(0)?.points);
  const [ax, ay] = await phone.evaluate(() => {
    const p = document.querySelector("#ink path:not(#ink-live)");
    const pt = p.getPointAtLength(p.getTotalLength() / 2);
    const m = p.getScreenCTM();
    return [pt.x * m.a + m.e, pt.y * m.d + m.f];
  });
  const at = (a) => [ax + 100 * Math.cos(a), ay + 100 * Math.sin(a)];
  await touch("touchStart", [[ax, ay]]);
  await touch("touchStart", [[ax, ay], at(Math.PI / 2)]);
  for (let i = 1; i <= 9; i++) await touch("touchMove", [[ax, ay], at(Math.PI / 2 + (i / 9) * (Math.PI / 2))]);
  await touch("touchEnd", []);
  await settle();
  const p1 = strokes.get(0)?.points ?? [];
  check(
    "phone: two-finger twist on a drawing turns it",
    strokes.length === 1 && JSON.stringify(p1) !== p0 && p1.length === JSON.parse(p0).length,
    `${p0} → ${JSON.stringify(p1)}`,
  );
  await phone.click("#undo");
  await settle();
  check("phone: …and undo turns it back", JSON.stringify(strokes.get(0)?.points) === p0);

  // Pinching a drawing (a group) scales its points and line width (plan 0019).
  const w0 = strokes.get(0).width;
  const dir = ax < 200 ? 1 : -1;
  await touch("touchStart", [[ax, ay]]);
  await touch("touchStart", [[ax, ay], [ax + dir * 50, ay]]);
  for (let i = 1; i <= 8; i++) await touch("touchMove", [[ax, ay], [ax + dir * (50 + 50 * (i / 8)), ay]]);
  await touch("touchEnd", []);
  await settle();
  check("phone: pinching a drawing scales it and its line width", Math.abs(strokes.get(0).width / w0 - 2) < 0.1, `${w0} → ${strokes.get(0).width}`);
  await phone.click("#undo");
  await settle();
  check("phone: …and undo restores it", JSON.stringify(strokes.get(0)?.points) === p0 && strokes.get(0).width === w0);
}

// Selecting by touch (plan 0031): hold, tap more, copy, paste into another note.
{
  const press = async (sel, ms) => {
    const b = await (await phone.$(sel)).boundingBox();
    const p = [b.x + b.width / 2, b.y + b.height / 2];
    await touch("touchStart", [p]);
    await phone.waitForTimeout(ms);
    await touch("touchEnd", []);
    await settle();
  };
  const count = () => phone.textContent("#select-count");
  const total = itemsOf(firstNote()).length;
  check("phone: no selection bar at first", await phone.isHidden("#select-bar"));
  await press(".item.image", 600);
  check("phone: holding an item starts selecting", (await count()) === "1 selected" && (await phone.isVisible("#select-copy")));
  await press(".item:not(.image)", 40);
  check("phone: a tap adds another", (await count()) === "2 selected", await count());
  check("phone: …without opening its text", !(await phone.$(".item.editing")));
  await press(".item:not(.image)", 40);
  check("phone: a tap takes it out again", (await count()) === "1 selected", await count());
  await press(".item:not(.image)", 40);
  await phone.tap("#select-copy");
  check("phone: after Copy the bar offers Paste", (await phone.isVisible("#select-paste")) && (await phone.isHidden("#select-copy")));
  const from = [...notes.keys()][0];
  await phone.tap("#toggle-sidebar");
  await phone.tap("#new-note");
  await phone.waitForFunction(() => document.querySelectorAll(".item").length === 0);
  await phone.evaluate(() => document.body.classList.add("no-sidebar"));
  await phone.tap("#select-paste");
  await phone.waitForFunction(() => document.querySelectorAll(".item").length === 2);
  const newId = [...notes.keys()].at(-1);
  await settle();
  check("phone: …and pastes into another note", newId !== from && itemsOf(notes.get(newId)).length === 2 && (await phone.isHidden("#select-bar")));
  await phone.evaluate((id) => document.querySelector(`#notes li[data-id="${id}"]`).click(), from);
  await phone.waitForFunction((n) => document.querySelectorAll(".item").length === n, total);
  notes.delete(newId);
  await press(".item.image", 600);
  await phone.tap("#select-duplicate");
  await settle();
  check("phone: Duplicate copies the selection", itemsOf(firstNote()).length === total + 1);
  await phone.tap("#undo");
  await settle();
  check("phone: …as one undo step", itemsOf(firstNote()).length === total);
}

// Two fingers on empty canvas pan (no zoom when their distance stays the same).
const viewOf = async () => {
  const m = /translate\(([-\d.]+)px, ([-\d.]+)px\) scale\(([\d.]+)\)/.exec(await phone.getAttribute("#world", "style"));
  return m ? { x: +m[1], y: +m[2], s: +m[3] } : { x: 40, y: 40, s: 1 };
};
const v0 = await viewOf();
await touch("touchStart", [[150, 650]]);
await touch("touchStart", [[150, 650], [250, 650]]);
for (let i = 1; i <= 5; i++) await touch("touchMove", [[150 + 10 * i, 650 - 20 * i], [250 + 10 * i, 650 - 20 * i]]);
await touch("touchEnd", []);
await settle();
const v1 = await viewOf();
check(
  "phone: two fingers pan the canvas",
  Math.abs(v1.x - v0.x - 50) < 2 && Math.abs(v1.y - v0.y + 100) < 2 && Math.abs(v1.s - v0.s) < 0.01,
  JSON.stringify({ v0, v1 }),
);


check("no page errors", problems.length === 0, problems.join(" | "));
await browser.close();
await new Promise((r) => server.httpServer.close(r));
console.log(failures ? `\n${failures} FAILED` : "\nall passed");
process.exit(failures ? 1 : 0);
