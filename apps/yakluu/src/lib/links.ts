// Links in messages: finding them in text, YouTube videos, and opening them in the browser.
import { isWeb } from "./transport";

/** Pieces of a message: plain text, and web links (with the punctuation after them left as text). */
export type Piece = { text: string; url?: undefined } | { text: string; url: string };

const LINK = /\bhttps?:\/\/[^\s<>"]+/gi;

/** The link without the punctuation that ends a sentence around it. */
function trimLink(link: string): string {
  for (;;) {
    const last = link.at(-1) ?? "";
    const count = (c: string) => link.split(c).length - 1;
    const unbalanced = (open: string, close: string) => last === close && count(open) < count(close);
    if (".,;:!?'\"".includes(last) || unbalanced("(", ")") || unbalanced("[", "]") || unbalanced("{", "}")) link = link.slice(0, -1);
    else return link;
  }
}

export function pieces(text: string): Piece[] {
  const out: Piece[] = [];
  let at = 0;
  for (const m of text.matchAll(LINK)) {
    const url = trimLink(m[0]);
    if (!/^https?:\/\/[^/?#]+/i.test(url)) continue;
    if (m.index > at) out.push({ text: text.slice(at, m.index) });
    out.push({ text: url, url });
    at = m.index + url.length;
  }
  if (at < text.length) out.push({ text: text.slice(at) });
  return out;
}

/** True if the text may hold a link worth a preview. */
export const hasLink = (text: string) => pieces(text).some((p) => p.url);

/** The video id of a YouTube link, or null. */
export function youtubeId(url: string): string | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  const host = u.hostname.toLowerCase().replace(/^(www\.|m\.|music\.)/, "");
  let id: string | null = null;
  if (host === "youtu.be") id = u.pathname.slice(1).split("/")[0];
  else if (host === "youtube.com" || host === "youtube-nocookie.com") {
    if (u.pathname === "/watch") id = u.searchParams.get("v");
    else {
      const m = u.pathname.match(/^\/(?:shorts|embed|live)\/([^/]+)/);
      id = m ? m[1] : null;
    }
  }
  return id && /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
}

/** Opens a web link in the browser (never inside YaKluu's window). */
export async function openLink(url: string) {
  if (!/^https?:\/\//i.test(url)) return;
  if (isWeb) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  const { openUrl } = await import("@tauri-apps/plugin-opener");
  await openUrl(url);
}
