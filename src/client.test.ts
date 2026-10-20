// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ComfyEvent } from './types';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(), isTauri: vi.fn(), listen: vi.fn(), readAsset: vi.fn(), cacheAsset: vi.fn(), removeAsset: vi.fn(),
  createThumbnail: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke, isTauri: mocks.isTauri }));
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }));
vi.mock('./cache', () => ({ readAsset: mocks.readAsset, cacheAsset: mocks.cacheAsset, removeAsset: mocks.removeAsset }));
vi.mock('./thumbnails', async original => ({
  ...await original<typeof import('./thumbnails')>(), createThumbnail: mocks.createThumbnail,
}));

const asset = { filename: 'test.png', subfolder: '', type: 'output' };
const server = 'http://server.test:8188';
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(yes => { resolve = yes; });
  return { promise, resolve };
};
const flush = async () => { for (let index = 0; index < 10; index++) await Promise.resolve(); };

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  mocks.isTauri.mockReturnValue(false);
  mocks.readAsset.mockResolvedValue(undefined);
  mocks.cacheAsset.mockResolvedValue(undefined);
  mocks.removeAsset.mockResolvedValue(undefined);
  mocks.createThumbnail.mockResolvedValue(new Blob(['thumbnail'], { type: 'image/webp' }));
});
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

describe('socket lifetime', () => {
  it('filters malformed native events before invoking application handlers', async () => {
    mocks.isTauri.mockReturnValue(true);
    const unlisten = vi.fn();
    mocks.listen.mockResolvedValue(unlisten);
    mocks.invoke.mockResolvedValue(undefined);
    const { subscribe } = await import('./client');
    const onEvent = vi.fn();
    const cleanup = await subscribe(server, 'client', onEvent);
    const callback = mocks.listen.mock.calls[0][1];
    const subscriptionId = mocks.invoke.mock.calls.find(([command]) => command === 'connect_socket')?.[1].subscriptionId;
    const emit = (event: unknown) => callback({ payload: { serverUrl: server, subscriptionId, event } });
    for (const event of [null, [], 'text', {}, { type: 'status', data: null }, { type: 'status', data: [] }]) emit(event);
    expect(onEvent).not.toHaveBeenCalled();
    const valid: ComfyEvent = { type: 'status', data: {} };
    emit(valid);
    expect(onEvent).toHaveBeenCalledExactlyOnceWith(valid);
    cleanup();
  });

  it('disconnects an aborted native subscription even when connect finishes after abort', async () => {
    mocks.isTauri.mockReturnValue(true);
    const pending = deferred<void>();
    const unlisten = vi.fn();
    mocks.listen.mockResolvedValue(unlisten);
    mocks.invoke.mockImplementation((command: string) => command === 'connect_socket' ? pending.promise : Promise.resolve());
    const { subscribe } = await import('./client');
    const controller = new AbortController();
    const subscription = subscribe(server, 'client', vi.fn(), controller.signal);
    await Promise.resolve();
    expect(mocks.invoke).toHaveBeenCalledWith('connect_socket', expect.anything());
    controller.abort();
    expect(unlisten).toHaveBeenCalledTimes(1);
    pending.resolve();
    const cleanup = await subscription;
    cleanup();
    expect(unlisten).toHaveBeenCalledTimes(1);
    expect(mocks.invoke.mock.calls.filter(([command]) => command === 'disconnect_socket')).toHaveLength(2);
  });

  it('does not open a native socket after abort during listener registration', async () => {
    mocks.isTauri.mockReturnValue(true);
    const pending = deferred<() => void>();
    mocks.listen.mockReturnValue(pending.promise);
    const { subscribe } = await import('./client');
    const controller = new AbortController();
    const subscription = subscribe(server, 'client', vi.fn(), controller.signal);
    controller.abort();
    const unlisten = vi.fn();
    pending.resolve(unlisten);
    await subscription;
    expect(unlisten).toHaveBeenCalledOnce();
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('honors abort in the dev socket and never reconnects afterward', async () => {
    vi.useFakeTimers();
    const sockets: FakeSocket[] = [];
    class FakeSocket {
      onmessage?: (event: { data: string }) => void;
      onclose?: () => void;
      close = vi.fn(() => this.onclose?.());
      constructor() { sockets.push(this); }
    }
    vi.stubGlobal('WebSocket', FakeSocket);
    const { subscribe } = await import('./client');
    const controller = new AbortController();
    await subscribe(server, 'client', vi.fn(), controller.signal);
    controller.abort();
    vi.advanceTimersByTime(30000);
    expect(sockets).toHaveLength(1);
    expect(sockets[0].close).toHaveBeenCalledOnce();
  });

  it('ignores malformed websocket data and closes permanently on authentication denial', async () => {
    vi.useFakeTimers();
    const sockets: FakeSocket[] = [];
    class FakeSocket {
      onmessage?: (event: { data: string }) => void;
      onclose?: () => void;
      close = vi.fn(() => this.onclose?.());
      constructor() { sockets.push(this); }
    }
    vi.stubGlobal('WebSocket', FakeSocket);
    const { subscribe } = await import('./client');
    const onEvent = vi.fn();
    await subscribe(server, 'client', onEvent);
    expect(() => sockets[0].onmessage?.({ data: '{broken' })).not.toThrow();
    sockets[0].onmessage?.({ data: 'null' });
    for (const value of [[], 'text', {}, { type: 'status', data: null }, { type: 'status', data: [] }]) {
      sockets[0].onmessage?.({ data: JSON.stringify(value) });
    }
    const denied: ComfyEvent = { type: 'connection', data: { state: 'denied' } };
    sockets[0].onmessage?.({ data: JSON.stringify(denied) });
    vi.advanceTimersByTime(30000);
    expect(onEvent).toHaveBeenCalledExactlyOnceWith(denied);
    expect(sockets).toHaveLength(1);
    expect(sockets[0].close).toHaveBeenCalledOnce();
  });
});

describe('asset transfers', () => {
  it('saves offline cached originals as raw binary IPC without expanding a numeric JSON array', async () => {
    mocks.isTauri.mockReturnValue(true);
    const blob = new Blob(['cached image']);
    mocks.readAsset.mockResolvedValue(blob);
    mocks.invoke.mockResolvedValue(true);
    const { downloadAsset } = await import('./client');
    await downloadAsset(server, { ...asset, filename: '日本語 image.png' }, 256);
    const [command, body, options] = mocks.invoke.mock.calls[0];
    expect(command).toBe('save_blob');
    expect(body).toBeInstanceOf(ArrayBuffer);
    expect(new TextDecoder().decode(body)).toBe('cached image');
    expect(options.headers['x-comfy-filename']).toBe(encodeURIComponent('日本語 image.png'));
    expect(mocks.invoke.mock.calls).toHaveLength(1);
  });

  it('exports JSON over the same bounded binary save interface', async () => {
    mocks.isTauri.mockReturnValue(true);
    mocks.invoke.mockResolvedValue(true);
    const { exportJson } = await import('./client');
    await exportJson('Test', { prompt: 'synthetic' });
    expect(mocks.invoke.mock.calls[0][0]).toBe('save_blob');
    expect(mocks.invoke.mock.calls[0][1]).toBeInstanceOf(ArrayBuffer);
  });

  it('shares a download for concurrent views of the same original', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response('image'));
    vi.stubGlobal('fetch', fetch);
    const { getAsset } = await import('./client');
    const [first, second] = await Promise.all([getAsset(server, asset), getAsset(server, asset)]);
    expect(first).toBe(second);
    expect(fetch).toHaveBeenCalledOnce();
    expect(mocks.cacheAsset).toHaveBeenCalledOnce();
  });

  it('does not reuse originals or thumbnails from another run with the same output filename', async () => {
    const { assetKey, getAsset, getThumbnail } = await import('./client');
    const { thumbnailKey } = await import('./thumbnails');
    const old = { ...asset, revision: 'old-run' };
    const current = { ...asset, revision: 'current-run' };
    const cached = new Map([
      [assetKey(server, old), new Blob(['old image'])],
      [thumbnailKey(assetKey(server, old)), new Blob(['old thumbnail'])],
    ]);
    mocks.readAsset.mockImplementation(async (key: string) => cached.get(key));
    const fetch = vi.fn().mockImplementation(async () => new Response('current image'));
    vi.stubGlobal('fetch', fetch);
    expect(await (await getAsset(server, old)).text()).toBe('old image');
    expect(await (await getThumbnail(server, old)).text()).toBe('old thumbnail');
    expect(await (await getAsset(server, current)).text()).toBe('current image');
    expect(await (await getThumbnail(server, current)).text()).toBe('thumbnail');
    expect(mocks.createThumbnail).toHaveBeenCalledOnce();
    expect(await mocks.createThumbnail.mock.calls[0][0].text()).toBe('current image');
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('does not recache an original deleted while its download was in flight', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValue(pending.promise);
    vi.stubGlobal('fetch', fetch);
    const { getAsset, forgetAsset } = await import('./client');
    const original = getAsset(server, asset);
    const cancelled = expect(original).rejects.toMatchObject({ name: 'AbortError' });
    await flush();
    expect(fetch).toHaveBeenCalledOnce();
    await forgetAsset(server, asset);
    pending.resolve(new Response('image'));
    await cancelled;
    await flush();
    expect(mocks.removeAsset).toHaveBeenCalledTimes(2);
    expect(mocks.cacheAsset).not.toHaveBeenCalled();
  });

  it('cancels one view without aborting a shared transfer that another view still needs', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValue(pending.promise);
    vi.stubGlobal('fetch', fetch);
    const { getAsset } = await import('./client');
    const first = new AbortController();
    const second = new AbortController();
    const firstRead = getAsset(server, asset, 256, first.signal);
    const cancelled = expect(firstRead).rejects.toMatchObject({ name: 'AbortError' });
    const secondRead = getAsset(server, asset, 256, second.signal);
    await flush();
    first.abort();
    await cancelled;
    expect(fetch.mock.calls[0][1].signal.aborted).toBe(false);
    pending.resolve(new Response('image'));
    expect((await secondRead).size).toBe(5);
    expect(fetch).toHaveBeenCalledOnce();
  });

  it('aborts the browser fetch only when its last caller leaves and allows a fresh request afterward', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValueOnce(pending.promise).mockResolvedValueOnce(new Response('new'));
    vi.stubGlobal('fetch', fetch);
    const { getAsset } = await import('./client');
    const controller = new AbortController();
    const original = getAsset(server, asset, 256, controller.signal);
    const cancelled = expect(original).rejects.toMatchObject({ name: 'AbortError' });
    await flush();
    controller.abort();
    await cancelled;
    expect(fetch.mock.calls[0][1].signal.aborted).toBe(true);
    expect((await getAsset(server, asset)).size).toBe(3);
    pending.resolve(new Response('old'));
    await flush();
    expect(mocks.cacheAsset).toHaveBeenCalledTimes(1);
  });

  it('sends a native transfer id and cancels that pending command after its last caller aborts', async () => {
    mocks.isTauri.mockReturnValue(true);
    const pending = deferred<ArrayBuffer>();
    mocks.invoke.mockImplementation((command: string) => command === 'fetch_asset' ? pending.promise : Promise.resolve());
    const { getAsset } = await import('./client');
    const controller = new AbortController();
    const original = getAsset(server, asset, 256, controller.signal);
    const cancelled = expect(original).rejects.toMatchObject({ name: 'AbortError' });
    await flush();
    const transferId = mocks.invoke.mock.calls[0][1].transferId;
    expect(transferId).toEqual(expect.any(String));
    controller.abort();
    await cancelled;
    expect(mocks.invoke).toHaveBeenCalledWith('cancel_asset', { transferId });
    pending.resolve(new ArrayBuffer(4));
    await flush();
    expect(mocks.cacheAsset).not.toHaveBeenCalled();
  });

  it('does not send cancellation tombstones for a native command already completed', async () => {
    mocks.isTauri.mockReturnValue(true);
    mocks.invoke.mockResolvedValue(new ArrayBuffer(4));
    const { getAsset } = await import('./client');
    const controller = new AbortController();
    await getAsset(server, asset, 256, controller.signal);
    controller.abort();
    expect(mocks.invoke.mock.calls.map(([command]) => command)).toEqual(['fetch_asset']);
  });

  it('does not start a transfer whose view was already disposed', async () => {
    const fetch = vi.fn();
    vi.stubGlobal('fetch', fetch);
    const { getAsset } = await import('./client');
    const controller = new AbortController();
    controller.abort();
    await expect(getAsset(server, asset, 256, controller.signal)).rejects.toMatchObject({ name: 'AbortError' });
    expect(fetch).not.toHaveBeenCalled();
    expect(mocks.readAsset).not.toHaveBeenCalled();
  });

  it('bounds a response before reading an announced oversized original', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response('', { headers: { 'Content-Length': String(128 * 1024 * 1024 + 1) } }));
    vi.stubGlobal('fetch', fetch);
    const { getAsset } = await import('./client');
    await expect(getAsset(server, asset)).rejects.toThrow('Use Download original');
    expect(mocks.cacheAsset).not.toHaveBeenCalled();
  });

  it('also bounds an oversized response without a Content-Length header', async () => {
    const chunk = new Uint8Array(1);
    Object.defineProperty(chunk, 'byteLength', { value: 128 * 1024 * 1024 + 1 });
    const cancel = vi.fn().mockResolvedValue(undefined);
    const reader = { read: vi.fn().mockResolvedValue({ value: chunk, done: false }), cancel, releaseLock: vi.fn() };
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ headers: new Headers(), body: { getReader: () => reader }, ok: true }));
    const { getAsset } = await import('./client');
    await expect(getAsset(server, asset)).rejects.toThrow('128 MiB');
    expect(cancel).toHaveBeenCalledOnce();
  });

  it('reuses a cached thumbnail without reading or downloading its original', async () => {
    const preview = new Blob(['small']);
    mocks.readAsset.mockImplementation(async (key: string) => key.startsWith('thumbnail:') ? preview : undefined);
    const fetch = vi.fn();
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail } = await import('./client');
    expect(await getThumbnail(server, asset)).toBe(preview);
    expect(fetch).not.toHaveBeenCalled();
    expect(mocks.createThumbnail).not.toHaveBeenCalled();
    expect(mocks.readAsset).toHaveBeenCalledOnce();
  });

  it('caches generated thumbnails separately and never removes the cached original', async () => {
    const original = new Blob(['original']);
    mocks.readAsset.mockImplementation(async (key: string) => key.startsWith('thumbnail:') ? undefined : original);
    const { getThumbnail, assetKey } = await import('./client');
    expect((await getThumbnail(server, asset)).size).toBe(9);
    expect(mocks.createThumbnail).toHaveBeenCalledWith(original, expect.any(AbortSignal), false);
    expect(mocks.cacheAsset).toHaveBeenCalledWith(expect.stringContaining(`thumbnail:v1:384|${assetKey(server, asset)}`), expect.any(Blob), 256);
    expect(mocks.removeAsset).not.toHaveBeenCalled();
  });

  it('bounds the entire cold-thumbnail pipeline before downloading originals', async () => {
    const pending = deferred<Blob>();
    mocks.createThumbnail.mockReturnValue(pending.promise);
    const fetch = vi.fn().mockImplementation(async () => new Response('original'));
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail } = await import('./client');
    const controllers = Array.from({ length: 20 }, () => new AbortController());
    const reads = controllers.map((controller, index) => getThumbnail(server, { ...asset, filename: `${index}.png` }, 256, controller.signal));
    const cancelled = Promise.allSettled(reads);
    await vi.waitFor(() => expect(mocks.createThumbnail).toHaveBeenCalledTimes(2));
    expect(fetch).toHaveBeenCalledTimes(2);
    controllers.forEach(controller => controller.abort());
    pending.resolve(new Blob(['small']));
    expect((await cancelled).every(result => result.status === 'rejected')).toBe(true);
    expect(mocks.cacheAsset).not.toHaveBeenCalled();
  });

  it('caches only the small gallery thumbnail and reuses it in memory on the next visit', async () => {
    const fetch = vi.fn().mockImplementation(async () => new Response('original'));
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail } = await import('./client');
    await getThumbnail(server, asset);
    expect(mocks.cacheAsset).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('thumbnail:'), expect.any(Blob), 256);
    mocks.readAsset.mockClear();
    await getThumbnail(server, asset);
    expect(mocks.readAsset).not.toHaveBeenCalled();
    expect(fetch).toHaveBeenCalledOnce();
  });

  it('still caches a viewed original when its download was initiated by the gallery first', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValue(pending.promise);
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail, getAsset, assetKey } = await import('./client');
    const tile = getThumbnail(server, asset);
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledOnce());
    const detail = getAsset(server, asset);
    await flush();
    pending.resolve(new Response('original'));
    await Promise.all([tile, detail]);
    expect(fetch).toHaveBeenCalledOnce();
    expect(mocks.cacheAsset).toHaveBeenCalledWith(assetKey(server, asset), expect.any(Blob), 256);
  });

  it('invalidates warm thumbnail memory when deleting the file', async () => {
    const fetch = vi.fn().mockImplementation(async () => new Response('original'));
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail, forgetAsset } = await import('./client');
    await getThumbnail(server, asset);
    await forgetAsset(server, asset);
    await getThumbnail(server, asset);
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('shares thumbnail generation and cancels its original download only after the last tile leaves', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValue(pending.promise);
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail } = await import('./client');
    const first = new AbortController();
    const second = new AbortController();
    const one = getThumbnail(server, asset, 256, first.signal);
    const two = getThumbnail(server, asset, 256, second.signal);
    const cancelledOne = expect(one).rejects.toMatchObject({ name: 'AbortError' });
    const cancelledTwo = expect(two).rejects.toMatchObject({ name: 'AbortError' });
    await flush();
    first.abort();
    await cancelledOne;
    expect(fetch.mock.calls[0][1].signal.aborted).toBe(false);
    second.abort();
    await cancelledTwo;
    expect(fetch.mock.calls[0][1].signal.aborted).toBe(true);
    pending.resolve(new Response('original'));
    await flush();
    expect(mocks.createThumbnail).not.toHaveBeenCalled();
  });

  it('keeps a shared original alive when its thumbnail is cancelled but the detail view remains', async () => {
    const pending = deferred<Response>();
    const fetch = vi.fn().mockReturnValue(pending.promise);
    vi.stubGlobal('fetch', fetch);
    const { getThumbnail, getAsset, assetKey } = await import('./client');
    const controller = new AbortController();
    const tile = getThumbnail(server, asset, 256, controller.signal);
    const cancelled = expect(tile).rejects.toMatchObject({ name: 'AbortError' });
    const detail = getAsset(server, asset);
    await flush();
    controller.abort();
    await cancelled;
    expect(fetch.mock.calls[0][1].signal.aborted).toBe(false);
    pending.resolve(new Response('original'));
    expect((await detail).size).toBe(8);
    expect(fetch).toHaveBeenCalledOnce();
    expect(mocks.cacheAsset).toHaveBeenCalledWith(assetKey(server, asset), expect.any(Blob), 256);
    expect(mocks.removeAsset).not.toHaveBeenCalled();
  });

  it('does not delete a cached original just because a caller leaves while the cache write finishes', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('original')));
    const pending = deferred<void>();
    mocks.cacheAsset.mockReturnValue(pending.promise);
    const { getAsset } = await import('./client');
    const controller = new AbortController();
    const original = getAsset(server, asset, 256, controller.signal);
    const cancelled = expect(original).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(mocks.cacheAsset).toHaveBeenCalledOnce());
    controller.abort();
    await cancelled;
    pending.resolve();
    await flush();
    expect(mocks.removeAsset).not.toHaveBeenCalled();
  });

  it('rejects oversized uploads before reading a file into a native IPC byte array', async () => {
    mocks.isTauri.mockReturnValue(true);
    const { uploadImage } = await import('./client');
    const file = new File(['image'], 'large.png');
    Object.defineProperty(file, 'size', { value: 64 * 1024 * 1024 + 1 });
    const read = vi.spyOn(file, 'arrayBuffer');
    await expect(uploadImage(server, file)).rejects.toThrow('64 MiB maximum');
    expect(read).not.toHaveBeenCalled();
    expect(mocks.invoke).not.toHaveBeenCalled();
  });
});
