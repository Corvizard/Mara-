// mara-sync only (loaded behind VITE_MARA_SYNC; never in the mara bundle). Marker for
// the boundary check: mara-sync-ui
//
// A "Sync" button in the header opens a small panel: connect to a server, see status,
// sync now, disconnect. Edits from other devices arrive as events and are applied live.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppHooks } from "../main";
import "./panel.css";

interface Status {
  configured: boolean;
  url: string;
  user: string;
  encrypted: boolean;
  last_sync: number | null;
  last_error: string | null;
  syncing: boolean;
}

let hooks: AppHooks;
let status: Status | null = null;
const button = document.createElement("button");
const panel = document.createElement("div");

export function initSync(h: AppHooks): void {
  hooks = h;
  button.type = "button";
  button.id = "sync-button";
  button.addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    render();
  });
  panel.id = "sync-panel";
  panel.hidden = true;
  document.querySelector("header")!.append(button);
  document.getElementById("main")!.append(panel);

  void listen<{ note: string; updates: number[][] }>("mara-remote-update", (e) => {
    const note = hooks.current();
    if (note?.id !== e.payload.note) return;
    for (const u of e.payload.updates) note.applyRemote(new Uint8Array(u));
  });
  void listen("mara-notes-changed", () => void hooks.refreshNotes());
  void listen<string>("mara-note-deleted", (e) => void hooks.noteDeleted(e.payload));
  void listen("mara-sync-status", () => void refresh());
  window.addEventListener("focus", () => void invoke("sync_now"));
  void refresh();
}

async function refresh(): Promise<void> {
  status = await invoke<Status>("sync_status");
  render();
}

function timeAgo(secs: number): string {
  const d = Math.max(0, Math.round(Date.now() / 1000 - secs));
  if (d < 10) return "just now";
  if (d < 60) return `${d} s ago`;
  if (d < 3600) return `${Math.round(d / 60)} min ago`;
  return new Date(secs * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

/** Plain http:// is fine on this machine or a home network; anywhere else the password-
 *  derived login key could be captured, so warn first. */
function insecure(url: string): boolean {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return false;
  }
  if (u.protocol !== "http:") return false;
  const h = u.hostname;
  const local =
    h === "localhost" ||
    h.endsWith(".local") ||
    /^127\./.test(h) ||
    /^10\./.test(h) ||
    /^192\.168\./.test(h) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(h);
  return !local;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

function render(): void {
  const s = status;
  const state = !s?.configured ? "off" : s.last_error ? "error" : s.syncing ? "busy" : "ok";
  button.className = `sync-${state}`;
  button.textContent = state === "off" ? "Sync" : state === "error" ? "Sync ⚠" : "Synced";
  button.title = s?.last_error ?? (s?.last_sync ? `Last synced ${timeAgo(s.last_sync)}` : "Sync");
  if (panel.hidden || !s) return;

  if (!s.configured) {
    const url = el("input", { placeholder: "https://notes.example.com", type: "url", required: true });
    const user = el("input", { placeholder: "username", autocomplete: "username", required: true });
    const pass = el("input", { type: "password", placeholder: "password", autocomplete: "current-password", required: true });
    const encrypt = el("input", { type: "checkbox", checked: true });
    const msg = el("p", { className: "sync-msg" });
    const connect = el("button", { type: "submit", textContent: "Connect" });
    let warned = false;
    const form = el(
      "form",
      {},
      el("label", {}, "Server", url),
      el("label", {}, "Username", user),
      el("label", {}, "Password", pass),
      el(
        "label",
        { className: "sync-encrypt", title: "The server stores only encrypted data it can't read. Applies when the account is new; an existing account keeps its setting." },
        encrypt,
        " Encrypt my notes (recommended)",
      ),
      connect,
      msg,
    );
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (insecure(url.value) && !warned) {
        warned = true;
        msg.textContent = "This address isn't encrypted (http://). Your login could be read on the way. Use https://, or press Connect again to continue anyway.";
        return;
      }
      connect.disabled = true;
      msg.textContent = "Connecting…";
      try {
        status = await invoke<Status>("sync_connect", {
          url: url.value,
          user: user.value,
          password: pass.value,
          encrypt: encrypt.checked,
        });
        render();
      } catch (err) {
        msg.textContent = String(err);
        connect.disabled = false;
      }
    });
    panel.replaceChildren(el("h3", { textContent: "Sync your notes" }), form);
    return;
  }

  const line = s.last_error
    ? `Problem: ${s.last_error}`
    : s.syncing
      ? "Syncing…"
      : s.last_sync
        ? `Synced ${timeAgo(s.last_sync)}`
        : "Waiting for first sync…";
  const now = el("button", { type: "button", textContent: "Sync now" });
  now.addEventListener("click", () => void invoke("sync_now"));
  const off = el("button", { type: "button", textContent: "Disconnect" });
  off.addEventListener("click", async () => {
    status = await invoke<Status>("sync_disconnect");
    render();
  });
  panel.replaceChildren(
    el("h3", { textContent: "Sync" }),
    el("p", { textContent: `${s.user} @ ${s.url}` }),
    el("p", {
      className: "sync-mode",
      textContent: s.encrypted ? "🔒 Encrypted: the server can't read your notes" : "Not encrypted: the server can read your notes",
    }),
    el("p", { className: s.last_error ? "sync-msg" : "", textContent: line }),
    el("div", { className: "sync-actions" }, now, off),
  );
}
