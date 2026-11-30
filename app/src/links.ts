// Web links on the canvas (plan 0016, ADR 0018). A link item stores only its URL; this
// device decides how to show it: an image, a video, a YouTube or Vimeo player, or a card
// with the URL. Anything that can't load (offline, blocked, gone) falls back to the card,
// so a note stays readable everywhere. Rust is not involved: the webview loads the URL.

export type LinkKind = "image" | "video" | "youtube" | "vimeo" | "page";

const IMAGE = /\.(png|jpe?g|gif|webp|avif|svg)$/i;
const VIDEO = /\.(mp4|webm|ogv|ogg|mov|m4v)$/i;

/** The URL if `text` is exactly one http(s) URL, else null. */
export function parseLink(text: string): string | null {
  const t = text.trim();
  if (/\s/.test(t)) return null;
  try {
    const u = new URL(t);
    return u.protocol === "https:" || u.protocol === "http:" ? u.href : null;
  } catch {
    return null;
  }
}

/** What a URL is, and the video ID for YouTube and Vimeo. */
export function linkKind(url: string): { kind: LinkKind; id?: string } {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return { kind: "page" };
  }
  const host = u.hostname.replace(/^(www\.|m\.)/, "");
  if (host === "youtu.be") return idOr("youtube", u.pathname.slice(1));
  if (host === "youtube.com" || host === "youtube-nocookie.com") {
    const id = u.searchParams.get("v") ?? /^\/(?:shorts|embed|live)\/([^/]+)/.exec(u.pathname)?.[1];
    return idOr("youtube", id);
  }
  if (host === "vimeo.com") return idOr("vimeo", /^\/(\d+)/.exec(u.pathname)?.[1]);
  if (IMAGE.test(u.pathname)) return { kind: "image" };
  if (VIDEO.test(u.pathname)) return { kind: "video" };
  return { kind: "page" };
}

function idOr(kind: "youtube" | "vimeo", id: string | null | undefined): { kind: LinkKind; id?: string } {
  return id && /^[\w-]{4,20}$/.test(id) ? { kind, id } : { kind: "page" };
}

/** Size of a new link item, in canvas units. */
export function defaultSize(url: string): { w: number; h: number } {
  const { kind } = linkKind(url);
  if (kind === "page") return { w: 320, h: 64 };
  if (kind === "image") return { w: 320, h: 240 };
  return { w: 480, h: 270 };
}

/** The card shown for pages, and for anything that can't load. */
function card(body: HTMLElement, url: string): void {
  let host = url;
  try {
    host = new URL(url).host;
  } catch {
    // keep the raw text
  }
  const c = document.createElement("div");
  c.className = "link-card";
  const h = document.createElement("strong");
  h.textContent = host;
  const u = document.createElement("span");
  u.textContent = url;
  c.append(h, u);
  body.replaceChildren(c);
  body.dataset.fallback = "1";
}

/** Fill `body` with what `url` should show on this device right now. */
export function showLink(body: HTMLElement, url: string): void {
  delete body.dataset.fallback;
  const { kind, id } = linkKind(url);
  if (kind === "page" || !navigator.onLine) return card(body, url);
  if (kind === "image") {
    const img = document.createElement("img");
    img.draggable = false;
    img.alt = "";
    img.referrerPolicy = "no-referrer";
    img.onerror = () => card(body, url);
    img.src = url;
    body.replaceChildren(img);
    return;
  }
  if (kind === "video") return showVideo(body, url, () => card(body, url));
  if (kind === "youtube") {
    // A thumbnail first (it also tells us whether YouTube is reachable); the player
    // loads only when you press play.
    const img = document.createElement("img");
    img.draggable = false;
    img.alt = "";
    img.referrerPolicy = "no-referrer";
    img.onerror = () => card(body, url);
    img.src = `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
    const play = document.createElement("button");
    play.type = "button";
    play.className = "link-play";
    play.title = "Play";
    play.textContent = "▶";
    play.addEventListener("click", () => body.replaceChildren(frame(`https://www.youtube-nocookie.com/embed/${id}?autoplay=1`)));
    body.replaceChildren(img, play);
    return;
  }
  body.replaceChildren(frame(`https://player.vimeo.com/video/${id}`));
}

/** A video as a still (its first frame) with a play button; play shows the controls and
 *  starts it. Used for video links and for videos stored in the note. */
export function showVideo(body: HTMLElement, src: string, onFail?: () => void): void {
  const v = document.createElement("video");
  v.preload = "metadata";
  v.playsInline = true;
  if (onFail) v.onerror = onFail;
  v.src = `${src}#t=0.1`; // a frame just after the start, as the still
  const play = document.createElement("button");
  play.type = "button";
  play.className = "link-play";
  play.title = "Play";
  play.textContent = "▶";
  play.addEventListener("click", () => {
    play.remove();
    v.controls = true;
    void v.play();
  });
  body.replaceChildren(v, play);
}

function frame(src: string): HTMLIFrameElement {
  const f = document.createElement("iframe");
  f.src = src;
  f.allow = "autoplay; fullscreen; picture-in-picture";
  f.allowFullscreen = true;
  f.referrerPolicy = "strict-origin";
  return f;
}
