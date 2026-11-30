// Ways to add media (images, videos) and links besides dropping them on the canvas:
// paste and the toolbar buttons. The Link button opens a small popover above it (no
// dialog window).
import { initRecorder } from "./audio";
import { invoke } from "@tauri-apps/api/core";
import { addLink, addMedia, addTextBox, linkLocalFile } from "./canvas";
import { $ } from "./dom";

export function initImages(): void {
  const input = $<HTMLInputElement>("media-input");
  $("add-media").addEventListener("click", () => input.click());
  input.addEventListener("change", () => {
    const files = [...(input.files ?? [])];
    input.value = ""; // so picking the same file again still fires
    if (files.length) void addMedia(files);
  });

  $("add-text").addEventListener("click", addTextBox);
  initRecorder((file, seconds) => void addMedia([file], undefined, seconds));

  const button = $("add-link");
  const panel = $<HTMLFormElement>("link-panel");
  const field = $<HTMLInputElement>("link-url");
  const close = (): void => {
    panel.hidden = true;
    field.value = "";
  };
  // Local files (plan 0016): desktop only for 1.0 (Android gives no file paths).
  const local = !/Android/i.test(navigator.userAgent);
  panel.querySelector<HTMLElement>(".local-files")!.hidden = !local;
  const mediaPath = $("media-path");
  $("link-file").addEventListener("click", () => {
    close();
    void linkLocalFile();
  });
  $("media-change").addEventListener("click", () => {
    void invoke<string>("choose_media_folder").then((p) => (mediaPath.textContent = p));
  });
  button.addEventListener("click", () => {
    if (!panel.hidden) return close();
    if (local) void invoke<string>("media_folder").then((p) => (mediaPath.textContent = p));
    panel.hidden = false;
    const b = button.getBoundingClientRect();
    panel.style.left = `${Math.max(8, Math.min(innerWidth - panel.offsetWidth - 8, b.left))}px`;
    panel.style.bottom = `${innerHeight - b.top + 10}px`;
    field.focus();
  });
  panel.addEventListener("submit", (e) => {
    e.preventDefault();
    if (addLink(field.value)) close();
    else field.setCustomValidity("Paste a web address starting with https://");
    field.reportValidity();
  });
  field.addEventListener("input", () => field.setCustomValidity(""));
  field.addEventListener("keydown", (e) => {
    e.stopPropagation(); // typing here isn't a canvas shortcut
    if (e.key === "Escape") close();
  });
  document.addEventListener("pointerdown", (e) => {
    if (!panel.hidden && !(e.target as Element).closest("#link-panel, #add-link")) close();
  });

  // Ctrl+V with image or video data on the clipboard. Plain text pastes go to the text box as usual.
  window.addEventListener("paste", (e) => {
    const files = [...(e.clipboardData?.files ?? [])].filter((f) => /^(image|video|audio)\//.test(f.type));
    if (!files.length) return;
    e.preventDefault();
    void addMedia(files);
  });
}
