/** This module runs in a worker. Originals are structured-cloned as Blobs, not JSON buffers. */
self.onmessage = async ({ data }: MessageEvent<{ blob: Blob; width: number; height: number }>) => {
  if (typeof OffscreenCanvas === 'undefined' || typeof createImageBitmap !== 'function') {
    self.postMessage({ unsupported: true });
    return;
  }
  let bitmap: ImageBitmap | undefined;
  try {
    bitmap = await createImageBitmap(data.blob, { resizeWidth: data.width, resizeHeight: data.height, resizeQuality: 'high' });
    const canvas = new OffscreenCanvas(data.width, data.height);
    const context = canvas.getContext('2d');
    if (!context) { self.postMessage({ unsupported: true }); return; }
    context.drawImage(bitmap, 0, 0, data.width, data.height);
    self.postMessage({ blob: await canvas.convertToBlob({ type: 'image/webp', quality: .8 }) });
  } catch {
    self.postMessage({ failed: true });
  } finally { bitmap?.close(); }
};
