import { thumbnailOffThread } from './thumbnailWorkerClient';

export const THUMBNAIL_EDGE = 384;
export const MAX_THUMBNAIL_PIXELS = 32 * 1024 * 1024;
export const MAX_PREVIEW_PIXELS = 64 * 1024 * 1024;
export const thumbnailKey = (originalKey: string) => `thumbnail:v1:${THUMBNAIL_EDGE}|${originalKey}`;

/** Inspect a bounded header before asking an image decoder to allocate source pixels. */
export function imageDimensions(bytes: Uint8Array): { width: number; height: number } | null {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const text = (start: number, length: number) => String.fromCharCode(...bytes.subarray(start, start + length));
  if (bytes.length >= 24 && text(0, 8) === '\x89PNG\r\n\x1a\n' && text(12, 4) === 'IHDR') {
    return { width: view.getUint32(16), height: view.getUint32(20) };
  }
  if (bytes.length >= 10 && ['GIF87a', 'GIF89a'].includes(text(0, 6))) {
    return { width: view.getUint16(6, true), height: view.getUint16(8, true) };
  }
  if (bytes.length >= 30 && text(0, 4) === 'RIFF' && text(8, 4) === 'WEBP') {
    if (text(12, 4) === 'VP8X') return {
      width: 1 + bytes[24] + (bytes[25] << 8) + (bytes[26] << 16),
      height: 1 + bytes[27] + (bytes[28] << 8) + (bytes[29] << 16),
    };
    if (text(12, 4) === 'VP8 ' && text(23, 3) === '\x9d\x01\x2a') return {
      width: view.getUint16(26, true) & 0x3fff, height: view.getUint16(28, true) & 0x3fff,
    };
    if (text(12, 4) === 'VP8L' && bytes[20] === 0x2f) return {
      width: 1 + bytes[21] + ((bytes[22] & 0x3f) << 8),
      height: 1 + (bytes[22] >> 6) + (bytes[23] << 2) + ((bytes[24] & 0xf) << 10),
    };
  }
  if (bytes[0] === 0xff && bytes[1] === 0xd8) {
    let offset = 2;
    while (offset + 3 < bytes.length) {
      if (bytes[offset++] !== 0xff) return null;
      while (bytes[offset] === 0xff) offset++;
      const marker = bytes[offset++];
      if (marker === 0xd9 || marker === 0xda) return null;
      if (marker === 0x01 || marker >= 0xd0 && marker <= 0xd7) continue;
      if (offset + 2 > bytes.length) return null;
      const length = view.getUint16(offset);
      if (length < 2 || offset + length > bytes.length) return null;
      if ([0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf].includes(marker)) {
        if (length < 8) return null;
        return { width: view.getUint16(offset + 5), height: view.getUint16(offset + 3) };
      }
      offset += length;
    }
  }
  return null;
}

export async function validateImagePreview(blob: Blob, trustedDemo = false): Promise<void> {
  if (trustedDemo) return;
  const dimensions = imageDimensions(new Uint8Array(await blob.slice(0, 256 * 1024).arrayBuffer()));
  if (!dimensions || !dimensions.width || !dimensions.height) {
    throw new Error('This image format cannot be safely previewed. Use Download original.');
  }
  if (dimensions.width * dimensions.height > MAX_PREVIEW_PIXELS) {
    throw new Error('This image is too large to display (64 megapixels maximum). Use Download original.');
  }
}

async function loadImage(blob: Blob, signal: AbortSignal): Promise<HTMLImageElement> {
  const url = URL.createObjectURL(blob);
  const image = new Image();
  try {
    await new Promise<void>((resolve, reject) => {
      const cleanup = () => { image.onload = null; image.onerror = null; signal.removeEventListener('abort', cancel); };
      const cancel = () => { cleanup(); image.src = ''; reject(new DOMException('Thumbnail cancelled.', 'AbortError')); };
      image.onload = () => { cleanup(); resolve(); };
      image.onerror = () => { cleanup(); reject(new Error('This image cannot be thumbnailed.')); };
      signal.addEventListener('abort', cancel, { once: true });
      if (signal.aborted) cancel(); else image.src = url;
    });
    return image;
  } finally { URL.revokeObjectURL(url); }
}

export async function createThumbnail(blob: Blob, signal: AbortSignal, trustedDemo = false): Promise<Blob> {
  signal.throwIfAborted();
  const bytes = new Uint8Array(await blob.slice(0, 256 * 1024).arrayBuffer());
  const dimensions = trustedDemo ? { width: 832, height: 1216 } : imageDimensions(bytes);
  if (!dimensions || !dimensions.width || !dimensions.height || dimensions.width * dimensions.height > MAX_THUMBNAIL_PIXELS) {
    throw new Error('Thumbnail unavailable for this image. Open it to view the original.');
  }
  const scale = Math.min(1, THUMBNAIL_EDGE / Math.max(dimensions.width, dimensions.height));
  const width = Math.max(1, Math.round(dimensions.width * scale));
  const height = Math.max(1, Math.round(dimensions.height * scale));
  signal.throwIfAborted();
  if (!trustedDemo) {
    const rendered = await thumbnailOffThread(blob, width, height, signal);
    signal.throwIfAborted();
    if (rendered) return rendered;
  }
  let source: ImageBitmap | HTMLImageElement | undefined;
  const canvas = document.createElement('canvas');
  try {
    // Resize during bitmap decode where supported. The fallback's source allocation is
    // still bounded by the checked pixel count, and the canvas never exceeds 384px.
    if (typeof createImageBitmap === 'function' && !trustedDemo) {
      try { source = await createImageBitmap(blob, { resizeWidth: width, resizeHeight: height, resizeQuality: 'high' }); }
      catch (cause) {
        signal.throwIfAborted();
        source = await loadImage(blob, signal);
      }
    } else source = await loadImage(blob, signal);
    signal.throwIfAborted();
    canvas.width = width; canvas.height = height;
    const context = canvas.getContext('2d');
    if (!context) throw new Error('Thumbnail drawing is unavailable.');
    context.drawImage(source, 0, 0, width, height);
    const thumbnail = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(value => value ? resolve(value) : reject(new Error('Thumbnail encoding failed.')), 'image/webp', 0.8);
    });
    signal.throwIfAborted();
    return thumbnail;
  } finally {
    if (source && 'close' in source) source.close();
    else if (source) source.src = '';
    canvas.width = 0; canvas.height = 0;
  }
}
