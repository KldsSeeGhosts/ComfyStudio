// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createThumbnail, imageDimensions, MAX_PREVIEW_PIXELS, MAX_THUMBNAIL_PIXELS, THUMBNAIL_EDGE, validateImagePreview } from './thumbnails';

function png(width: number, height: number) {
  const bytes = new Uint8Array(24);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  bytes.set([0x49, 0x48, 0x44, 0x52], 12);
  const view = new DataView(bytes.buffer);
  view.setUint32(16, width); view.setUint32(20, height);
  return bytes;
}

beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: vi.fn() } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(callback => callback(new Blob(['small'], { type: 'image/webp' })));
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe('bounded thumbnail headers', () => {
  it('reads PNG, GIF and JPEG dimensions without decoding source pixels', () => {
    expect(imageDimensions(png(4096, 2048))).toEqual({ width: 4096, height: 2048 });
    const gif = new Uint8Array([71, 73, 70, 56, 57, 97, 64, 1, 200, 0]);
    expect(imageDimensions(gif)).toEqual({ width: 320, height: 200 });
    const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 2, 0xff, 0xc2, 0, 8, 8, 1, 0, 2, 0, 0]);
    expect(imageDimensions(jpeg)).toEqual({ width: 512, height: 256 });
  });

  it('reads all common WebP dimension headers', () => {
    const base = () => {
      const bytes = new Uint8Array(30);
      bytes.set(new TextEncoder().encode('RIFF'), 0);
      bytes.set(new TextEncoder().encode('WEBP'), 8);
      return bytes;
    };
    const extended = base();
    extended.set(new TextEncoder().encode('VP8X'), 12);
    extended.set([0xff, 1, 0, 0xff, 0, 0], 24);
    expect(imageDimensions(extended)).toEqual({ width: 512, height: 256 });
    const lossy = base();
    lossy.set(new TextEncoder().encode('VP8 '), 12);
    lossy.set([0x9d, 0x01, 0x2a, 0, 2, 0, 1], 23);
    expect(imageDimensions(lossy)).toEqual({ width: 512, height: 256 });
    const lossless = base();
    lossless.set(new TextEncoder().encode('VP8L'), 12);
    lossless.set([0x2f, 0xff, 0xc1, 0x3f, 0], 20);
    expect(imageDimensions(lossless)).toEqual({ width: 512, height: 256 });
  });

  it('refuses missing, truncated and vector headers instead of blindly decoding them', () => {
    expect(imageDimensions(new Uint8Array())).toBeNull();
    expect(imageDimensions(new Uint8Array([0xff, 0xd8, 0xff, 0xc0, 0xff, 0xff]))).toBeNull();
    expect(imageDimensions(new TextEncoder().encode('<svg width="1000000000" height="1000000000"/>'))).toBeNull();
  });
});

describe('full-resolution preview preflight', () => {
  it('accepts bounded raster originals but rejects oversized and unknown formats before rendering', async () => {
    await expect(validateImagePreview(new Blob([png(4096, 4096)]))).resolves.toBeUndefined();
    await expect(validateImagePreview(new Blob([png(32768, MAX_PREVIEW_PIXELS / 32768 + 1)]))).rejects.toThrow('64 megapixels');
    await expect(validateImagePreview(new Blob(['<svg/>']))).rejects.toThrow('Use Download original');
    await expect(validateImagePreview(new Blob(['<svg/>']), true)).resolves.toBeUndefined();
  });
});

describe('thumbnail rendering', () => {
  it('downscales during decode and keeps its canvas bounded to the thumbnail edge', async () => {
    const close = vi.fn();
    const bitmap = { close } as unknown as ImageBitmap;
    const decode = vi.fn().mockResolvedValue(bitmap);
    vi.stubGlobal('createImageBitmap', decode);
    let drawingSize: [number, number] | undefined;
    vi.mocked(HTMLCanvasElement.prototype.toBlob).mockImplementation(function (this: HTMLCanvasElement, callback) {
      drawingSize = [this.width, this.height];
      callback(new Blob(['small']));
    });
    const result = await createThumbnail(new Blob([png(4096, 2048)]), new AbortController().signal);
    expect(decode).toHaveBeenCalledWith(expect.any(Blob), {
      resizeWidth: THUMBNAIL_EDGE, resizeHeight: THUMBNAIL_EDGE / 2, resizeQuality: 'high',
    });
    expect(drawingSize).toEqual([384, 192]);
    expect(result.size).toBe(5);
    expect(close).toHaveBeenCalledOnce();
  });

  it('does not upscale small originals', async () => {
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue({ close: vi.fn() }));
    await createThumbnail(new Blob([png(80, 40)]), new AbortController().signal);
    expect(createImageBitmap).toHaveBeenCalledWith(expect.any(Blob), {
      resizeWidth: 80, resizeHeight: 40, resizeQuality: 'high',
    });
  });

  it('rejects a decompression-bomb-sized source before allocating its pixels', async () => {
    const decode = vi.fn();
    vi.stubGlobal('createImageBitmap', decode);
    const width = 32768;
    const height = MAX_THUMBNAIL_PIXELS / width + 1;
    await expect(createThumbnail(new Blob([png(width, height)]), new AbortController().signal)).rejects.toThrow('Open it to view the original');
    expect(decode).not.toHaveBeenCalled();
    expect(HTMLCanvasElement.prototype.getContext).not.toHaveBeenCalled();
  });

  it('closes a bitmap that finishes decoding after its caller has left', async () => {
    const controller = new AbortController();
    const close = vi.fn();
    let resolve!: (value: { close: typeof close }) => void;
    const pending = new Promise<{ close: typeof close }>(done => { resolve = done; });
    vi.stubGlobal('createImageBitmap', vi.fn().mockReturnValue(pending));
    const generating = createThumbnail(new Blob([png(1024, 1024)]), controller.signal);
    const rejected = expect(generating).rejects.toMatchObject({ name: 'AbortError' });
    for (let index = 0; index < 10; index++) await Promise.resolve();
    controller.abort();
    resolve({ close });
    await rejected;
    expect(close).toHaveBeenCalledOnce();
    expect(HTMLCanvasElement.prototype.getContext).not.toHaveBeenCalled();
  });
});
