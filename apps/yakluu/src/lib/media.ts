// Attachments in the UI: where their bytes come from, sending files in pieces,
// the composer's limits, and grabbing a video's poster frame.
import { api } from "./api";
import { isWeb } from "./transport";
import type { AttachmentView, MessageView, Staged } from "./types";

export const MAX_FILES = 10;
export const MAX_FILE = 100 * 1024 * 1024;
/** Upload pieces: a whole number of the computer's 64 KiB blocks. */
const PIECE = 256 * 1024;
/** Most bytes one phone read returns. */
const READ = 512 * 1024;
const MAX_THUMB = 32 * 1024;
const POSTER_SIDE = 320;

export const tooMany = `You can send at most ${MAX_FILES} files at once.`;
export const tooBig = (name: string) => `“${name}” is bigger than 100 MB.`;

/** The desktop's attachment address (the yakluu-media scheme; Windows spells it as http). */
function base(): string {
  const override = (window as unknown as { __YAKLUU_MEDIA_BASE__?: string }).__YAKLUU_MEDIA_BASE__;
  if (override) return override;
  return navigator.userAgent.includes("Windows") ? "http://yakluu-media.localhost/" : "yakluu-media://localhost/";
}

export function mediaUrl(msg: string, att: string, thumb = false): string {
  return `${base()}${msg}/${att}${thumb ? "?thumb" : ""}`;
}

/** A favorite or uploaded GIF, for the picker. */
export function savedGifUrl(id: string): string {
  return `${base()}saved/${id}`;
}

export function stagedUrl(id: string): string {
  return `${base()}staged/${id}`;
}

/** Phone: an attachment (or its thumbnail) read from the computer into memory. */
export async function phoneBlob(msg: string, a: AttachmentView, thumb: boolean, onprogress?: (done: number) => void): Promise<Blob> {
  const parts: BlobPart[] = [];
  let at = 0;
  for (;;) {
    const b64 = await api.mediaRead(msg, a.id, at, READ, thumb);
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    if (bytes.length) parts.push(bytes);
    at += bytes.length;
    onprogress?.(at);
    if (bytes.length < READ || (!thumb && at >= a.size)) break;
  }
  return new Blob(parts, { type: thumb ? "image/jpeg" : a.kind === "file" ? "application/octet-stream" : a.mime });
}

/** Phone: most bytes of media kept in memory; the least recently shown go first. */
const KEEP = 60 * 1024 * 1024;
const blobs = new Map<string, { url: Promise<string>; size: number }>();
const urls = new Map<string, Promise<string>>();

/** Videos playing now: never let go of, whatever the total. */
const playing = new Set<string>();
/** Told the key of each attachment let go of, so whatever shows it can read it again. */
const dropped = new Set<(key: string) => void>();

/** Phone: keeps a video's bytes while it plays. */
export function setPlaying(att: string, on: boolean) {
  if (on) playing.add(att);
  else playing.delete(att);
}

/** Phone: calls `fn` with the key (attachment id, or id + ":t" for a thumbnail) of each one let go of. */
export function onDropped(fn: (key: string) => void): () => void {
  dropped.add(fn);
  return () => dropped.delete(fn);
}

function trim(keep: string) {
  let total = 0;
  for (const e of blobs.values()) total += e.size;
  for (const [k, e] of blobs) {
    if (total <= KEEP) break;
    if (k === keep || playing.has(k)) continue;
    blobs.delete(k);
    total -= e.size;
    // Told just after: this runs while the page is drawing, which can't change its state.
    queueMicrotask(() => dropped.forEach((fn) => fn(k)));
    e.url.then((u) => URL.revokeObjectURL(u)).catch(() => {});
  }
}

/** An address the page can show an attachment from (the same one each time it's asked). */
export function source(msg: string, a: AttachmentView, thumb = false, onprogress?: (done: number) => void): Promise<string> {
  const key = `${a.id}${thumb ? ":t" : ""}`;
  if (!isWeb) {
    let u = urls.get(key);
    if (!u) urls.set(key, (u = Promise.resolve(mediaUrl(msg, a.id, thumb))));
    return u;
  }
  const hit = blobs.get(key);
  if (hit) {
    // Most recently used goes to the back.
    blobs.delete(key);
    blobs.set(key, hit);
    return hit.url;
  }
  const url = phoneBlob(msg, a, thumb, onprogress).then((b) => URL.createObjectURL(b));
  url.catch(() => blobs.delete(key));
  blobs.set(key, { url, size: thumb ? MAX_THUMB : a.size });
  trim(key);
  return url;
}

function toB64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Sends a file from the page (pasted, or picked on a phone) to the computer in pieces. */
export async function upload(file: File, onprogress?: (done: number) => void): Promise<Staged> {
  if (file.size > MAX_FILE) throw tooBig(file.name);
  const id = await api.uploadBegin(file.name || "file", file.size);
  try {
    for (let at = 0; at < file.size; at += PIECE) {
      const bytes = new Uint8Array(await file.slice(at, at + PIECE).arrayBuffer());
      await api.uploadChunk(id, at, toB64(bytes));
      onprogress?.(Math.min(file.size, at + PIECE));
    }
    return await api.uploadFinish(id);
  } catch (e) {
    api.discardStaged(id).catch(() => {});
    throw e;
  }
}

/** Saves a copy: the computer asks where; a phone downloads it and hands it to the system. */
export async function saveFile(msg: string, a: AttachmentView) {
  if (!isWeb) {
    await api.saveAttachment(msg, a.id);
    return;
  }
  const link = document.createElement("a");
  link.href = await source(msg, a);
  link.download = a.name;
  document.body.append(link);
  link.click();
  link.remove();
}

/** A small JPEG of a video's first moments, and its size and length; null if it can't play here. */
export function posterFrame(src: string): Promise<{ b64: string; width: number; height: number; durationMs: number | null } | null> {
  return new Promise((resolve) => {
    const v = document.createElement("video");
    // Attachments come from another origin than the page: ask with CORS, or the
    // canvas is locked and the frame can't be read (the app's scheme allows the app).
    v.crossOrigin = "anonymous";
    v.muted = true;
    v.preload = "auto";
    const done = (r: Awaited<ReturnType<typeof posterFrame>>) => {
      clearTimeout(timer);
      v.removeAttribute("src");
      v.load();
      resolve(r);
    };
    const timer = setTimeout(() => done(null), 8000);
    v.onerror = () => done(null);
    v.onloadedmetadata = () => {
      v.currentTime = Math.min(0.1, (v.duration || 0) / 2);
    };
    v.onseeked = async () => {
      const scale = Math.min(1, POSTER_SIDE / Math.max(v.videoWidth, v.videoHeight, 1));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(v.videoWidth * scale));
      c.height = Math.max(1, Math.round(v.videoHeight * scale));
      c.getContext("2d")?.drawImage(v, 0, 0, c.width, c.height);
      for (const q of [0.7, 0.5, 0.3]) {
        const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/jpeg", q));
        if (blob && blob.size <= MAX_THUMB) {
          const ms = Number.isFinite(v.duration) ? Math.round(v.duration * 1000) : null;
          done({ b64: toB64(new Uint8Array(await blob.arrayBuffer())), width: v.videoWidth, height: v.videoHeight, durationMs: ms });
          return;
        }
      }
      done(null);
    };
    v.src = src;
  });
}

/** Gives a staged video its poster frame, quietly (without one it still sends). */
export async function addPoster(s: Staged, src: string) {
  if (s.kind !== "video") return;
  const p = await posterFrame(src);
  if (p) await api.setPoster(s.id, p.b64, p.width, p.height, p.durationMs).catch(() => {});
}

/** The sidebar's text for a message without a caption (as the computer words it). */
export function mediaPreview(m: MessageView): string | null {
  const atts = m.attachments ?? [];
  if (m.body.trim() || !atts.length) return null;
  const a = atts[0];
  const what = a.mime.startsWith("image/") ? "📷 Photo" : a.mime.startsWith("video/") ? "🎬 Video" : `📎 ${a.name}`;
  return atts.length > 1 ? `${what} +${atts.length - 1}` : what;
}

export function sizeText(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(n < 10 * 1024 ** 2 ? 1 : 0)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

/** True once the whole file is on this computer. */
export const present = (a: AttachmentView) => a.state === "local" || a.state === "done";
