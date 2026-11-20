// Ways to add images besides dropping them on the canvas: paste and the toolbar button.
import { addImages } from "./canvas";
import { $ } from "./dom";

export function initImages(): void {
  const input = $<HTMLInputElement>("image-input");
  $("add-image").addEventListener("click", () => input.click());
  input.addEventListener("change", () => {
    const files = [...(input.files ?? [])];
    input.value = ""; // so picking the same file again still fires
    if (files.length) void addImages(files);
  });

  // Ctrl+V with image data on the clipboard. Plain text pastes go to the text box as usual.
  window.addEventListener("paste", (e) => {
    const files = [...(e.clipboardData?.files ?? [])].filter((f) => f.type.startsWith("image/"));
    if (!files.length) return;
    e.preventDefault();
    void addImages(files);
  });
}
