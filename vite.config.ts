import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import { WebSocket, WebSocketServer } from 'ws';
import type { IncomingMessage } from 'node:http';
import { execFile } from 'node:child_process';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';

// Mirrors the native bridge's rules for the server's user data (see src-tauri/src/lib.rs).
const USER_DIRS = ['workflows', 'comfy-studio'];
const MAX_JSON_REQUEST_BYTES = 8 * 1024 * 1024;
const MAX_JSON_RESPONSE_BYTES = 64 * 1024 * 1024;
const MAX_UPLOAD_BYTES = 64 * 1024 * 1024;
const MAX_ASSET_BYTES = 128 * 1024 * 1024;
const ASSET_TOO_LARGE = 'This original is too large to display (128 MiB maximum). Use Download original to save it.';
const safeSegment = (part: string) => part !== '' && !part.startsWith('.') && !part.includes('\\') && !/\p{Cc}/u.test(part);
function userFile(route: string) {
  const encoded = route.startsWith('/userdata/') ? route.slice('/userdata/'.length) : '';
  if (!/^[A-Za-z0-9\-_.~%()!*']+$/.test(encoded)) return null;
  let decoded: string;
  try { decoded = decodeURIComponent(encoded); } catch { return null; }
  const [first, ...rest] = decoded.split('/');
  return Buffer.byteLength(decoded) <= 240 && decoded.endsWith('.json') && USER_DIRS.includes(first) && rest.length > 0 && rest.every(safeSegment) ? decoded : null;
}
function userListing(search: URLSearchParams) {
  const keys = [...search.keys()];
  if (new Set(keys).size !== keys.length || [...search].some(([key, value]) =>
    !['dir', 'recurse', 'full_info', 'split'].includes(key) || key !== 'dir' && !['true', 'false'].includes(value))) return false;
  const [first, ...rest] = (search.get('dir') ?? '').split('/');
  return USER_DIRS.includes(first) && rest.every(safeSegment);
}
const userWriteQuery = (search: URLSearchParams) =>
  new Set(search.keys()).size === [...search].length
    && [...search].every(([key, value]) => ['overwrite', 'full_info'].includes(key) && ['true', 'false'].includes(value));
const TAG_CSV_ROUTE = '/autocomplete-plus/csv/danbooru/tags/base';
const HELPER_STATUS_ROUTE = '/comfy-studio/status';
const HELPER_DELETE_ROUTE = '/comfy-studio/delete';
/** A helper delete names one output or temp file. */
export function helperDeleteBody(body: unknown) {
  if (!body || typeof body !== 'object' || Array.isArray(body)) return false;
  const map = body as Record<string, unknown>;
  const subfolder = map.subfolder === undefined ? '' : map.subfolder;
  const id = map.prompt_id;
  return Object.keys(map).every(key => ['filename', 'subfolder', 'type', 'prompt_id'].includes(key))
    && (map.type === 'output' || map.type === 'temp')
    && typeof map.filename === 'string' && !map.filename.includes('/') && safeSegment(map.filename)
    && typeof subfolder === 'string' && !subfolder.startsWith('/')
    && subfolder.split('/').filter(Boolean).every(safeSegment)
    && typeof id === 'string' && /^[0-9A-Za-z-]{1,64}$/.test(id);
}

function serverUrl(server: string) {
  const url = new URL(server.trim());
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash)
    throw new Error('Use a server URL without credentials, query, or fragment.');
  url.pathname = `${url.pathname.replace(/\/+$/, '')}/`;
  return url;
}

export function bridgeEndpoint(server: string, path: string, method = 'GET') {
  const url = serverUrl(server);
  if (!path.startsWith('/') || path.startsWith('//') || path.includes('\\') || path.includes('#') || /\p{Cc}/u.test(path))
    throw new Error('Invalid ComfyUI endpoint.');
  const queryAt = path.indexOf('?');
  const route = queryAt === -1 ? path : path.slice(0, queryAt);
  const search = new URLSearchParams(queryAt === -1 ? '' : path.slice(queryAt + 1));
  const allowed = method === 'POST' ? ['/prompt', '/queue', '/interrupt', '/upload/image'].includes(route)
      || path === HELPER_DELETE_ROUTE
      || (userFile(route) !== null && userWriteQuery(search))
    : method === 'GET' && (['/system_stats', '/object_info', '/history', '/queue', '/view', '/models', TAG_CSV_ROUTE].includes(route)
      || path === HELPER_STATUS_ROUTE
      || (route === '/userdata' && userListing(search))
      || /^\/models\/[A-Za-z0-9_]+$/.test(route) || /^\/history\/[A-Za-z0-9-]+$/.test(route)
      || userFile(route) !== null);
  if (!allowed) throw new Error('Unsupported studio endpoint.');
  return new URL(path.slice(1), url);
}

/** Upgrade requests bypass Vite's HTTP host middleware, so check both paths ourselves. */
export function localRequestAllowed(req: Pick<IncomingMessage, 'headers'>) {
  try {
    const host = req.headers.host;
    if (!host) return false;
    const local = new URL(`http://${host}`);
    if (!['127.0.0.1', 'localhost', '[::1]'].includes(local.hostname)) return false;
    if (!req.headers.origin) return true;
    const origin = new URL(req.headers.origin);
    return origin.origin === local.origin;
  } catch { return false; }
}

export async function readBody(req: IncomingMessage, limit: number) {
  if (Number(req.headers['content-length']) > limit) {
    req.resume();
    throw new Error('The request body is too large.');
  }
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of req.iterator({ destroyOnReturn: false })) {
    const bytes = Buffer.from(chunk);
    size += bytes.length;
    if (size > limit) { req.resume(); throw new Error('The request body is too large.'); }
    chunks.push(bytes);
  }
  return Buffer.concat(chunks, size);
}

export async function readUploadBody(req: IncomingMessage, fileLimit = MAX_UPLOAD_BYTES) {
  // The file limit excludes bounded multipart headers and the `type` field.
  const bytes = await readBody(req, fileLimit + 65536);
  const form = await new Response(bytes, {
    headers: { 'Content-Type': req.headers['content-type'] ?? 'application/octet-stream' },
  }).formData();
  const image = form.get('image');
  if (!(image instanceof Blob) || form.getAll('image').length !== 1
    || form.getAll('type').length !== 1 || form.get('type') !== 'input'
    || [...form.keys()].some(key => !['image', 'type'].includes(key))) {
    throw new Error('Upload one reference image to the input folder.');
  }
  if (image.size > fileLimit) throw new Error('This reference image is too large to upload (64 MiB maximum).');
  return bytes;
}

export async function readResponseBytes(response: Response, limit = MAX_JSON_RESPONSE_BYTES) {
  if (Number(response.headers.get('content-length')) > limit) {
    await response.body?.cancel();
    throw new Error('ComfyUI returned a response that is too large.');
  }
  if (!response.body) return Buffer.alloc(0);
  const chunks: Buffer[] = [];
  let size = 0;
  const reader = response.body.getReader();
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > limit) throw new Error('ComfyUI returned a response that is too large.');
      chunks.push(Buffer.from(value));
    }
  } catch (error) {
    await reader.cancel().catch(() => undefined);
    throw error;
  } finally {
    reader.releaseLock();
  }
  return Buffer.concat(chunks, size);
}

export function streamAssetBody(response: Response, limit = MAX_ASSET_BYTES) {
  return Readable.from((async function* () {
    if (!response.body) return;
    const reader = response.body.getReader();
    let size = 0;
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        size += value.length;
        if (size > limit) throw new Error(ASSET_TOO_LARGE);
        yield value;
      }
    } finally {
      await reader.cancel().catch(() => undefined);
      reader.releaseLock();
    }
  })());
}

/** Decodes both ComfyUI preview protocols, matching preview_event in lib.rs. */
export function previewEvent(bytes: Buffer) {
  if (bytes.length < 8) return null;
  const event = bytes.readUInt32BE(0);
  let mime: string;
  let offset: number;
  if (event === 1) {
    const format = bytes.readUInt32BE(4);
    if (![1, 2].includes(format)) return null;
    mime = format === 2 ? 'image/png' : 'image/jpeg';
    offset = 8;
  } else if (event === 4) {
    const length = bytes.readUInt32BE(4);
    if (length > bytes.length - 8) return null;
    try {
      mime = JSON.parse(bytes.subarray(8, 8 + length).toString()).image_type;
      if (!['image/png', 'image/jpeg', 'image/webp'].includes(mime)) return null;
    } catch { return null; }
    offset = 8 + length;
  } else return null;
  return { type: 'preview', data: { url: `data:${mime};base64,${bytes.subarray(offset).toString('base64')}` } };
}

// Mirrors `server_service` in lib.rs: fixed systemctl commands over the user's own SSH, never prompting.
const sshPart = (part: string) => /^[A-Za-z0-9._-]+$/.test(part) && !part.startsWith('-');
function sshTarget(value: string) {
  const target = value.trim();
  const parts = target.split('@');
  return target.length <= 253 && parts.length <= 2 && parts.every(sshPart) ? target : null;
}
const serviceUnit = (value: string) => /^[A-Za-z0-9][A-Za-z0-9@._:-]{0,127}$/.test(value.trim()) ? value.trim() : null;
function serviceCommand(action: string, unit: string) {
  if (action === 'status') return `systemctl --user is-active ${unit}`;
  return ['start', 'stop', 'restart'].includes(action) ? `systemctl --user ${action} ${unit}` : null;
}
export function serviceSshArgs(target: string, command: string) {
  return ['-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes', '-o', 'ConnectTimeout=8', target, command];
}
function runService(input: { ssh?: string; service?: string; action?: string }) {
  const target = sshTarget(String(input.ssh ?? ''));
  const unit = serviceUnit(String(input.service ?? ''));
  const action = String(input.action ?? '');
  const command = unit && serviceCommand(action, unit);
  if (!target || !command) return Promise.reject(new Error('Enter a valid SSH host, service name and action.'));
  return new Promise<string>((resolve, reject) => {
    execFile('ssh', serviceSshArgs(target, command), { timeout: 120000 }, (error, stdout, stderr) => {
      const code = error && typeof error.code === 'number' ? error.code : 0;
      if (code === 255) reject(new Error(/Host key verification failed/.test(stderr)
        ? `SSH could not verify ${target}'s host key. The studio will not bypass it.`
        : /Permission denied/.test(stderr) ? `SSH login to ${target} was refused. The studio will not retry.`
        : `Cannot reach ${target} over SSH. ${stderr.trim()}`));
      else if (action === 'status' && stdout.trim()) resolve(stdout.trim().split('\n')[0]);
      else if (error) reject(new Error(stderr.trim() || `systemctl ${action} failed.`));
      else resolve(action);
    });
  });
}

export function comfyBridge(): Plugin {
  return {
    name: 'comfy-studio-local-development-bridge',
    configureServer(vite) {
      const sockets = new WebSocketServer({ noServer: true });
      const upstreams = new Set<WebSocket>();
      vite.middlewares.use(async (req, res, next) => {
        if (!req.url?.startsWith('/__comfy/')) return next();
        // This development bridge is loopback-only and never shipped in the native app.
        if (!localRequestAllowed(req)) {
          res.statusCode = 403; res.end('Cross-origin access denied.'); return;
        }
        // Never let a remote HTML/SVG response become executable content on the local bridge origin.
        res.setHeader('Content-Security-Policy', "sandbox; default-src 'none'");
        res.setHeader('X-Content-Type-Options', 'nosniff');
        const disconnected = new AbortController();
        const cancelUpstream = () => disconnected.abort();
        res.once('close', cancelUpstream);
        req.once('aborted', cancelUpstream);
        const signal = AbortSignal.any([disconnected.signal, AbortSignal.timeout(60000)]);
        try {
          const target = new URL(req.url, 'http://localhost');
          let upstream: Response;
          let streamAsset = false;
          let downloadAsset = false;
          if (target.pathname === '/__comfy/service') {
            if (req.method !== 'POST') throw new Error('Use POST.');
            const state = await runService(JSON.parse((await readBody(req, 4096)).toString()));
            res.setHeader('Content-Type', 'application/json');
            res.end(JSON.stringify({ state }));
            return;
          }
          if (target.pathname === '/__comfy/request') {
            if (req.method !== 'POST') throw new Error('Use POST.');
            const input = JSON.parse((await readBody(req, MAX_JSON_REQUEST_BYTES + 65536)).toString());
            if (input.method === 'POST' && input.path === HELPER_DELETE_ROUTE && !helperDeleteBody(input.body))
              throw new Error('The studio can only delete one output or temp file at a time.');
            if (Buffer.byteLength(JSON.stringify(input.body ?? null)) > MAX_JSON_REQUEST_BYTES)
              throw new Error('This JSON request is too large to send to the server (8 MiB maximum).');
            upstream = await fetch(bridgeEndpoint(input.server, input.path, input.method), {
              method: input.method, headers: { 'Content-Type': 'application/json' },
              body: input.method === 'POST' ? JSON.stringify(input.body ?? {}) : undefined,
              redirect: 'error', signal,
            });
          } else if (target.pathname === '/__comfy/asset') {
            if (req.method !== 'GET') throw new Error('Use GET.');
            downloadAsset = target.searchParams.get('download') === '1';
            const query = new URLSearchParams({
              filename: target.searchParams.get('filename') ?? '',
              subfolder: target.searchParams.get('subfolder') ?? '',
              type: target.searchParams.get('type') ?? 'output',
            });
            upstream = await fetch(bridgeEndpoint(target.searchParams.get('server')!, `/view?${query}`), {
              redirect: 'error',
              signal: downloadAsset
                ? AbortSignal.any([disconnected.signal, AbortSignal.timeout(15 * 60 * 1000)])
                : signal,
            });
            streamAsset = true;
            if (!downloadAsset && Number(upstream.headers.get('content-length')) > MAX_ASSET_BYTES) {
              await upstream.body?.cancel();
              throw new Error(ASSET_TOO_LARGE);
            }
            if (downloadAsset) {
              const filename = (target.searchParams.get('filename') ?? 'comfy-output')
                .split(/[\\/]/).pop()!.replace(/\p{Cc}/gu, '') || 'comfy-output';
              res.setHeader('Content-Disposition', `attachment; filename*=UTF-8''${encodeURIComponent(filename).replace(/['()*]/g, char => `%${char.charCodeAt(0).toString(16)}`)}`);
            }
          } else if (target.pathname === '/__comfy/upload') {
            if (req.method !== 'POST') throw new Error('Use POST.');
            upstream = await fetch(bridgeEndpoint(target.searchParams.get('server')!, '/upload/image', 'POST'), {
              method: 'POST', headers: { 'Content-Type': req.headers['content-type'] ?? 'application/octet-stream' },
              body: await readUploadBody(req), redirect: 'error', signal,
            });
          } else return next();
          res.statusCode = upstream.status;
          res.setHeader('Content-Type', upstream.headers.get('content-type') ?? 'application/json');
          if (streamAsset && upstream.body) {
            await pipeline(streamAssetBody(upstream, downloadAsset ? Infinity : MAX_ASSET_BYTES), res);
          } else res.end(await readResponseBytes(upstream));
        } catch (error) {
          if (res.destroyed || res.headersSent) { res.destroy(); return; }
          res.statusCode = 502;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ error: error instanceof Error ? error.message : String(error) }));
        } finally {
          res.off('close', cancelUpstream);
          req.off('aborted', cancelUpstream);
        }
      });
      vite.httpServer?.on('upgrade', (req, socket, head) => {
        if (!req.url?.startsWith('/__comfy/ws?')) return;
        if (!localRequestAllowed(req)) { socket.destroy(); return; }
        sockets.handleUpgrade(req, socket, head, client => {
          const query = new URL(req.url!, 'http://localhost').searchParams;
          try {
            const url = new URL('ws', serverUrl(query.get('server')!));
            url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
            url.searchParams.set('clientId', query.get('clientId') ?? '');
            const upstream = new WebSocket(url, { handshakeTimeout: 5000 });
            upstreams.add(upstream);
            upstream.on('open', () => {
              if (client.readyState === WebSocket.OPEN) client.send(JSON.stringify({ type: 'connection', data: { state: 'connected' } }));
            });
            upstream.on('message', (data, binary) => {
              if (client.readyState !== WebSocket.OPEN) return;
              if (!binary) { client.send(data.toString()); return; }
              const event = previewEvent(Buffer.from(data as Buffer));
              if (event) client.send(JSON.stringify(event));
            });
            upstream.on('unexpected-response', (_req, response) => {
              if ([401, 403].includes(response.statusCode ?? 0) && client.readyState === WebSocket.OPEN) {
                client.send(JSON.stringify({ type: 'connection', data: { state: 'denied' } }));
              }
              client.close(); upstream.terminate();
            });
            upstream.on('error', () => client.close());
            upstream.on('close', () => { upstreams.delete(upstream); client.close(); });
            client.on('close', () => { upstreams.delete(upstream); upstream.terminate(); });
            client.on('error', () => upstream.terminate());
          } catch { client.close(); }
        });
      });
      vite.httpServer?.on('close', () => {
        upstreams.forEach(socket => socket.terminate());
        sockets.close();
      });
    },
  };
}

export default defineConfig({
  plugins: [react(), comfyBridge()],
  clearScreen: false,
  server: { host: '127.0.0.1', port: 1426, strictPort: true },
  envPrefix: ['VITE_'],
});
