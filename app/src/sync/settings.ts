// mara-sync only (imported by panel.ts). Marker for the boundary check: mara-sync-ui
//
// Sync settings in the header's "⋯" menu, which is the app's settings for now (plan 0028):
// how often to sync (Auto sync…, with presets, a custom value and manual only), whether the
// Sync panel shows the sync log, and keep syncing in the tray / in the background. All per
// device; the interval and the tray live in Rust, since they work with no window.
import { invoke } from "@tauri-apps/api/core";
import { $, dismissable, toast } from "../dom";

interface Settings {
  /** Seconds between passes; 0 = manual only. */
  interval: number;
}

const LOG_KEY = "mara.syncLog";
const PRESETS = [15, 60, 300, 900];
const UNITS: [string, number][] = [
  ["seconds", 1],
  ["minutes", 60],
  ["hours", 3600],
];

/** "every 5 min", "manual only". */
export function intervalText(secs: number): string {
  if (secs === 0) return "manual only";
  if (secs < 60) return `every ${secs} s`;
  if (secs < 3600 && secs % 60 === 0) return `every ${secs / 60} min`;
  if (secs < 3600) return `every ${Math.round(secs / 6) / 10} min`;
  return secs % 3600 === 0 ? `every ${secs / 3600} h` : `every ${Math.round(secs / 360) / 10} h`;
}

/** Whether the Sync panel shows the sync log (off unless turned on; this device only). */
export function logShown(): boolean {
  return localStorage.getItem(LOG_KEY) === "1";
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

/** Add the sync items to the "⋯" menu. `logChanged` re-draws the Sync panel. */
export async function initSyncSettings(logChanged: () => void): Promise<void> {
  const menu = $("more-panel");
  const closeMenu = (): void => {
    menu.hidden = true;
  };
  let settings = await invoke<Settings>("sync_settings");
  const tray = await invoke<boolean | null>("sync_background", { on: null }).catch(() => null);

  const auto = el("button", { type: "button", id: "sync-interval-button" });
  auto.setAttribute("role", "menuitem");
  const showLabel = (): void => {
    auto.textContent = `Auto sync: ${intervalText(settings.interval)}…`;
  };
  showLabel();

  const log = el("button", { type: "button", className: "sync-check", textContent: "Show sync log" });
  log.setAttribute("role", "menuitemcheckbox");
  log.setAttribute("aria-checked", String(logShown()));
  log.addEventListener("click", () => {
    const on = !logShown();
    localStorage.setItem(LOG_KEY, on ? "1" : "0");
    log.setAttribute("aria-checked", String(on));
    closeMenu();
    toast(on ? "Sync log: shown in the Sync panel" : "Sync log: hidden");
    logChanged();
  });

  const items: HTMLElement[] = [el("hr"), auto, log];
  if (tray !== null) {
    const phone = /Android/i.test(navigator.userAgent);
    const keep = el("button", {
      type: "button",
      className: "sync-check",
      textContent: phone ? "Keep syncing in the background" : "Keep syncing in the tray",
      title: phone ? "Android shows a notification while it runs." : "Closing the window hides it; Mara Sync keeps syncing until you choose Quit in the tray.",
    });
    keep.setAttribute("role", "menuitemcheckbox");
    keep.setAttribute("aria-checked", String(tray));
    keep.addEventListener("click", async () => {
      closeMenu();
      const want = keep.getAttribute("aria-checked") !== "true";
      try {
        const on = await invoke<boolean | null>("sync_background", { on: want });
        keep.setAttribute("aria-checked", String(!!on));
      } catch (err) {
        toast(String(err));
      }
    });
    items.push(keep);
  }
  menu.append(...items);

  // The Auto sync popover: presets, a custom value, manual only.
  const panel = el("div", { id: "sync-interval-panel", className: "panel", hidden: true });
  const presets = el("div", { className: "presets" });
  const choices = [...PRESETS, 0].map((secs) => {
    const b = el("button", { type: "button", textContent: secs === 0 ? "Manual only" : intervalText(secs).replace("every ", "") });
    b.addEventListener("click", () => void choose(secs));
    presets.append(b);
    return [secs, b] as const;
  });
  const amount = el("input", { type: "number", min: "0", step: "any", required: true });
  const unit = el("select");
  for (const [name, secs] of UNITS) unit.append(el("option", { value: String(secs), textContent: name }));
  const form = el("form", {}, el("label", {}, "Every ", amount), el("label", {}, "Unit ", unit), el("button", { type: "submit", textContent: "Apply" }));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const n = Number(amount.value);
    if (Number.isFinite(n) && n > 0) void choose(Math.round(n * Number(unit.value)));
  });
  panel.append(
    el("h3", { textContent: "Auto sync" }),
    el("p", { className: "hint", textContent: "How often this device checks for changes. Your own edits still go out a moment after you stop typing." }),
    presets,
    form,
    el("p", { className: "hint", textContent: "Custom: 15 seconds to 24 hours. Manual only: nothing syncs until you press Sync now." }),
  );
  document.getElementById("main")!.append(panel);

  const fill = (): void => {
    for (const [secs, b] of choices) b.setAttribute("aria-pressed", String(secs === settings.interval));
    const s = settings.interval || 300;
    const [, size] = [...UNITS].reverse().find(([, u]) => s % u === 0) ?? UNITS[0];
    amount.value = String(s / size);
    unit.value = String(size);
  };
  async function choose(secs: number): Promise<void> {
    try {
      settings = await invoke<Settings>("sync_set_interval", { seconds: secs });
    } catch (err) {
      toast(String(err));
      return;
    }
    showLabel();
    panel.hidden = true;
    const clamped = settings.interval !== secs ? " (the nearest allowed)" : "";
    toast(`Auto sync: ${intervalText(settings.interval)}${clamped}`);
  }
  auto.addEventListener("click", () => {
    closeMenu();
    fill();
    panel.hidden = false;
  });
  dismissable(panel, "#sync-interval-panel, #sync-interval-button", () => (panel.hidden = true));
}
