// Audio on the canvas (plan 0017): a compact player drawn by Mara, and the Record popover
// (no system window: it pops out of its toolbar button). Audio is stored in the note like
// videos. Recordings are WAV (16 kHz mono): MediaRecorder's WebM reports a wrong length
// and can't seek in WebKitGTK, and its Ogg can't record there (checked 2026-11-29).
import { $, toast } from "./dom";

const fmt = (s: number): string => {
  if (!Number.isFinite(s) || s < 0) return "0:00";
  const m = Math.floor(s / 60);
  return `${m}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
};

/** Fill `body` with a player for `src`: play/pause, a seek bar, time, and a label.
 *  `known` is the length in seconds when the file doesn't say (recordings). */
export function showAudio(body: HTMLElement, src: string, label: string, known?: number): void {
  const audio = new Audio();
  audio.preload = "metadata";
  audio.src = src;
  const play = document.createElement("button");
  play.type = "button";
  play.className = "audio-play";
  play.title = "Play";
  play.textContent = "▶";
  const mid = document.createElement("div");
  mid.className = "audio-mid";
  const name = document.createElement("span");
  name.className = "audio-name";
  name.textContent = label;
  const track = document.createElement("div");
  track.className = "audio-track";
  const fill = document.createElement("div");
  fill.className = "audio-fill";
  track.append(fill);
  mid.append(name, track);
  const time = document.createElement("span");
  time.className = "audio-time";
  time.textContent = "0:00";
  // A length Mara measured itself beats the file's (older WebM recordings misreport it).
  const length = (): number => known ?? (Number.isFinite(audio.duration) ? audio.duration : NaN);
  const show = (): void => {
    const d = length();
    fill.style.width = Number.isFinite(d) && d > 0 ? `${Math.min(100, (audio.currentTime / d) * 100)}%` : "0";
    time.textContent = audio.paused && audio.currentTime === 0 ? fmt(d) : fmt(audio.currentTime);
  };
  audio.addEventListener("loadedmetadata", show);
  audio.addEventListener("durationchange", show);
  audio.addEventListener("timeupdate", show);
  audio.addEventListener("play", () => {
    play.textContent = "❚❚";
    play.title = "Pause";
  });
  audio.addEventListener("pause", () => {
    play.textContent = "▶";
    play.title = "Play";
  });
  audio.addEventListener("ended", () => {
    audio.currentTime = 0;
    show();
  });
  audio.addEventListener("error", () => (name.textContent = `${label} (can't play)`));
  play.addEventListener("click", () => void (audio.paused ? audio.play() : audio.pause()));
  // Seek by pressing or dragging on the bar.
  const seek = (e: PointerEvent): void => {
    const r = track.getBoundingClientRect();
    const d = length();
    if (Number.isFinite(d) && r.width) audio.currentTime = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * d;
    show();
  };
  track.addEventListener("pointerdown", (e) => {
    track.setPointerCapture(e.pointerId);
    seek(e);
  });
  track.addEventListener("pointermove", (e) => {
    if (track.hasPointerCapture(e.pointerId)) seek(e);
  });
  body.replaceChildren(play, mid, time);
}

/* ------------------------------------------------------------- recording --- */

const RATE = 16000; // speech; 32 kB/s as 16-bit mono WAV

/** A mono 16-bit PCM WAV file from float samples. */
function wav(chunks: Float32Array[], rate: number): Blob {
  const n = chunks.reduce((a, c) => a + c.length, 0);
  const out = new DataView(new ArrayBuffer(44 + n * 2));
  const tag = (at: number, s: string): void => [...s].forEach((ch, i) => out.setUint8(at + i, ch.charCodeAt(0)));
  tag(0, "RIFF");
  out.setUint32(4, 36 + n * 2, true);
  tag(8, "WAVEfmt ");
  out.setUint32(16, 16, true);
  out.setUint16(20, 1, true); // PCM
  out.setUint16(22, 1, true); // mono
  out.setUint32(24, rate, true);
  out.setUint32(28, rate * 2, true);
  out.setUint16(32, 2, true);
  out.setUint16(34, 16, true);
  tag(36, "data");
  out.setUint32(40, n * 2, true);
  let at = 44;
  for (const c of chunks) {
    for (const v of c) {
      out.setInt16(at, Math.max(-1, Math.min(1, v)) * 0x7fff, true);
      at += 2;
    }
  }
  return new Blob([out.buffer], { type: "audio/wav" });
}

/** The Record button and its popover: a first press opens it, a second (inside) starts
 *  recording (user, 2026-11-29); Stop adds the recording via `done`. */
export function initRecorder(done: (file: File, seconds: number) => void): void {
  const button = $("record");
  const panel = $("record-panel");
  const start = $<HTMLButtonElement>("rec-start");
  const stop = $<HTMLButtonElement>("rec-stop");
  const cancel = $<HTMLButtonElement>("rec-cancel");
  const clock = $("rec-time");
  let session: { ctx: AudioContext; stream: MediaStream; chunks: Float32Array[]; tick: number } | null = null;

  const idle = (): void => {
    start.hidden = false;
    stop.hidden = true;
    clock.textContent = "0:00";
    panel.classList.remove("recording");
  };
  /** End the recording; keep it (Stop) or drop it (Cancel, Escape). */
  const finish = (keep: boolean): void => {
    const s = session;
    session = null;
    panel.hidden = true;
    idle();
    if (!s) return;
    clearInterval(s.tick);
    s.stream.getTracks().forEach((t) => t.stop());
    void s.ctx.close();
    const seconds = s.chunks.reduce((a, c) => a + c.length, 0) / s.ctx.sampleRate;
    if (!keep || seconds < 0.2) return;
    const at = new Date();
    const name = `Recording ${at.toLocaleDateString()} ${at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
    done(new File([wav(s.chunks, s.ctx.sampleRate)], `${name}.wav`, { type: "audio/wav" }), seconds);
  };
  const place = (): void => {
    const b = button.getBoundingClientRect();
    panel.style.left = `${Math.max(8, Math.min(innerWidth - panel.offsetWidth - 8, b.left))}px`;
    panel.style.bottom = `${innerHeight - b.top + 10}px`;
  };

  button.addEventListener("click", () => {
    if (!panel.hidden) return finish(false);
    panel.hidden = false;
    idle();
    place();
  });
  cancel.addEventListener("click", () => finish(false));
  stop.addEventListener("click", () => finish(true));
  start.addEventListener("click", async () => {
    if (!navigator.mediaDevices?.getUserMedia) {
      toast("Recording isn't supported here");
      return;
    }
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    } catch (e) {
      toast(`No microphone: ${e instanceof Error ? e.message : e}`);
      return;
    }
    let ctx: AudioContext;
    try {
      ctx = new AudioContext({ sampleRate: RATE });
    } catch {
      ctx = new AudioContext(); // the device's own rate (bigger files, same result)
    }
    const chunks: Float32Array[] = [];
    // ScriptProcessorNode: deprecated but everywhere, and enough for a mono capture.
    const tap = ctx.createScriptProcessor(4096, 1, 1);
    tap.onaudioprocess = (e) => chunks.push(new Float32Array(e.inputBuffer.getChannelData(0)));
    ctx.createMediaStreamSource(stream).connect(tap);
    tap.connect(ctx.destination); // silent (the output buffer stays zero), keeps it running
    const began = performance.now();
    const tick = window.setInterval(() => (clock.textContent = fmt((performance.now() - began) / 1000)), 250);
    session = { ctx, stream, chunks, tick };
    start.hidden = true;
    stop.hidden = false;
    panel.classList.add("recording");
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !panel.hidden) finish(false);
  });
}
