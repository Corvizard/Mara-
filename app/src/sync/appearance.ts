// "Same look on all my devices" (plan 0025, Mara Sync only): the look is shared through a
// hidden note (app/src-tauri/src/appearance.rs) that syncs like any note. Per device and off
// by default. While on, changes made here are shared and changes from other devices are
// used here. Pictures travel as the note's blobs; locally they stay in the picture store.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getPicture, putPicture } from "../pictures";
import { adoptTheme, onThemeChanged, themeData } from "../theme";

const KEY = "mara.appearanceSync";
let on = localStorage.getItem(KEY) === "on";
/** The shared theme last sent or used here, to skip echoes and unchanged pulls. */
let last = "";
/** Which shared picture (hex blob ID) each local picture is, both ways. */
const blobOf = new Map<string, string>();
const localOf = new Map<string, string>();
let busy: Promise<void> = Promise.resolve();
let row: HTMLElement;

type Shared = ReturnType<typeof themeData> & { backdrops: { blob?: string; picture?: string }[] };

/** Run one push or pull at a time, in order. */
const queue = (f: () => Promise<void>): Promise<void> => (busy = busy.then(f, f).catch(() => {}));

/** The look as shared: pictures named by blob ID (sent first if new). */
async function sharedNow(): Promise<{ json: string; blobs: string[] }> {
  const t = themeData();
  const blobs: string[] = [];
  const backdrops = [];
  for (const { picture, ...b } of t.backdrops) {
    let hex = blobOf.get(picture);
    if (!hex) {
      const blob = await getPicture(picture);
      if (!blob) continue;
      hex = await invoke<string>("appearance_add_picture", new Uint8Array(await blob.arrayBuffer()));
      blobOf.set(picture, hex);
      localOf.set(hex, picture);
    }
    blobs.push(hex);
    backdrops.push({ ...b, blob: hex });
  }
  return { json: JSON.stringify({ ...t, backdrops }), blobs };
}

const push = (): Promise<void> =>
  queue(async () => {
    const { json, blobs } = await sharedNow();
    if (json === last) return;
    await invoke("appearance_put", { theme: json, pictures: blobs });
    last = json;
  });

/** Use the shared look here, if it changed. Pictures that haven't arrived yet: try again
 *  at the next sync. */
const pull = (): Promise<void> =>
  queue(async () => {
    const got = await invoke<{ theme: string } | null>("appearance_get");
    if (!got || got.theme === last) return;
    const shared = JSON.parse(got.theme) as Shared;
    const backdrops = [];
    for (const { blob, ...b } of shared.backdrops ?? []) {
      if (!blob) continue;
      let picture = localOf.get(blob);
      if (!picture) {
        const bytes = await invoke<ArrayBuffer>("appearance_picture", { blob });
        picture = await putPicture(new Blob([bytes]));
        localOf.set(blob, picture);
        blobOf.set(picture, blob);
      }
      backdrops.push({ ...b, picture });
    }
    await adoptTheme({ ...shared, backdrops });
    last = got.theme;
  });

function render(choice = false): void {
  const box = Object.assign(document.createElement("input"), { type: "checkbox", checked: on });
  const label = document.createElement("label");
  label.className = "appearance-sync-toggle";
  label.append(box, " Same look on all my devices");
  const hint = document.createElement("p");
  hint.className = "hint";
  hint.textContent = "Shares colours and pictures with your other devices through Mara Sync.";
  box.addEventListener("change", () => void toggle(box.checked));
  row.replaceChildren(label, hint);
  if (!choice) return;
  // Turning it on where this device's look and the shared one differ: which wins.
  const mine = document.createElement("button");
  mine.type = "button";
  mine.textContent = "Use this device's look everywhere";
  const theirs = document.createElement("button");
  theirs.type = "button";
  theirs.textContent = "Use the shared look here";
  const done = (f: () => Promise<void>): void => {
    mine.disabled = theirs.disabled = true;
    void f().then(() => render());
  };
  mine.addEventListener("click", () =>
    done(() => {
      last = "";
      return push();
    }),
  );
  theirs.addEventListener("click", () => done(pull));
  const ask = document.createElement("div");
  ask.className = "row wrap";
  ask.append(mine, theirs);
  row.append(ask);
}

async function toggle(want: boolean): Promise<void> {
  on = want;
  localStorage.setItem(KEY, on ? "on" : "off");
  if (!on) return render();
  const got = await invoke<{ theme: string } | null>("appearance_get").catch(() => null);
  if (!got) return void push().then(() => render());
  const { json } = await sharedNow();
  if (json === got.theme) {
    last = json;
    return render();
  }
  render(true);
}

export function initAppearanceSync(): void {
  row = document.getElementById("appearance-sync")!;
  render();
  onThemeChanged(() => {
    if (on) void push();
  });
  void listen("mara-notes-changed", () => {
    if (on) void pull();
  });
  if (on) {
    // Learn which shared picture each local one is (Rust dedups by content: nothing is
    // sent twice), so the first pull doesn't fetch copies of pictures already here.
    void queue(async () => {
      last = (await sharedNow()).json;
    }).then(pull);
  }
}
