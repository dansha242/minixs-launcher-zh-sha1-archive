import type { TesterFeedbackImageInput } from "../types/launcher";

export const MAX_FEEDBACK_IMAGES = 3;
export const MAX_FEEDBACK_IMAGE_WIDTH = 1280;
export const MAX_FEEDBACK_IMAGE_BYTES = 250 * 1024; // 250 KB decoded

export interface CompressedFeedbackImage extends TesterFeedbackImageInput {
  id: string;
  previewUrl: string;
  decodedBytes: number;
  fileName: string;
}

function estimateBase64Bytes(b64: string): number {
  const clean = b64.trim();
  if (!clean) return 0;
  let padding = 0;
  if (clean.endsWith("==")) padding = 2;
  else if (clean.endsWith("=")) padding = 1;
  return Math.max(0, Math.floor((clean.length * 3) / 4) - padding);
}

function loadImageFromBlob(blob: Blob): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      resolve(img);
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error("Could not decode image file."));
    };
    img.src = url;
  });
}

function tryEncodeCanvas(
  canvas: HTMLCanvasElement,
  mime: "image/webp" | "image/jpeg",
  quality: number
): { contentType: "image/webp" | "image/jpeg"; base64: string; dataUrl: string; bytes: number } | null {
  const dataUrl = canvas.toDataURL(mime, quality);
  const prefix = `data:${mime};base64,`;
  // Browsers that don't support WebP encoding silently fall back to `data:image/png;base64,...`.
  if (!dataUrl.startsWith(prefix)) {
    return null;
  }
  const base64 = dataUrl.slice(prefix.length);
  const bytes = estimateBase64Bytes(base64);
  if (bytes <= 0) return null;
  return { contentType: mime, base64, dataUrl, bytes };
}

/**
 * Resizes an image file/blob via `<canvas>` to at most 1280px wide and compresses it as WebP
 * (falling back to JPEG) starting at quality 0.78 and stepping down quality/dimensions if needed
 * to stay `<= 250 KB` decoded.
 */
export async function compressFeedbackScreenshot(
  file: Blob,
  fileName = "screenshot.png"
): Promise<CompressedFeedbackImage> {
  if (!file.type.startsWith("image/")) {
    throw new Error(`"${fileName}" is not a supported image file.`);
  }

  const img = await loadImageFromBlob(file);
  const srcW = img.naturalWidth || img.width;
  const srcH = img.naturalHeight || img.height;
  if (!srcW || !srcH) {
    throw new Error(`Could not read dimensions of "${fileName}".`);
  }

  const maxWidths = [MAX_FEEDBACK_IMAGE_WIDTH, 1024, 800, 640];
  const qualities = [0.78, 0.68, 0.58, 0.48, 0.38, 0.28];
  const mimes: ("image/webp" | "image/jpeg")[] = ["image/webp", "image/jpeg"];

  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    throw new Error("Browser canvas is unavailable for image compression.");
  }

  let smallest: {
    contentType: "image/webp" | "image/jpeg";
    base64: string;
    dataUrl: string;
    bytes: number;
    width: number;
    height: number;
  } | null = null;

  for (const maxW of maxWidths) {
    const scale = srcW > maxW ? maxW / srcW : 1;
    const width = Math.max(1, Math.round(srcW * scale));
    const height = Math.max(1, Math.round(srcH * scale));
    canvas.width = width;
    canvas.height = height;
    ctx.clearRect(0, 0, width, height);
    ctx.drawImage(img, 0, 0, width, height);

    for (const mime of mimes) {
      for (const q of qualities) {
        const encoded = tryEncodeCanvas(canvas, mime, q);
        if (!encoded) break; // mime unsupported
        if (!smallest || encoded.bytes < smallest.bytes) {
          smallest = { ...encoded, width, height };
        }
        if (encoded.bytes <= MAX_FEEDBACK_IMAGE_BYTES) {
          return {
            id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
            data_base64: encoded.base64,
            content_type: encoded.contentType,
            width,
            height,
            previewUrl: encoded.dataUrl,
            decodedBytes: encoded.bytes,
            fileName,
          };
        }
      }
    }
  }

  const bestKb = smallest ? Math.ceil(smallest.bytes / 1024) : 0;
  throw new Error(
    `Could not compress "${fileName}" under 250 KB (smallest was ${bestKb} KB). Try cropping the screenshot.`
  );
}

/**
 * Resolves a relative feedback image path (e.g. `/tester/feedback/image/12`) against the active
 * telemetry base URL (defaulting to `https://api.minixs.dev`).
 */
export function resolveFeedbackImageUrl(
  rawUrl: string,
  telemetryEndpointUrl?: string | null
): string {
  const trimmed = (rawUrl || "").trim();
  if (!trimmed || /^https?:\/\//i.test(trimmed) || /^data:/i.test(trimmed)) {
    return trimmed;
  }
  const rawBase = (telemetryEndpointUrl || "").trim() || "https://api.minixs.dev";
  const base = rawBase
    .replace(/\/+$/, "")
    .replace(
      /\/(ping|report-log|tester\/(verify|feedback|my-reports|profile|apply|claim|public-feed))$/i,
      ""
    );
  return trimmed.startsWith("/") ? `${base}${trimmed}` : `${base}/${trimmed}`;
}
