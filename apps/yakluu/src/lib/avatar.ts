// Profile pictures are cropped and re-encoded in the browser before they're sent.
export const MAX_AVATAR = 300 * 1024;
export const AVATAR_ERROR = "Profile pictures must be an image under 300 KB.";
const SIZE = 256;

function toBlob(canvas: HTMLCanvasElement, type: string, quality?: number) {
  return new Promise<Blob | null>((ok) => canvas.toBlob(ok, type, quality));
}

async function toBase64(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(bin);
}

/** Center-crops to a square, scales to 256×256 and encodes it under 300 KB. */
export async function cropToAvatar(file: Blob): Promise<string> {
  let bmp: ImageBitmap;
  try {
    bmp = await createImageBitmap(file);
  } catch {
    throw new Error("That file isn't a picture YaKluu can read.");
  }
  const side = Math.min(bmp.width, bmp.height);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIZE;
  const ctx = canvas.getContext("2d")!;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(bmp, (bmp.width - side) / 2, (bmp.height - side) / 2, side, side, 0, 0, SIZE, SIZE);
  bmp.close();

  // WebP first; browsers without a WebP encoder hand back PNG instead.
  for (const q of [0.85, 0.75, 0.6, 0.45]) {
    const b = await toBlob(canvas, "image/webp", q);
    if (!b || b.type !== "image/webp") break;
    if (b.size <= MAX_AVATAR) return toBase64(b);
  }
  const png = await toBlob(canvas, "image/png");
  if (png && png.size <= MAX_AVATAR) return toBase64(png);
  for (const q of [0.85, 0.7, 0.5]) {
    const b = await toBlob(canvas, "image/jpeg", q);
    if (b && b.size <= MAX_AVATAR) return toBase64(b);
  }
  throw new Error(AVATAR_ERROR);
}

/** A data URL for base64 image bytes, with the type read from the bytes. */
export function avatarUrl(b64: string): string {
  const type = b64.startsWith("iVBOR")
    ? "image/png"
    : b64.startsWith("/9j/")
      ? "image/jpeg"
      : "image/webp";
  return `data:${type};base64,${b64}`;
}
