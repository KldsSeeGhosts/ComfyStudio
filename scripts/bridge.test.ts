import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { createServer as createHttpServer, type IncomingMessage } from 'node:http';
import { Readable } from 'node:stream';
import { createServer as createViteServer, type ViteDevServer } from 'vite';
import {
  bridgeEndpoint, comfyBridge, helperDeleteBody, localRequestAllowed, previewEvent,
  readBody, readResponseBytes, readUploadBody, serviceSshArgs, streamAssetBody,
} from '../vite.config';

const base = 'http://127.0.0.1:8188';

describe('development transport rules', () => {
  it('preserves reverse proxy prefixes and legitimate file names', () => {
    expect(bridgeEndpoint('https://example.com/comfy///', '/history?max_items=50').href)
      .toBe('https://example.com/comfy/history?max_items=50');
    expect(() => bridgeEndpoint(base, '/userdata/workflows%2Fversion..2.json')).not.toThrow();
    expect(() => bridgeEndpoint(base, '/userdata/workflows%2FMy%20recipe%20(2).json', 'POST')).not.toThrow();
  });

  it('does not treat arbitrary HTTP methods as GET', () => {
    for (const method of ['DELETE', 'PUT', 'PATCH', 'HEAD', 'get']) {
      expect(() => bridgeEndpoint(base, '/userdata/workflows%2Fkeep.json', method)).toThrow();
    }
    expect(() => bridgeEndpoint(base, '/history/run_id')).toThrow();
    expect(() => bridgeEndpoint(base, '/history/run-id')).not.toThrow();
  });

  it('rejects duplicated userdata parameters before upstream query interpretation', () => {
    for (const path of [
      '/userdata?dir=private&dir=workflows', '/userdata?dir=workflows&dir=private',
      '/userdata?dir=workflows&recurse=true&recurse=false',
      '/userdata?dir=workflows&recurse=maybe', '/userdata?dir=workflows?ignored',
    ]) expect(() => bridgeEndpoint(base, path), path).toThrow();
    expect(() => bridgeEndpoint(base, '/userdata/workflows%2Fa.json?overwrite=false&overwrite=true', 'POST')).toThrow();
  });

  it('rejects URL and file-path escapes consistently with native transport', () => {
    for (const path of [
      '//evil.example', '/../admin', '/queue?x=#fragment', '/queue?x=\nvalue',
      '/userdata/workflows%2F..%2Fprivate.json', '/userdata/workflows%2Fa%C2%85b.json',
      `/userdata/${encodeURIComponent(`workflows/${'😀'.repeat(60)}.json`)}`,
    ]) expect(() => bridgeEndpoint(base, path), path).toThrow();
    for (const server of ['https://user:password@example.com', 'file:///tmp', `${base}?token=x`, `${base}#x`])
      expect(() => bridgeEndpoint(server, '/queue')).toThrow();
  });

  it('requires a run id for deletion and rejects explicit null subfolders', () => {
    const valid = { filename: 'image.png', type: 'output', prompt_id: 'test-run' };
    expect(helperDeleteBody(valid)).toBe(true);
    expect(helperDeleteBody({ ...valid, prompt_id: undefined })).toBe(false);
    expect(helperDeleteBody({ ...valid, subfolder: null })).toBe(false);
    expect(helperDeleteBody({ ...valid, filename: 'a\u0085b.png' })).toBe(false);
  });

  it('fails closed for malformed origins and non-loopback hosts, including upgrades', () => {
    const allowed = (host: string, origin?: string) => localRequestAllowed({ headers: { host, origin } });
    expect(allowed('127.0.0.1:1426', 'http://127.0.0.1:1426')).toBe(true);
    expect(allowed('localhost:1426')).toBe(true);
    expect(allowed('[::1]:1426', 'http://[::1]:1426')).toBe(true);
    for (const origin of ['null', 'not a URL', 'file:///tmp', 'http://evil.example', 'http://localhost:9999', 'https://localhost:1426'])
      expect(allowed('localhost:1426', origin)).toBe(false);
    expect(allowed('evil.example:1426', 'http://evil.example:1426')).toBe(false);
    expect(localRequestAllowed({ headers: {} })).toBe(false);
  });

  it('enforces pinned SSH host keys independently of user config', () => {
    expect(serviceSshArgs('gpu', 'systemctl --user start comfyui.service')).toEqual([
      '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes', '-o', 'ConnectTimeout=8',
      'gpu', 'systemctl --user start comfyui.service',
    ]);
  });
});

describe('bounded transport bodies', () => {
  const request = (chunks: string[], contentLength?: string) => Object.assign(
    Readable.from(chunks.map(chunk => Buffer.from(chunk))),
    { headers: { 'content-length': contentLength } },
  ) as unknown as IncomingMessage;

  it('checks both declared and streamed request sizes', async () => {
    await expect(readBody(request(['hello'], '5'), 4)).rejects.toThrow('too large');
    await expect(readBody(request(['hel', 'lo']), 4)).rejects.toThrow('too large');
    expect((await readBody(request(['hel', 'lo']), 5)).toString()).toBe('hello');
  });

  it('checks both declared and streamed response sizes', async () => {
    await expect(readResponseBytes(new Response('hello', { headers: { 'Content-Length': '5' } }), 4)).rejects.toThrow('too large');
    await expect(readResponseBytes(new Response('hello'), 4)).rejects.toThrow('too large');
    expect((await readResponseBytes(new Response('hello'), 5)).toString()).toBe('hello');
  });

  const uploadRequest = async (size: number, extra?: [string, string]) => {
    const form = new FormData();
    form.append('image', new Blob([new Uint8Array(size)], { type: 'image/png' }), 'reference.png');
    form.append('type', 'input');
    if (extra) form.append(...extra);
    const encoded = new Request('http://localhost/upload', { method: 'POST', body: form });
    return Object.assign(Readable.from([Buffer.from(await encoded.arrayBuffer())]), {
      headers: Object.fromEntries(encoded.headers),
    }) as unknown as IncomingMessage;
  };

  it('permits multipart overhead at the exact file limit but rejects oversized files', async () => {
    expect((await readUploadBody(await uploadRequest(5), 5)).length).toBeGreaterThan(5);
    await expect(readUploadBody(await uploadRequest(6), 5)).rejects.toThrow('too large');
  });

  it('only accepts the native upload contract of one image and type=input', async () => {
    for (const extra of [['type', 'output'], ['overwrite', 'true']] as [string, string][]) {
      await expect(readUploadBody(await uploadRequest(1, extra), 5)).rejects.toThrow('input folder');
    }
  });

  it('bounds streamed preview media while allowing the explicit download path', async () => {
    const consume = async (limit: number) => {
      const chunks: Buffer[] = [];
      for await (const chunk of streamAssetBody(new Response('hello'), limit)) chunks.push(Buffer.from(chunk));
      return Buffer.concat(chunks).toString();
    };
    await expect(consume(4)).rejects.toThrow('Download original');
    await expect(consume(5)).resolves.toBe('hello');
    await expect(consume(Infinity)).resolves.toBe('hello');
  });
});

describe('preview protocol parity', () => {
  const frame = (event: number, format: number, bytes: Buffer) => {
    const header = Buffer.alloc(8);
    header.writeUInt32BE(event, 0);
    header.writeUInt32BE(format, 4);
    return Buffer.concat([header, bytes]);
  };

  it('decodes legacy frames and rejects unknown formats', () => {
    expect(previewEvent(frame(1, 2, Buffer.from([1, 2, 3])))?.data.url).toBe('data:image/png;base64,AQID');
    expect(previewEvent(frame(1, 1, Buffer.from([1, 2, 3])))?.data.url).toBe('data:image/jpeg;base64,AQID');
    expect(previewEvent(frame(1, 3, Buffer.from([1, 2, 3])))).toBeNull();
    expect(previewEvent(Buffer.alloc(4))).toBeNull();
  });

  it('decodes metadata frames without trusting their MIME or length', () => {
    const metadata = Buffer.from(JSON.stringify({ image_type: 'image/webp', prompt_id: 'test' }));
    expect(previewEvent(frame(4, metadata.length, Buffer.concat([metadata, Buffer.from([1, 2, 3])])))?.data.url)
      .toBe('data:image/webp;base64,AQID');
    expect(previewEvent(frame(4, 1000, metadata))).toBeNull();
    const unsafe = Buffer.from(JSON.stringify({ image_type: 'text/html' }));
    expect(previewEvent(frame(4, unsafe.length, unsafe))).toBeNull();
    expect(previewEvent(frame(4, 4, Buffer.from('nope')))).toBeNull();
  });
});

describe('development bridge HTTP integration', () => {
  let vite: ViteDevServer;
  let bridgeUrl: string;
  let upstreamUrl: string;
  let forwarded = 0;
  let finishAsset: (() => void) | undefined;
  let onUpstreamStarted: (() => void) | undefined;
  let onUpstreamClosed: (() => void) | undefined;
  const upstream = createHttpServer((req, res) => {
    forwarded += 1;
    if (req.url?.startsWith('/view?')) {
      const filename = new URL(req.url, 'http://localhost').searchParams.get('filename');
      if (filename === 'oversize.png') {
        res.setHeader('Content-Length', String(128 * 1024 * 1024 + 1));
        res.writeHead(200);
        res.flushHeaders();
        res.on('close', () => res.destroy());
        return;
      }
      if (filename === 'wait-before.png') {
        res.on('close', () => onUpstreamClosed?.());
        onUpstreamStarted?.();
        return;
      }
      res.setHeader('Content-Type', 'application/octet-stream');
      res.write('first');
      finishAsset = () => res.end('last');
    } else res.end(JSON.stringify({ ok: true }));
  });

  beforeAll(async () => {
    await new Promise<void>(resolve => upstream.listen(0, '127.0.0.1', resolve));
    const address = upstream.address();
    if (!address || typeof address === 'string') throw new Error('Missing mock upstream address');
    upstreamUrl = `http://127.0.0.1:${address.port}`;
    vite = await createViteServer({
      configFile: false, plugins: [comfyBridge()], logLevel: 'silent',
      server: { host: '127.0.0.1', port: 0, watch: null },
    });
    await vite.listen();
    const bridgeAddress = vite.httpServer?.address();
    if (!bridgeAddress || typeof bridgeAddress === 'string') throw new Error('Missing development bridge address');
    bridgeUrl = `http://127.0.0.1:${bridgeAddress.port}`;
  });

  afterAll(async () => {
    finishAsset?.();
    await vite?.close();
    await new Promise<void>(resolve => upstream.close(() => resolve()));
  });

  it('never forwards a forbidden delete or crashes on a malformed Origin', async () => {
    const before = forwarded;
    const send = (method: string, origin?: string) => fetch(`${bridgeUrl}/__comfy/request`, {
      method: 'POST', headers: { 'Content-Type': 'application/json', ...(origin ? { Origin: origin } : {}) },
      body: JSON.stringify({ server: upstreamUrl, path: '/userdata/workflows%2Fkeep.json', method }),
    });
    expect((await send('DELETE')).status).toBe(502);
    expect((await send('GET', 'null')).status).toBe(403);
    expect(forwarded).toBe(before);
    const healthy = await send('GET');
    expect(healthy.status).toBe(200);
    expect(await healthy.json()).toEqual({ ok: true });
    expect(healthy.headers.get('Content-Security-Policy')).toBe("sandbox; default-src 'none'");
    expect(healthy.headers.get('X-Content-Type-Options')).toBe('nosniff');
  });

  it('streams asset bytes before the upstream has finished', async () => {
    const response = await fetch(`${bridgeUrl}/__comfy/asset?server=${encodeURIComponent(upstreamUrl)}&filename=test.png`);
    const reader = response.body!.getReader();
    expect(Buffer.from((await reader.read()).value!).toString()).toBe('first');
    finishAsset!();
    expect(Buffer.from((await reader.read()).value!).toString()).toBe('last');
    expect((await reader.read()).done).toBe(true);
  });

  it('rejects known oversized originals with an actionable error before streaming', async () => {
    const response = await fetch(`${bridgeUrl}/__comfy/asset?server=${encodeURIComponent(upstreamUrl)}&filename=oversize.png`);
    expect(response.status).toBe(502);
    expect(await response.text()).toContain('Download original');
  });

  it('serves explicit downloads as safely named attachments', async () => {
    const filename = '../evil"\r\nname.png';
    const response = await fetch(`${bridgeUrl}/__comfy/asset?server=${encodeURIComponent(upstreamUrl)}&filename=${encodeURIComponent(filename)}&download=1`);
    expect(response.headers.get('Content-Disposition')).toBe("attachment; filename*=UTF-8''evil%22name.png");
    finishAsset!();
    expect(await response.text()).toBe('firstlast');
  });

  it('aborts upstream even if the browser disconnects before response headers arrive', async () => {
    const started = new Promise<void>(resolve => { onUpstreamStarted = resolve; });
    const closed = new Promise<void>(resolve => { onUpstreamClosed = resolve; });
    const controller = new AbortController();
    const pending = fetch(`${bridgeUrl}/__comfy/asset?server=${encodeURIComponent(upstreamUrl)}&filename=wait-before.png`, { signal: controller.signal });
    await started;
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await closed;
    onUpstreamStarted = onUpstreamClosed = undefined;
  });
});
