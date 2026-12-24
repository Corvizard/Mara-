// Pasted and dropped media on Linux. WebKitGTK withholds them from the page, so Rust reads
// them through GTK (native_media.rs, plan 0031). Elsewhere the page gets real files.
import { invoke } from "@tauri-apps/api/core";

/** What `addMedia` needs of a file; a `File` has it. */
export type MediaFile = Pick<File, "name" | "type" | "size" | "arrayBuffer">;

interface Offer {
  name: string;
  mime: string;
  size: number;
}

const LINUX = /Linux/i.test(navigator.userAgent) && !/Android/i.test(navigator.userAgent);

/** What the user just pasted or dropped, when the page itself was given no files. */
export async function nativeMedia(from: "clipboard" | "drop"): Promise<MediaFile[]> {
  if (!LINUX) return [];
  try {
    const offers = await invoke<Offer[]>("native_media", { from });
    return offers.map((o, index) => ({
      name: o.name,
      type: o.mime,
      size: o.size,
      arrayBuffer: () => invoke<ArrayBuffer>("native_media_read", { index }),
    }));
  } catch (e) {
    console.error("mara: could not read pasted or dropped media", e);
    return [];
  }
}
