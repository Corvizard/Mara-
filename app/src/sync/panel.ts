// mara-sync only (loaded behind VITE_MARA_SYNC; never in the mara bundle). Marker for
// the boundary check: mara-sync-ui
//
// A "Sync" button in the header opens a small panel: connect to a server, see status,
// sync now, disconnect. Edits from other devices arrive as events and are applied live.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { dismissable } from "../dom";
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
/** Set while a form or a recovery code is shown: status updates then leave the panel
 *  alone, so they never wipe what the user is typing or reading. */
let subview = false;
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
  panel.className = "panel";
  panel.hidden = true;
  // Before the "⋯" menu, which stays the header's last button.
  document.querySelector("header")!.insertBefore(button, document.getElementById("more-button"));
  document.getElementById("main")!.append(panel);
  dismissable(panel, "#sync-panel, #sync-button", () => (panel.hidden = true));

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
  if (panel.hidden || !s || subview) return;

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
    const forgot = el("button", { type: "button", className: "sync-link", textContent: "Forgot password?" });
    forgot.addEventListener("click", () => showRecover(url.value, user.value));
    panel.replaceChildren(el("h3", { textContent: "Sync your notes" }), form, forgot);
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
  now.addEventListener("click", () => void invoke("sync_now", { ask: true }));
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
    el("div", { className: "sync-actions" }, ...accountButtons(s)),
  );
}

function accountButtons(s: Status): HTMLButtonElement[] {
  const pw = el("button", { type: "button", textContent: "Change password" });
  pw.addEventListener("click", showChangePassword);
  if (!s.encrypted) return [pw];
  const rc = el("button", { type: "button", textContent: "Recovery code" });
  rc.addEventListener("click", showNewRecoveryCode);
  return [pw, rc];
}

/** Leave a sub-view and show the normal panel again. */
function back(): void {
  subview = false;
  void refresh();
}

function backButton(text = "Cancel"): HTMLButtonElement {
  const b = el("button", { type: "button", textContent: text });
  b.addEventListener("click", back);
  return b;
}

function showChangePassword(): void {
  subview = true;
  const old = el("input", { type: "password", autocomplete: "current-password", required: true });
  const pass = el("input", { type: "password", autocomplete: "new-password", required: true });
  const again = el("input", { type: "password", autocomplete: "new-password", required: true });
  const msg = el("p", { className: "sync-msg" });
  const save = el("button", { type: "submit", textContent: "Change password" });
  const form = el(
    "form",
    {},
    el("label", {}, "Current password", old),
    el("label", {}, "New password", pass),
    el("label", {}, "New password again", again),
    el("div", { className: "sync-actions" }, save, backButton()),
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (pass.value !== again.value) {
      msg.textContent = "The new passwords don't match.";
      return;
    }
    save.disabled = true;
    msg.textContent = "Changing…";
    try {
      await invoke("sync_change_password", { oldPassword: old.value, newPassword: pass.value });
      panel.replaceChildren(
        el("h3", { textContent: "Password changed" }),
        el("p", { textContent: "On your other devices, sync will stop until you Disconnect there and connect again with the new password." }),
        el("div", { className: "sync-actions" }, backButton("Done")),
      );
    } catch (err) {
      msg.textContent = String(err);
      save.disabled = false;
    }
  });
  panel.replaceChildren(el("h3", { textContent: "Change password" }), form);
}

function showNewRecoveryCode(): void {
  subview = true;
  const msg = el("p", { className: "sync-msg" });
  const make = el("button", { type: "button", textContent: "Make a new code" });
  make.addEventListener("click", async () => {
    make.disabled = true;
    msg.textContent = "Making…";
    try {
      const code = await invoke<string>("sync_new_recovery_code");
      panel.replaceChildren(
        el("h3", { textContent: "Your recovery code" }),
        // Two lines of four groups, so a line never breaks inside a group.
        el("p", { className: "sync-code", textContent: code.replace(/^((?:[^-]+-){3}[^-]+)-/, "$1\n") }),
        el("p", { textContent: "Write it down and keep it somewhere safe. It won't be shown again, and any earlier code no longer works." }),
        el("div", { className: "sync-actions" }, backButton("I wrote it down")),
      );
    } catch (err) {
      msg.textContent = String(err);
      make.disabled = false;
    }
  });
  panel.replaceChildren(
    el("h3", { textContent: "Recovery code" }),
    el("p", { textContent: "If you forget your password, a recovery code lets you set a new one without losing your notes. Nobody else can reset it: the server can't read your notes." }),
    el("p", { textContent: "Making a new code replaces any earlier one." }),
    el("div", { className: "sync-actions" }, make, backButton()),
    msg,
  );
}

function showRecover(urlValue: string, userValue: string): void {
  subview = true;
  const url = el("input", { placeholder: "https://notes.example.com", type: "url", required: true, value: urlValue });
  const user = el("input", { placeholder: "username", autocomplete: "username", required: true, value: userValue });
  const code = el("input", { placeholder: "XXXX-XXXX-…", autocomplete: "off", spellcheck: false, required: true });
  const pass = el("input", { type: "password", autocomplete: "new-password", required: true });
  const msg = el("p", { className: "sync-msg" });
  const reset = el("button", { type: "submit", textContent: "Set new password" });
  const form = el(
    "form",
    {},
    el("label", {}, "Server", url),
    el("label", {}, "Username", user),
    el("label", {}, "Recovery code", code),
    el("label", {}, "New password", pass),
    el("div", { className: "sync-actions" }, reset, backButton()),
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    reset.disabled = true;
    msg.textContent = "Checking…";
    try {
      status = await invoke<Status>("sync_recover", {
        url: url.value,
        user: user.value,
        code: code.value,
        newPassword: pass.value,
      });
      back();
    } catch (err) {
      msg.textContent = String(err);
      reset.disabled = false;
    }
  });
  panel.replaceChildren(
    el("h3", { textContent: "Reset with recovery code" }),
    el("p", { textContent: "For encrypted accounts. If your account isn't encrypted, ask whoever runs the server to reset your password." }),
    form,
  );
}
