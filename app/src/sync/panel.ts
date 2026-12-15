// mara-sync only (loaded behind VITE_MARA_SYNC; never in the mara bundle). Marker for
// the boundary check: mara-sync-ui
//
// A "Sync" button in the header opens a small panel with two ways to sync (plan 0020):
// nearby devices (paired by code, same network, no server) and a server (connect, status,
// sync now, disconnect). Edits from other devices arrive as events and are applied live.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { dismissable, toast } from "../dom";
import { initAppearanceSync } from "./appearance";
import { initSyncSettings, logShown } from "./settings";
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
  /** Not connected; a sign-up to `url` as `user` waits for the owner's approval. */
  waiting: boolean;
}

interface SignupMode {
  mode: "open" | "request" | "invite";
  email: boolean;
}

/** Where a new account stands after a sign-up step (`sync_sign_up`, `sync_verify_email`). */
interface SignUpResult {
  state: "active" | "pending" | "verify";
  status: Status | null;
}

/** What a sign-up needs to go on (check approval, enter the emailed code, connect). */
interface NewAccount {
  url: string;
  user: string;
  password: string;
  encrypt: boolean;
}

// Errors from logging in to an account that isn't active yet (mara-sync `client::PENDING`
// and `client::UNVERIFIED`): the panel then shows the matching sign-up step.
const PENDING = "your account is waiting for the server owner's approval";
const UNVERIFIED = "enter the code we emailed you to finish creating your account";

interface Device {
  key: string;
  name: string;
  online: boolean;
  last_sync: number | null;
  error: string | null;
}

interface Nearby {
  allowed: boolean;
  name: string;
  code: string | null;
  code_left: number;
  devices: Device[];
  address: string | null;
  error: string | null;
}

let hooks: AppHooks;
let status: Status | null = null;
let nearby: Nearby | null = null;
/** Set while a pairing code is shown; ticks its countdown. */
let pairingShown = false;
let ticker = 0;
/** Set while a form or a recovery code is shown: status updates then leave the panel
 *  alone, so they never wipe what the user is typing or reading. */
let subview = false;
/** A waiting sign-up was approved in the background: offer the next steps (the recovery
 *  code of an encrypted account) when the panel is next open. */
let approvedUnseen = false;
const button = document.createElement("button");
const panel = document.createElement("div");

export function initSync(h: AppHooks): void {
  hooks = h;
  button.type = "button";
  button.id = "sync-button";
  button.addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    if (!panel.hidden && approvedUnseen) {
      approvedUnseen = false;
      return ready();
    }
    render();
  });
  panel.id = "sync-panel";
  panel.className = "panel";
  panel.hidden = true;
  // Before the "⋯" menu, which stays the header's last button.
  document.querySelector("header")!.insertBefore(button, document.getElementById("more-button"));
  document.getElementById("main")!.append(panel);
  dismissable(panel, "#sync-panel, #sync-button", () => (panel.hidden = true));

  const listening = Promise.all([
    listen<{ note: string; updates: number[][] }>("mara-remote-update", (e) => {
      const note = hooks.current();
      if (note?.id !== e.payload.note) return;
      for (const u of e.payload.updates) note.applyRemote(new Uint8Array(u));
    }),
    listen("mara-notes-changed", () => void hooks.refreshNotes()),
    listen<string>("mara-note-deleted", (e) => void hooks.noteDeleted(e.payload)),
  ]);
  // Notes that arrived before these listeners existed (a nearby exchange at start) were
  // announced to no one: list again once. The first server pass waits for this sync_now.
  void listening.then(() => hooks.refreshNotes()).finally(() => void invoke("sync_now"));
  void listen("mara-sync-status", () => void refresh());
  void listen("mara-nearby-status", () => void refreshNearby());
  window.addEventListener("focus", () => void invoke("sync_now"));
  void refresh();
  void initSyncSettings(render);
  initAppearanceSync();
}

async function refresh(): Promise<void> {
  const wasWaiting = status?.waiting;
  status = await invoke<Status>("sync_status");
  if (wasWaiting && status.configured) {
    approvedUnseen = true;
    toast(`Your account ${status.user} was approved: syncing now`);
    if (!panel.hidden && !subview) {
      approvedUnseen = false;
      return ready();
    }
  }
  if (!nearby) {
    nearby = await invoke<Nearby>("nearby_status").catch(() => null);
  }
  render();
}

async function refreshNearby(): Promise<void> {
  nearby = await invoke<Nearby>("nearby_status").catch(() => null);
  // Paired (the code is used up), or it ran out.
  if (pairingShown && !nearby?.code) back();
  else render();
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
  const paired = (nearby?.devices.length ?? 0) > 0;
  const state = !s?.configured ? (paired ? "ok" : "off") : s.last_error ? "error" : s.syncing ? "busy" : "ok";
  button.className = `sync-${state}`;
  button.textContent = state === "off" ? "Sync" : state === "error" ? "Sync ⚠" : "Synced";
  button.title = s?.waiting ? "Waiting for your account to be approved" : (s?.last_error ?? (s?.last_sync ? `Last synced ${timeAgo(s.last_sync)}` : "Sync"));
  if (panel.hidden || !s || subview) return;
  panel.replaceChildren(...nearbySection(), ...serverSection(s), ...logSection());
}

/* ---------------------------------------------------------------- log --- */

interface LogEntry {
  at: number;
  since: number;
  passes: number;
  with: string;
  created: number;
  changed: number;
  deleted: number;
  received: number;
  sent: number;
  error?: string;
}

/** The sync log (plan 0028), when turned on in the "⋯" menu: the latest passes, newest
 *  first. Filled in once the entries arrive. */
function logSection(): HTMLElement[] {
  if (!logShown()) return [];
  const list = el("ul", { className: "sync-log" });
  const clear = el("button", { type: "button", className: "sync-link", textContent: "Clear" });
  clear.addEventListener("click", () => void invoke("sync_log_clear").then(render));
  void invoke<LogEntry[]>("sync_log").then((entries) => {
    list.replaceChildren(
      ...(entries.length ? entries.map(logRow) : [el("li", { className: "sync-hint", textContent: "Nothing yet." })]),
    );
  });
  return [el("h3", { className: "sync-log-head" }, "Sync log", clear), list];
}

function logRow(e: LogEntry): HTMLElement {
  const moved = [
    e.created && `${e.created} new`,
    e.changed && `${e.changed} updated`,
    e.deleted && `${e.deleted} deleted`,
    e.sent && `${e.sent} ${e.sent === 1 ? "edit" : "edits"} sent`,
  ].filter(Boolean);
  const what = e.error ?? (moved.length ? moved.join(", ") : "up to date");
  const times = e.passes > 1 ? ` (${e.passes}× since ${timeAgo(e.since)})` : "";
  return el(
    "li",
    { className: e.error ? "sync-log-error" : "", title: e.error ?? "" },
    el("span", { className: "sync-when", textContent: timeAgo(e.at) }),
    el("span", { className: "sync-name", textContent: e.with === "server" ? "Server" : e.with }),
    el("span", { className: "sync-log-what", textContent: what + times }),
  );
}

/* ------------------------------------------------------------- nearby --- */

function nearbySection(): HTMLElement[] {
  const n = nearby;
  if (!n) return [];
  const rows = n.devices.map((d) => {
    // Being away is normal; anything else (refused, removed) needs the user, so say what.
    const away = d.error?.startsWith("not reachable") ?? false;
    const line = d.error && !d.online ? (away ? "Not reachable" : "Problem") : d.last_sync ? `Synced ${timeAgo(d.last_sync)}` : "Waiting…";
    const remove = el("button", { type: "button", className: "sync-remove", textContent: "×", title: `Remove ${d.name}` });
    remove.addEventListener("click", () => confirmRemove(d));
    return el(
      "li",
      { title: d.error ?? "" },
      el("span", { className: d.online ? "sync-dot sync-on" : "sync-dot" }),
      el("span", { className: "sync-name", textContent: d.name }),
      el("span", { className: "sync-when", textContent: line }),
      remove,
      d.error && !d.online && !away ? el("span", { className: "sync-msg", textContent: d.error }) : "",
    );
  });
  const pair = el("button", { type: "button", textContent: "Pair a device" });
  pair.addEventListener("click", () => void showPairing());
  const join = el("button", { type: "button", textContent: "Enter a code" });
  join.addEventListener("click", showJoin);
  const me = el("button", { type: "button", className: "sync-link", textContent: `This device: ${n.name}`, title: "Rename this device" });
  me.addEventListener("click", showRename);
  const out: HTMLElement[] = [el("h3", { textContent: "Nearby devices" })];
  out.push(
    rows.length
      ? el("ul", { className: "sync-devices" }, ...rows)
      : el("p", { className: "sync-hint", textContent: "Pair your devices to sync them directly on the same network, no server needed." }),
  );
  if (!n.allowed) out.push(el("p", { className: "sync-msg", textContent: "Mara Sync may not use your home network yet: you'll be asked when you pair." }));
  out.push(el("div", { className: "sync-actions" }, pair, join), me);
  return out;
}

async function showPairing(): Promise<void> {
  subview = true;
  try {
    nearby = await invoke<Nearby>("nearby_pair_start");
  } catch (err) {
    subview = false;
    render();
    panel.append(el("p", { className: "sync-msg", textContent: String(err) }));
    return;
  }
  pairingShown = true;
  const until = Date.now() + nearby.code_left * 1000;
  const left = el("p", { className: "sync-hint" });
  const tick = () => {
    const secs = Math.max(0, Math.round((until - Date.now()) / 1000));
    left.textContent = `Works once, for ${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}.`;
    if (secs === 0) back();
  };
  tick();
  ticker = window.setInterval(tick, 1000);
  const cancel = backButton();
  cancel.addEventListener("click", () => void invoke("nearby_pair_stop"));
  panel.replaceChildren(
    el("h3", { textContent: "Pair a device" }),
    el("p", { textContent: "On the other device, open Sync, choose Enter a code, and type:" }),
    el("p", { className: "sync-code sync-pair-code", textContent: nearby.code ?? "" }),
    left,
  );
  if (nearby.address) panel.append(el("p", { className: "sync-hint", textContent: `If it doesn't find this device, enter this address there too: ${nearby.address}` }));
  panel.append(el("div", { className: "sync-actions" }, cancel));
}

function showJoin(): void {
  subview = true;
  const code = el("input", { className: "sync-code-input", placeholder: "K7QM", autocomplete: "off", spellcheck: false, required: true, maxLength: 9 });
  const address = el("input", { placeholder: "found automatically", autocomplete: "off", spellcheck: false });
  const msg = el("p", { className: "sync-msg" });
  const go = el("button", { type: "submit", textContent: "Pair" });
  const more = el("details", {}, el("summary", { textContent: "Not found?" }), el("label", {}, "Other device's address", address));
  const form = el("form", {}, el("label", {}, "Code shown on the other device", code), more, el("div", { className: "sync-actions" }, go, backButton()), msg);
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    go.disabled = true;
    msg.textContent = "Looking for the device…";
    try {
      nearby = await invoke<Nearby>("nearby_join", { code: code.value, address: address.value || null });
      back();
    } catch (err) {
      msg.textContent = String(err);
      if (/found/.test(String(err))) more.open = true;
      go.disabled = false;
    }
  });
  panel.replaceChildren(el("h3", { textContent: "Enter a code" }), form);
  code.focus();
}

function showRename(): void {
  subview = true;
  const name = el("input", { value: nearby?.name ?? "", required: true, maxLength: 64 });
  const save = el("button", { type: "submit", textContent: "Save" });
  const form = el("form", {}, el("label", {}, "This device's name, as your other devices show it", name), el("div", { className: "sync-actions" }, save, backButton()));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    nearby = await invoke<Nearby>("nearby_rename", { name: name.value });
    back();
  });
  panel.replaceChildren(el("h3", { textContent: "Rename this device" }), form);
  name.select();
}

function confirmRemove(d: Device): void {
  subview = true;
  const remove = el("button", { type: "button", textContent: "Remove" });
  remove.addEventListener("click", async () => {
    nearby = await invoke<Nearby>("nearby_remove", { key: d.key });
    back();
  });
  panel.replaceChildren(
    el("h3", { textContent: `Remove ${d.name}?` }),
    el("p", { textContent: "Your devices stop syncing with it; its notes stay on it. To sync it again, pair it again." }),
    el("div", { className: "sync-actions" }, remove, backButton()),
  );
}

/* ------------------------------------------------------------- server --- */

function serverSection(s: Status): HTMLElement[] {
  if (!s.configured && s.waiting) return waitingSection(s);
  if (!s.configured) {
    const connect = el("button", { type: "button", textContent: "Connect to a server" });
    connect.addEventListener("click", showConnect);
    const create = el("button", { type: "button", textContent: "Create an account" });
    create.addEventListener("click", () => showCreate());
    const code = el("button", { type: "button", textContent: "I have an account code" });
    code.addEventListener("click", () => showSignUp());
    return [
      el("h3", { className: "sync-server", textContent: "Server" }),
      el("p", { className: "sync-hint", textContent: "Or sync from anywhere through a Mara server." }),
      ...(s.last_error ? [el("p", { className: "sync-msg", textContent: s.last_error })] : []),
      el("div", { className: "sync-actions" }, connect, create, code),
    ];
  }
  const line = s.last_error
    ? `Problem: ${s.last_error}`
    : s.syncing
      ? "Syncing…"
      : s.last_sync
        ? `Synced ${timeAgo(s.last_sync)}`
        : "Waiting for first sync…";
  const now = el("button", { type: "button", textContent: "Sync now" });
  now.addEventListener("click", async () => {
    // At most one server sync per 15 s (sync.rs MANUAL_GAP): a press sooner is queued.
    const wait = await invoke<number | null>("sync_now", { ask: true });
    if (wait) toast(`Synced moments ago: syncing again in ${wait} s`);
  });
  const off = el("button", { type: "button", textContent: "Disconnect" });
  off.addEventListener("click", async () => {
    status = await invoke<Status>("sync_disconnect");
    render();
  });
  return [
    el("h3", { className: "sync-server", textContent: "Server" }),
    el("p", { textContent: `${s.user} @ ${s.url}` }),
    el("p", {
      className: "sync-mode",
      textContent: s.encrypted ? "🔒 Encrypted: the server can't read your notes" : "Not encrypted: the server can read your notes",
    }),
    el("p", { className: s.last_error ? "sync-msg" : "", textContent: line }),
    el("div", { className: "sync-actions" }, now, off),
    el("div", { className: "sync-actions" }, ...accountButtons(s)),
  ];
}

function showConnect(): void {
  subview = true;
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
      back();
    } catch (err) {
      const acct = { url: url.value, user: user.value, password: pass.value, encrypt: encrypt.checked };
      // The app now remembers the request and checks it (plan 0024).
      if (String(err) === PENDING) return void refresh().then(back);
      if (String(err) === UNVERIFIED) return showVerifyEmail(acct);
      msg.textContent = String(err);
      connect.disabled = false;
    }
  });
  const forgot = el("button", { type: "button", className: "sync-link", textContent: "Forgot password?" });
  forgot.addEventListener("click", () => showRecover(url.value, user.value));
  panel.replaceChildren(el("h3", { textContent: "Connect to a server" }), form, forgot, el("div", { className: "sync-actions" }, backButton()));
}

/** Create the account a server's owner named, with the code they gave (plan 0021): the
 *  password is chosen here and never leaves this device. */
function showSignUp(urlValue = ""): void {
  subview = true;
  const url = el("input", { placeholder: "https://notes.example.com", type: "url", required: true, value: urlValue });
  const user = el("input", { placeholder: "username", autocomplete: "username", required: true });
  const code = el("input", { placeholder: "XXXX-XXXX-XXXX", autocomplete: "one-time-code", required: true });
  const pass = el("input", { type: "password", placeholder: "new password", autocomplete: "new-password", required: true, minLength: 8 });
  const again = el("input", { type: "password", placeholder: "again", autocomplete: "new-password", required: true });
  const encrypt = el("input", { type: "checkbox", checked: true });
  const msg = el("p", { className: "sync-msg" });
  const create = el("button", { type: "submit", textContent: "Create account" });
  let warned = false;
  const form = el(
    "form",
    {},
    el("p", { className: "sync-hint", textContent: "The server's owner gives you its address, your username and a one-time code. You choose the password: only a key derived from it is sent." }),
    el("label", {}, "Server", url),
    el("label", {}, "Username", user),
    el("label", {}, "Code", code),
    el("label", {}, "New password", pass),
    el("label", {}, "Again", again),
    el(
      "label",
      { className: "sync-encrypt", title: "The server stores only encrypted data it can't read. Can't be changed later." },
      encrypt,
      " Encrypt my notes (recommended)",
    ),
    create,
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (pass.value !== again.value) {
      msg.textContent = "The passwords don't match.";
      return;
    }
    if (insecure(url.value) && !warned) {
      warned = true;
      msg.textContent = "This address isn't encrypted (http://). Your login could be read on the way. Use https://, or press Create account again to continue anyway.";
      return;
    }
    create.disabled = true;
    msg.textContent = "Creating your account…";
    try {
      const acct = { url: url.value, user: user.value, password: pass.value, encrypt: encrypt.checked };
      signedUp(await invoke<SignUpResult>("sync_sign_up", { ...acct, code: code.value, email: null }), acct);
    } catch (err) {
      msg.textContent = String(err);
      create.disabled = false;
    }
  });
  panel.replaceChildren(el("h3", { textContent: "Create your account" }), form, el("div", { className: "sync-actions" }, backButton()));
}

/** Create an account without a code (plan 0021): first ask the server how it takes new
 *  accounts, then show the form that fits (approval, email address, or "ask for a code"). */
function showCreate(urlValue = ""): void {
  subview = true;
  const url = el("input", { placeholder: "https://notes.example.com", type: "url", required: true, value: urlValue });
  const msg = el("p", { className: "sync-msg" });
  const next = el("button", { type: "submit", textContent: "Next" });
  let warned = false;
  const form = el(
    "form",
    {},
    el("p", { className: "sync-hint", textContent: "Enter the address of the Mara server you want to join." }),
    el("label", {}, "Server", url),
    next,
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (insecure(url.value) && !warned) {
      warned = true;
      msg.textContent = "This address isn't encrypted (http://). Your login could be read on the way. Use https://, or press Next again to continue anyway.";
      return;
    }
    next.disabled = true;
    msg.textContent = "Asking the server…";
    try {
      const mode = await invoke<SignupMode | null>("sync_signup_mode", { url: url.value });
      if (mode && mode.mode !== "invite") return showCreateForm(url.value, mode);
      const toCode = el("button", { type: "button", textContent: "I have an account code" });
      toCode.addEventListener("click", () => showSignUp(url.value));
      panel.replaceChildren(
        el("h3", { textContent: "Ask for a code" }),
        el("p", {
          textContent: mode
            ? "This server only takes new accounts with a code from its owner. Ask them for one, then enter it here."
            : "This server can't create accounts from the app. Ask its owner for an account code, or to update the server.",
        }),
        el("div", { className: "sync-actions" }, toCode, backButton()),
      );
    } catch (err) {
      msg.textContent = String(err);
      next.disabled = false;
    }
  });
  panel.replaceChildren(el("h3", { textContent: "Create an account" }), form, el("div", { className: "sync-actions" }, backButton()));
}

function showCreateForm(urlValue: string, mode: SignupMode): void {
  const user = el("input", { placeholder: "username", autocomplete: "username", required: true });
  const email = el("input", { type: "email", placeholder: "you@example.com", autocomplete: "email", required: true });
  const pass = el("input", { type: "password", placeholder: "new password", autocomplete: "new-password", required: true, minLength: 8 });
  const again = el("input", { type: "password", placeholder: "again", autocomplete: "new-password", required: true });
  const encrypt = el("input", { type: "checkbox", checked: true });
  const msg = el("p", { className: "sync-msg" });
  const create = el("button", { type: "submit", textContent: mode.mode === "request" ? "Ask for an account" : "Create account" });
  const hints = [
    mode.mode === "request" ? "The server's owner approves new accounts before you can sync." : "",
    mode.email ? "We'll email you a code to confirm your address." : "",
    "You choose the password: only a key derived from it is sent.",
  ].filter(Boolean);
  const form = el(
    "form",
    {},
    el("p", { className: "sync-hint", textContent: hints.join(" ") }),
    el("label", {}, "Username", user),
    ...(mode.email ? [el("label", {}, "Email", email)] : []),
    el("label", {}, "New password", pass),
    el("label", {}, "Again", again),
    el(
      "label",
      { className: "sync-encrypt", title: "The server stores only encrypted data it can't read. Can't be changed later." },
      encrypt,
      " Encrypt my notes (recommended)",
    ),
    create,
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (pass.value !== again.value) {
      msg.textContent = "The passwords don't match.";
      return;
    }
    create.disabled = true;
    msg.textContent = "Creating your account…";
    try {
      const acct = { url: urlValue, user: user.value, password: pass.value, encrypt: encrypt.checked };
      const r = await invoke<SignUpResult>("sync_sign_up", { ...acct, code: null, email: mode.email ? email.value : null });
      signedUp(r, acct);
    } catch (err) {
      msg.textContent = String(err);
      create.disabled = false;
    }
  });
  panel.replaceChildren(
    el("h3", { textContent: "Create an account" }),
    el("p", { textContent: urlValue }),
    form,
    el("div", { className: "sync-actions" }, backButton()),
  );
}

/** Show the next step after a sign-up step. */
function signedUp(r: SignUpResult, acct: NewAccount): void {
  if (r.state === "verify") return showVerifyEmail(acct);
  if (r.state === "pending") {
    status = r.status;
    return back();
  }
  status = r.status;
  ready();
}

/** The account works and this device is connected: encrypted accounts are offered their
 *  recovery code right away, the one moment the user is sure to see it. */
function ready(): void {
  if (status?.encrypted) showNewRecoveryCode(true);
  else back();
}

function showVerifyEmail(acct: NewAccount): void {
  subview = true;
  const code = el("input", { placeholder: "code", autocomplete: "one-time-code", inputMode: "numeric", required: true });
  const msg = el("p", { className: "sync-msg" });
  const confirm = el("button", { type: "submit", textContent: "Confirm" });
  const resend = el("button", { type: "button", textContent: "Send a new code" });
  resend.addEventListener("click", async () => {
    resend.disabled = true;
    try {
      await invoke("sync_new_email_code", { url: acct.url, user: acct.user, password: acct.password });
      msg.textContent = "A new code is on its way.";
    } catch (err) {
      msg.textContent = String(err);
    }
    resend.disabled = false;
  });
  const form = el(
    "form",
    {},
    el("p", { textContent: `We emailed a code to the address you gave for ${acct.user}. It works for 15 minutes.` }),
    el("label", {}, "Code", code),
    el("div", { className: "sync-actions" }, confirm, resend),
    msg,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    confirm.disabled = true;
    msg.textContent = "Checking…";
    try {
      signedUp(await invoke<SignUpResult>("sync_verify_email", { ...acct, code: code.value }), acct);
    } catch (err) {
      msg.textContent = String(err);
      confirm.disabled = false;
    }
  });
  panel.replaceChildren(el("h3", { textContent: "Check your email" }), form, el("div", { className: "sync-actions" }, backButton()));
}

/** Not connected, a sign-up waiting for approval (plan 0024): saved by the app, which
 *  checks it every minute while open and connects once it's approved. */
function waitingSection(s: Status): HTMLElement[] {
  const check = el("button", { type: "button", textContent: "Check now" });
  check.addEventListener("click", () => {
    check.disabled = true;
    check.textContent = "Checking…";
    void invoke("sync_check_request");
  });
  const cancel = el("button", { type: "button", textContent: "Cancel request" });
  cancel.addEventListener("click", async () => {
    status = await invoke<Status>("sync_cancel_request");
    render();
  });
  let host = s.url;
  try {
    host = new URL(s.url).host;
  } catch {
    // shown as typed
  }
  return [
    el("h3", { className: "sync-server", textContent: "Waiting for approval" }),
    el("p", { textContent: `Your account ${s.user} on ${host} waits for the server's owner to approve it.` }),
    el("p", { className: "sync-hint", textContent: "Mara checks every minute while it's open and starts syncing once it's approved." }),
    ...(s.last_error ? [el("p", { className: "sync-msg", textContent: s.last_error })] : []),
    el("div", { className: "sync-actions" }, check, cancel),
  ];
}

function accountButtons(s: Status): HTMLButtonElement[] {
  const pw = el("button", { type: "button", textContent: "Change password" });
  pw.addEventListener("click", showChangePassword);
  if (!s.encrypted) return [pw];
  const rc = el("button", { type: "button", textContent: "Recovery code" });
  rc.addEventListener("click", () => showNewRecoveryCode());
  return [pw, rc];
}

/** Leave a sub-view and show the normal panel again. */
function back(): void {
  subview = false;
  pairingShown = false;
  window.clearInterval(ticker);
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

/** `fresh`: right after creating the account (its first code; "Later" instead of "Cancel"). */
function showNewRecoveryCode(fresh = false): void {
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
  if (fresh) make.textContent = "Make my recovery code";
  panel.replaceChildren(
    el("h3", { textContent: fresh ? "Account ready" : "Recovery code" }),
    el("p", { textContent: "If you forget your password, a recovery code lets you set a new one without losing your notes. Nobody else can reset it: the server can't read your notes." }),
    el("p", { textContent: fresh ? "Make one now; you can also make it later under Recovery code." : "Making a new code replaces any earlier one." }),
    el("div", { className: "sync-actions" }, make, backButton(fresh ? "Later" : "Cancel")),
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
