import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import { WebSocket, WebSocketServer } from 'ws';
import type { IncomingMessage } from 'node:http';
import { execFile } from 'node:child_process';

// Mirrors the native bridge's rules for the server's user data (see src-tauri/src/lib.rs).
const USER_DIRS = ['workflows', 'comfy-studio'];
const safeSegment = (part: string) => part !== '' && !part.startsWith('.') && !part.includes('\\') && !/[\u0000-\u001f\u007f]/.test(part);
function userFile(route: string) {
  const encoded = route.startsWith('/userdata/') ? route.slice('/userdata/'.length) : '';
  if (!/^[A-Za-z0-9\-_.~%()!*']+$/.test(encoded)) return null;
  let decoded: string;
  try { decoded = decodeURIComponent(encoded); } catch { return null; }
  const [first, ...rest] = decoded.split('/');
  return decoded.length <= 240 && decoded.endsWith('.json') && USER_DIRS.includes(first) && rest.length > 0 && rest.every(safeSegment) ? decoded : null;
}
function userListing(search: URLSearchParams) {
  if ([...search.keys()].some(key => !['dir', 'recurse', 'full_info', 'split'].includes(key))) return false;
  const [first, ...rest] = (search.get('dir') ?? '').split('/');
  return USER_DIRS.includes(first) && rest.every(safeSegment);
}
const userWriteQuery = (search: URLSearchParams) =>
  [...search].every(([key, value]) => ['overwrite', 'full_info'].includes(key) && ['true', 'false'].includes(value));
const TAG_CSV_ROUTE = '/autocomplete-plus/csv/danbooru/tags/base';
const HELPER_STATUS_ROUTE = '/comfy-studio/status';
const HELPER_DELETE_ROUTE = '/comfy-studio/delete';
/** A helper delete names one output or temp file. */
function helperDeleteBody(body: unknown) {
  if (!body || typeof body !== 'object' || Array.isArray(body)) return false;
  const map = body as Record<string, unknown>;
  const subfolder = map.subfolder ?? '';
  const id = map.prompt_id;
  return Object.keys(map).every(key => ['filename', 'subfolder', 'type', 'prompt_id'].includes(key))
    && (map.type === 'output' || map.type === 'temp')
    && typeof map.filename === 'string' && !map.filename.includes('/') && safeSegment(map.filename)
    && typeof subfolder === 'string' && !subfolder.startsWith('/')
    && subfolder.split('/').filter(Boolean).every(safeSegment)
    && (id === undefined || typeof id === 'string' && /^[0-9A-Za-z-]{1,64}$/.test(id));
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
function runService(input: { ssh?: string; service?: string; action?: string }) {
  const target = sshTarget(String(input.ssh ?? ''));
  const unit = serviceUnit(String(input.service ?? ''));
  const action = String(input.action ?? '');
  const command = unit && serviceCommand(action, unit);
  if (!target || !command) return Promise.reject(new Error('Enter a valid SSH host, service name and action.'));
  return new Promise<string>((resolve, reject) => {
    execFile('ssh', ['-o', 'BatchMode=yes', '-o', 'ConnectTimeout=8', target, command], { timeout: 120000 }, (error, stdout, stderr) => {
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

function comfyBridge(): Plugin {
  return {
    name: 'comfy-studio-local-development-bridge',
    configureServer(vite) {
      const sockets = new WebSocketServer({ noServer: true });
      const upstreams = new Set<WebSocket>();
      const endpoint = (server: string, path: string, method = 'GET') => {
        const url = new URL(server);
        if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash)
          throw new Error('Use a server URL without credentials, query, or fragment.');
        if (!path.startsWith('/') || path.startsWith('//') || path.includes('\\') || path.includes('..'))
          throw new Error('Invalid ComfyUI endpoint.');
        const route = path.split('?')[0];
        const search = new URLSearchParams(path.split('?')[1] ?? '');
        const allowed = method === 'POST' ? ['/prompt', '/queue', '/interrupt', '/upload/image'].includes(route)
            || path === HELPER_DELETE_ROUTE
            || (userFile(route) !== null && userWriteQuery(search))
          : ['/system_stats', '/object_info', '/history', '/queue', '/view', '/models', TAG_CSV_ROUTE].includes(route)
            || path === HELPER_STATUS_ROUTE
            || (route === '/userdata' && userListing(search))
            || /^\/models\/[\w]+$/.test(route) || /^\/history\/[\w-]+$/.test(route)
            || userFile(route) !== null;
        if (!allowed) throw new Error('Unsupported studio endpoint.');
        url.pathname = `${url.pathname.replace(/\/$/, '')}/`;
        return new URL(path.slice(1), url);
      };
      const body = async (req: IncomingMessage) => {
        const chunks: Buffer[] = [];
        for await (const chunk of req) chunks.push(Buffer.from(chunk));
        return Buffer.concat(chunks);
      };
      vite.middlewares.use(async (req, res, next) => {
        if (!req.url?.startsWith('/__comfy/')) return next();
        // This development bridge is loopback-only and never shipped in the native app.
        const origin = req.headers.origin;
        const host = req.headers.host;
        if (origin && new URL(origin).host !== host) {
          res.statusCode = 403; res.end('Cross-origin access denied.'); return;
        }
        const target = new URL(req.url, 'http://localhost');
        try {
          let upstream: Response;
          if (target.pathname === '/__comfy/service') {
            if (req.method !== 'POST') throw new Error('Use POST.');
            const state = await runService(JSON.parse((await body(req)).toString()));
            res.setHeader('Content-Type', 'application/json');
            res.end(JSON.stringify({ state }));
            return;
          }
          if (target.pathname === '/__comfy/request') {
            if (req.method !== 'POST') throw new Error('Use POST.');
            const input = JSON.parse((await body(req)).toString());
            if (input.method === 'POST' && input.path === HELPER_DELETE_ROUTE && !helperDeleteBody(input.body))
              throw new Error('The studio can only delete one output or temp file at a time.');
            upstream = await fetch(endpoint(input.server, input.path, input.method), {
              method: input.method, headers: { 'Content-Type': 'application/json' },
              body: input.method === 'POST' ? JSON.stringify(input.body ?? {}) : undefined,
              redirect: 'error', signal: AbortSignal.timeout(60000),
            });
          } else if (target.pathname === '/__comfy/asset') {
            const query = new URLSearchParams({
              filename: target.searchParams.get('filename') ?? '',
              subfolder: target.searchParams.get('subfolder') ?? '',
              type: target.searchParams.get('type') ?? 'output',
            });
            upstream = await fetch(endpoint(target.searchParams.get('server')!, `/view?${query}`), {
              redirect: 'error', signal: AbortSignal.timeout(60000),
            });
          } else if (target.pathname === '/__comfy/upload') {
            upstream = await fetch(endpoint(target.searchParams.get('server')!, '/upload/image', 'POST'), {
              method: 'POST', headers: { 'Content-Type': req.headers['content-type'] ?? 'application/octet-stream' },
              body: await body(req), redirect: 'error', signal: AbortSignal.timeout(60000),
            });
          } else return next();
          res.statusCode = upstream.status;
          res.setHeader('Content-Type', upstream.headers.get('content-type') ?? 'application/json');
          res.end(Buffer.from(await upstream.arrayBuffer()));
        } catch (error) {
          res.statusCode = 502;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ error: error instanceof Error ? error.message : String(error) }));
        }
      });
      vite.httpServer?.on('upgrade', (req, socket, head) => {
        if (!req.url?.startsWith('/__comfy/ws?')) return;
        const origin = req.headers.origin;
        if (origin && new URL(origin).host !== req.headers.host) { socket.destroy(); return; }
        sockets.handleUpgrade(req, socket, head, client => {
          const query = new URL(req.url!, 'http://localhost').searchParams;
          try {
            const url = new URL(query.get('server')!);
            if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash)
              throw new Error('Invalid WebSocket server.');
            url.pathname = `${url.pathname.replace(/\/$/, '')}/ws`;
            url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
            url.searchParams.set('clientId', query.get('clientId') ?? '');
            const upstream = new WebSocket(url, { handshakeTimeout: 5000 });
            upstreams.add(upstream);
            upstream.on('open', () => client.send(JSON.stringify({ type: 'connection', data: { state: 'connected' } })));
            upstream.on('message', (data, binary) => {
              if (client.readyState !== WebSocket.OPEN) return;
              if (!binary) { client.send(data.toString()); return; }
              const bytes = Buffer.from(data as Buffer);
              if (bytes.length < 8 || bytes.readUInt32BE(0) !== 1) return;
              const mime = bytes.readUInt32BE(4) === 2 ? 'image/png' : 'image/jpeg';
              client.send(JSON.stringify({ type: 'preview', data: { url: `data:${mime};base64,${bytes.subarray(8).toString('base64')}` } }));
            });
            upstream.on('unexpected-response', (_req, response) => {
              if ([401, 403].includes(response.statusCode ?? 0)) {
                client.send(JSON.stringify({ type: 'connection', data: { state: 'denied' } }));
              }
              client.close(); upstream.terminate();
            });
            upstream.on('error', () => client.close());
            upstream.on('close', () => { upstreams.delete(upstream); client.close(); });
            client.on('close', () => { upstreams.delete(upstream); upstream.terminate(); });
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
