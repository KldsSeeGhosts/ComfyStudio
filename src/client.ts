import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Asset, ComfyEvent, Json, ServiceAction } from './types';
import { cacheAsset, readAsset, removeAsset } from './cache';
import { DEMO_SERVER, demoBlob } from './demo';
import { TransferPool, TransferSlots } from './assetTransfers';
import { createThumbnail, thumbnailKey } from './thumbnails';
import { thumbnailMemory } from './thumbnailMemory';

export const native = typeof window !== 'undefined' && isTauri();
export function normalizeServer(value: string) {
  const url = new URL(value.trim());
  if (!['http:', 'https:'].includes(url.protocol)) throw new Error('Use a complete HTTP or HTTPS server URL.');
  if (url.username || url.password) throw new Error('Do not put credentials in the server URL.');
  if (url.search || url.hash) throw new Error('Remove the query and fragment from the server URL.');
  return url.toString().replace(/\/$/, '');
}

export async function request<T>(server: string, path: string, method = 'GET', body?: unknown): Promise<T> {
  if (native) return invoke<T>('comfy_request', { server, path, method, body: body ?? null });
  if (!import.meta.env.DEV) throw new Error('Run the installed desktop application to connect to ComfyUI.');
  const response = await fetch('/__comfy/request', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ server, path, method, body }),
    signal: AbortSignal.timeout(65000),
  });
  const text = await response.text();
  let value: Record<string, unknown>;
  try { value = JSON.parse(text); } catch { value = { message: text }; }
  if ([401, 403].includes(response.status)) throw new Error('Authentication denied. Check the server access policy; automatic retries are stopped.');
  if (!response.ok) throw new Error(JSON.stringify({ ...(typeof value.error === 'string' ? { message: value.error } : {}), ...value, status: response.status }));
  return value as T;
}

/** The HTTP status of a failed request, when the server reported one. */
export function httpStatus(error: unknown): number | undefined {
  try {
    const status = JSON.parse(error instanceof Error ? error.message : String(error)).status;
    return typeof status === 'number' ? status : undefined;
  } catch { return undefined; }
}

/** The error code a server reported in a failed request, such as the helper's `missing`. */
export function errorCode(error: unknown): string | undefined {
  try {
    const code = JSON.parse(error instanceof Error ? error.message : String(error)).code;
    return typeof code === 'string' ? code : undefined;
  } catch { return undefined; }
}

/** Whether the server has the Comfy Studio helper node, which can delete files the studio generated. */
export async function fetchHelperStatus(server: string): Promise<boolean> {
  try {
    const status = await request<{ delete?: boolean }>(server, '/comfy-studio/status');
    return status.delete === true;
  } catch (cause) {
    if (httpStatus(cause) === 404) return false;
    throw cause;
  }
}

/** Deletes one generated file on the server. A file that is already gone counts as deleted. */
export async function deleteServerFile(server: string, asset: Asset, promptId: string): Promise<void> {
  try {
    await request(server, '/comfy-studio/delete', 'POST', {
      filename: asset.filename, subfolder: asset.subfolder, type: asset.type, prompt_id: promptId,
    });
  } catch (cause) {
    if (httpStatus(cause) === 404 && errorCode(cause) === 'missing') return;
    throw cause;
  }
}

/** Runs one systemctl action for the server's ComfyUI service over SSH. `status` resolves to the service state. */
export async function serviceControl(ssh: string, service: string, action: ServiceAction): Promise<string> {
  if (native) return invoke<string>('server_service', { ssh, service, action });
  if (!import.meta.env.DEV) throw new Error('Run the installed desktop application to control the server.');
  const response = await fetch('/__comfy/service', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ssh, service, action }), signal: AbortSignal.timeout(125000),
  });
  const value = await response.json() as { state?: string; error?: string };
  if (!response.ok) throw new Error(value.error ?? 'The service action failed.');
  return value.state ?? action;
}

/** The Danbooru tag list from the server's Autocomplete-Plus node, or null when that node is not installed. */
export async function fetchTagCsv(server: string): Promise<string | null> {
  try {
    const body = await request<{ message?: string }>(server, '/autocomplete-plus/csv/danbooru/tags/base');
    return typeof body.message === 'string' ? body.message : null;
  } catch (cause) {
    if (httpStatus(cause) === 404) return null;
    throw cause;
  }
}

export async function uploadImage(server: string, file: File): Promise<{ name: string; subfolder: string }> {
  if (file.size > 64 * 1024 * 1024) throw new Error('This reference image is too large to upload (64 MiB maximum).');
  if (native) return invoke('upload_image', {
    server, filename: file.name, mime: file.type || 'application/octet-stream',
    bytes: Array.from(new Uint8Array(await file.arrayBuffer())),
  });
  const form = new FormData();
  form.append('image', file);
  form.append('type', 'input');
  const response = await fetch(`/__comfy/upload?server=${encodeURIComponent(server)}`, {
    method: 'POST', body: form, signal: AbortSignal.timeout(65000),
  });
  const value = await response.json();
  if (!response.ok) throw new Error(JSON.stringify(value));
  return value;
}

export const assetKey = (server: string, asset: Asset) =>
  `${server}|${asset.type}|${asset.subfolder}/${asset.filename}|${asset.revision ?? ''}`;

function mimeFor(filename: string) {
  const extension = filename.split('.').pop()?.toLowerCase() ?? '';
  return ({ png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp',
    svg: 'image/svg+xml', gif: 'image/gif', mp4: 'video/mp4', webm: 'video/webm',
    mov: 'video/quicktime', wav: 'audio/wav', mp3: 'audio/mpeg', flac: 'audio/flac', ogg: 'audio/ogg'
  } as Record<string, string>)[extension] ?? 'application/octet-stream';
}

export const MAX_ASSET_BYTES = 128 * 1024 * 1024;
const oversizedAsset = () => new Error('This original is too large to display (128 MiB maximum). Use Download original to save it without loading it into the viewer.');
const inFlight = new TransferPool<{ blob: Blob; cached: boolean }>();
const viewedAssets = new TransferPool<Blob>();
const thumbnails = new TransferPool<Blob>();
const downloadSlots = new TransferSlots(3);
const thumbnailSlots = new TransferSlots(2);

/** Bound streaming responses even when the server omits or misreports Content-Length. */
async function responseBlob(response: Response, signal: AbortSignal): Promise<Blob> {
  if (Number(response.headers.get('content-length')) > MAX_ASSET_BYTES) {
    await response.body?.cancel().catch(() => undefined);
    throw oversizedAsset();
  }
  if (!response.body) return new Blob([], { type: response.headers.get('content-type') ?? '' });
  const reader = response.body.getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let bytes = 0;
  try {
    while (true) {
      signal.throwIfAborted();
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      if (bytes > MAX_ASSET_BYTES) throw oversizedAsset();
      chunks.push(value);
    }
    return new Blob(chunks, { type: response.headers.get('content-type') ?? '' });
  } finally {
    await reader.cancel().catch(() => undefined);
    reader.releaseLock();
  }
}

async function loadAsset(server: string, asset: Asset, signal?: AbortSignal) {
  const key = assetKey(server, asset);
  return inFlight.run(key, async transferSignal => {
    if (server === DEMO_SERVER) return { blob: demoBlob(asset), cached: true };
    let cached: Blob | undefined;
    try { cached = await readAsset(key); } catch { /* Cache failure must not block the original. */ }
    transferSignal.throwIfAborted();
    if (cached) {
      if (cached.size > MAX_ASSET_BYTES) throw oversizedAsset();
      return { blob: cached, cached: true };
    }
    return downloadSlots.run(transferSignal, async () => {
      let blob: Blob;
      if (native) {
        const transferId = crypto.randomUUID();
        const cancel = () => { void invoke('cancel_asset', { transferId }).catch(() => undefined); };
        transferSignal.addEventListener('abort', cancel, { once: true });
        try {
          const data = await invoke<ArrayBuffer>('fetch_asset', { server, asset, transferId });
          transferSignal.throwIfAborted();
          blob = new Blob([data], { type: mimeFor(asset.filename) });
        } finally { transferSignal.removeEventListener('abort', cancel); }
      } else {
        const query = new URLSearchParams({ server, filename: asset.filename, subfolder: asset.subfolder, type: asset.type });
        const timeout = AbortSignal.timeout(65000);
        const response = await fetch(`/__comfy/asset?${query}`, { signal: AbortSignal.any([transferSignal, timeout]) });
        if (!response.ok) throw new Error('The original is unavailable. Start the server or restore its output file.');
        blob = await responseBlob(response, transferSignal);
      }
      transferSignal.throwIfAborted();
      if (blob.size > MAX_ASSET_BYTES) throw oversizedAsset();
      return { blob, cached: false };
    });
  }, signal);
}

/** Only explicitly viewed originals enter the disk cache, not every gallery source. */
export function getAsset(server: string, asset: Asset, cacheMb = 256, signal?: AbortSignal): Promise<Blob> {
  const key = assetKey(server, asset);
  return viewedAssets.run(key, async transferSignal => {
    const loaded = await loadAsset(server, asset, transferSignal);
    transferSignal.throwIfAborted();
    if (!loaded.cached) {
      try { await cacheAsset(key, loaded.blob, cacheMb); } catch { /* Disk cache is best effort. */ }
    }
    transferSignal.throwIfAborted();
    return loaded.blob;
  }, signal);
}

/** Gallery tiles reuse small disk-cached previews, without changing or removing originals. */
export async function getThumbnail(server: string, asset: Asset, cacheMb = 256, signal?: AbortSignal): Promise<Blob> {
  const key = thumbnailKey(assetKey(server, asset));
  signal?.throwIfAborted();
  const warm = thumbnailMemory.get(key);
  if (warm && cacheMb > 0) return warm;
  return thumbnails.run(key, async transferSignal => {
    let cached: Blob | undefined;
    try { cached = await readAsset(key); } catch { /* A thumbnail can be rebuilt if the cache is unavailable. */ }
    transferSignal.throwIfAborted();
    if (cached) {
      if (cacheMb > 0) thumbnailMemory.put(key, cached);
      return cached;
    }
    // Admit the entire pipeline, not just decoding. Otherwise downloads race ahead
    // and dozens of full-resolution originals wait in memory for a decode slot.
    return thumbnailSlots.run(transferSignal, async () => {
      const { blob: original } = await loadAsset(server, asset, transferSignal);
      const blob = await createThumbnail(original, transferSignal, server === DEMO_SERVER);
      transferSignal.throwIfAborted();
      try { await cacheAsset(key, blob, cacheMb); } catch { /* Thumbnails also work without disk cache. */ }
      transferSignal.throwIfAborted();
      if (cacheMb > 0) thumbnailMemory.put(key, blob);
      return blob;
    });
  }, signal);
}

/** A download that was already in flight must not put a deleted file back in the disk cache. */
export async function forgetAsset(server: string, asset: Asset) {
  const key = assetKey(server, asset);
  inFlight.cancel(key);
  viewedAssets.cancel(key);
  thumbnails.cancel(thumbnailKey(key));
  thumbnailMemory.delete(thumbnailKey(key));
  await Promise.all([removeAsset(key), removeAsset(thumbnailKey(key))]);
}

export async function downloadAsset(server: string, asset: Asset, cacheMb: number) {
  // Cached originals remain downloadable while the server is offline.
  let cached: Blob | undefined;
  try { cached = await readAsset(assetKey(server, asset)); } catch { /* Use the native download when unavailable. */ }
  if (native && (!cached || cached.size > MAX_ASSET_BYTES) && server !== DEMO_SERVER) return invoke<boolean>('download_asset', { server, asset });
  if (!native && (!cached || cached.size > MAX_ASSET_BYTES) && server !== DEMO_SERVER) {
    const query = new URLSearchParams({ server, filename: asset.filename, subfolder: asset.subfolder, type: asset.type, download: '1' });
    const anchor = document.createElement('a');
    anchor.href = `/__comfy/asset?${query}`;
    anchor.download = asset.filename;
    anchor.click();
    return true;
  }
  const blob = cached ?? await getAsset(server, asset, cacheMb);
  if (native) return invoke<boolean>('save_blob', await blob.arrayBuffer(), {
    headers: { 'x-comfy-filename': encodeURIComponent(asset.filename) },
  });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url; anchor.download = asset.filename; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return true;
}

function isComfyEvent(value: unknown): value is ComfyEvent {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const event = value as Partial<ComfyEvent>;
  return typeof event.type === 'string' && event.data !== null && typeof event.data === 'object'
    && !Array.isArray(event.data);
}

export async function subscribe(
  server: string, clientId: string, onEvent: (event: ComfyEvent) => void, signal?: AbortSignal,
): Promise<() => void> {
  if (signal?.aborted) return () => undefined;
  if (native) {
    const subscriptionId = crypto.randomUUID();
    const unlisten = await listen<{ serverUrl: string; subscriptionId: string; event: ComfyEvent }>('comfy-event', ({ payload }) => {
      if (payload.serverUrl === server && payload.subscriptionId === subscriptionId && isComfyEvent(payload.event)) onEvent(payload.event);
    });
    if (signal?.aborted) { unlisten(); return () => undefined; }
    let stopped = false;
    const disconnect = () => { void invoke('disconnect_socket', { subscriptionId }).catch(() => undefined); };
    const cleanup = () => {
      if (stopped) return;
      stopped = true;
      signal?.removeEventListener('abort', cleanup);
      unlisten();
      disconnect();
    };
    signal?.addEventListener('abort', cleanup, { once: true });
    try {
      await invoke('connect_socket', { server, clientId, subscriptionId });
      // Abort may have arrived before the native command registered this subscription.
      if (stopped) disconnect();
    } catch (error) {
      cleanup();
      if (!signal?.aborted) throw error;
    }
    return cleanup;
  }
  let stopped = false;
  let socket: WebSocket | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let delay = 1000;
  const cleanup = () => {
    stopped = true;
    signal?.removeEventListener('abort', cleanup);
    clearTimeout(timer);
    socket?.close();
  };
  signal?.addEventListener('abort', cleanup, { once: true });
  const connect = () => {
    if (stopped) return;
    const url = new URL('/__comfy/ws', location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    url.searchParams.set('server', server); url.searchParams.set('clientId', clientId);
    socket = new WebSocket(url);
    socket.onmessage = event => {
      if (stopped || typeof event.data !== 'string') return;
      let data: ComfyEvent;
      try { data = JSON.parse(event.data) as ComfyEvent; } catch { return; }
      if (!isComfyEvent(data)) return;
      if (data.type === 'connection' && data.data.state === 'connected') delay = 1000;
      if (data.type === 'connection' && data.data.state === 'denied') cleanup();
      onEvent(data);
    };
    socket.onclose = () => {
      if (stopped) return;
      onEvent({ type: 'connection', data: { state: 'reconnecting' } });
      timer = setTimeout(connect, delay);
      delay = Math.min(delay * 2, 15000);
    };
  };
  connect();
  return cleanup;
}

export async function exportJson(name: string, value: Json | unknown) {
  const blob = new Blob([JSON.stringify(value, null, 2)], { type: 'application/json' });
  const filename = `${name.replace(/[^a-zA-Z0-9_-]/g, '_')}.json`;
  if (native) {
    await invoke<boolean>('save_blob', await blob.arrayBuffer(), {
      headers: { 'x-comfy-filename': encodeURIComponent(filename) },
    });
    return;
  }
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url; anchor.download = filename; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
