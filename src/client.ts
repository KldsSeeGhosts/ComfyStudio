import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Asset, ComfyEvent, Json, ServiceAction } from './types';
import { cacheAsset, readAsset } from './cache';
import { DEMO_SERVER, demoBlob } from './demo';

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
  if (native) return invoke('upload_image', {
    server, filename: file.name, mime: file.type || 'application/octet-stream',
    bytes: Array.from(new Uint8Array(await file.arrayBuffer())),
  });
  const form = new FormData();
  form.append('image', file);
  form.append('type', 'input');
  const response = await fetch(`/__comfy/upload?server=${encodeURIComponent(server)}`, { method: 'POST', body: form });
  const value = await response.json();
  if (!response.ok) throw new Error(JSON.stringify(value));
  return value;
}

export const assetKey = (server: string, asset: Asset) =>
  `${server}|${asset.type}|${asset.subfolder}/${asset.filename}`;

function mimeFor(filename: string) {
  const extension = filename.split('.').pop()?.toLowerCase() ?? '';
  return ({ png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp',
    svg: 'image/svg+xml', gif: 'image/gif', mp4: 'video/mp4', webm: 'video/webm',
    mov: 'video/quicktime', wav: 'audio/wav', mp3: 'audio/mpeg', flac: 'audio/flac', ogg: 'audio/ogg'
  } as Record<string, string>)[extension] ?? 'application/octet-stream';
}

const inFlight = new Map<string, Promise<Blob>>();
export async function getAsset(server: string, asset: Asset, cacheMb = 256): Promise<Blob> {
  if (server === DEMO_SERVER) return demoBlob(asset);
  const key = assetKey(server, asset);
  const existing = inFlight.get(key);
  if (existing) return existing;
  const promise = (async () => {
    let cached: Blob | undefined;
    try { cached = await readAsset(key); } catch { /* Cache failure must not block the original. */ }
    if (cached) return cached;
    let blob: Blob;
    if (native) {
      const data = await invoke<ArrayBuffer>('fetch_asset', { server, asset });
      blob = new Blob([data], { type: mimeFor(asset.filename) });
    } else {
      const query = new URLSearchParams({ server, filename: asset.filename, subfolder: asset.subfolder, type: asset.type });
      const response = await fetch(`/__comfy/asset?${query}`);
      if (!response.ok) throw new Error('The original is unavailable. Start the server or restore its output file.');
      blob = await response.blob();
    }
    try { await cacheAsset(key, blob, cacheMb); } catch { /* Originals still work if disk cache is full. */ }
    return blob;
  })();
  inFlight.set(key, promise);
  try { return await promise; } finally { inFlight.delete(key); }
}

export async function downloadAsset(server: string, asset: Asset, cacheMb: number) {
  // Cached originals remain downloadable while the server is offline.
  let cached: Blob | undefined;
  try { cached = await readAsset(assetKey(server, asset)); } catch { /* Use the native download when unavailable. */ }
  if (native && !cached && server !== DEMO_SERVER) return invoke<boolean>('download_asset', { server, asset });
  const blob = cached ?? await getAsset(server, asset, cacheMb);
  if (native) return invoke<boolean>('save_bytes', {
    filename: asset.filename, bytes: Array.from(new Uint8Array(await blob.arrayBuffer())),
  });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url; anchor.download = asset.filename; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return true;
}

export async function subscribe(
  server: string, clientId: string, onEvent: (event: ComfyEvent) => void, signal?: AbortSignal,
): Promise<() => void> {
  if (native) {
    const subscriptionId = crypto.randomUUID();
    const unlisten = await listen<{ serverUrl: string; subscriptionId: string; event: ComfyEvent }>('comfy-event', ({ payload }) => {
      if (payload.serverUrl === server && payload.subscriptionId === subscriptionId) onEvent(payload.event);
    });
    if (signal?.aborted) { unlisten(); return () => undefined; }
    try { await invoke('connect_socket', { server, clientId, subscriptionId }); }
    catch (error) { unlisten(); throw error; }
    return () => { unlisten(); void invoke('disconnect_socket', { subscriptionId }); };
  }
  let stopped = false;
  let socket: WebSocket | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let delay = 1000;
  const connect = () => {
    if (stopped) return;
    const url = new URL('/__comfy/ws', location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    url.searchParams.set('server', server); url.searchParams.set('clientId', clientId);
    socket = new WebSocket(url);
    socket.onmessage = event => {
      if (typeof event.data !== 'string') return;
      const data = JSON.parse(event.data) as ComfyEvent;
      if (data.type === 'connection' && data.data.state === 'connected') delay = 1000;
      if (data.type === 'connection' && data.data.state === 'denied') stopped = true;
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
  return () => { stopped = true; clearTimeout(timer); socket?.close(); };
}

export async function exportJson(name: string, value: Json | unknown) {
  const blob = new Blob([JSON.stringify(value, null, 2)], { type: 'application/json' });
  const filename = `${name.replace(/[^a-zA-Z0-9_-]/g, '_')}.json`;
  if (native) {
    await invoke<boolean>('save_bytes', { filename, bytes: Array.from(new Uint8Array(await blob.arrayBuffer())) });
    return;
  }
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url; anchor.download = filename; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
