import { createServer } from 'node:http';
import { WebSocketServer, WebSocket } from 'ws';
import { readFile, readdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import { deflateSync } from 'node:zlib';

const port = Number(process.env.COMFY_STUDIO_TEST_PORT ?? 18188);
// Delays history replies (ms), like a slow link where the next run starts before the last result is fetched.
const historyDelay = Number(process.env.COMFY_STUDIO_TEST_HISTORY_DELAY ?? 0);
const workflowDirectory = fileURLToPath(new URL('../../ComfyUI/user/default/workflows/', import.meta.url));
const sockets = new Map();
const history = {};
const files = new Map();
const pending = [];
let active;
let timer;
const definitions = {
  CheckpointLoaderSimple: { input: { required: { ckpt_name: [['test-model.safetensors']] } } },
  CLIPTextEncode: { input: { required: { text: ['STRING', { multiline: true }], clip: ['CLIP'] } } },
  EmptyLatentImage: { input: { required: {
    width: ['INT', { min: 64, max: 4096, step: 64 }], height: ['INT', { min: 64, max: 4096, step: 64 }],
    batch_size: ['INT', { min: 1, max: 16 }],
  } } },
  KSampler: { input: { required: {
    model: ['MODEL'], positive: ['CONDITIONING'], negative: ['CONDITIONING'], latent_image: ['LATENT'],
    seed: ['INT'], steps: ['INT', { min: 1, max: 100 }], cfg: ['FLOAT', { min: 0, max: 30, step: .5 }],
    sampler_name: [['euler', 'euler_ancestral', 'dpmpp_2m']], scheduler: [['normal', 'karras', 'simple']],
    denoise: ['FLOAT', { min: 0, max: 1, step: .05 }],
  } } },
  VAEDecode: { input: { required: { samples: ['LATENT'], vae: ['VAE'] } } },
  SaveImage: { output_node: true, input: { required: { images: ['IMAGE'], filename_prefix: ['STRING'] } } },
  PreviewImage: { output_node: true, input: { required: { images: ['IMAGE'] } } },
  UNETLoader: { input: { required: { unet_name: [['anima_aestheticV11.safetensors']], weight_dtype: [['default']] } } },
  CLIPLoader: { input: { required: { clip_name: [['qwen_3_06b_base.safetensors']], type: [['stable_diffusion']], device: [['default']] } } },
  VAELoader: { input: { required: { vae_name: [['qwen_image_vae.safetensors']] } } },
  UpscaleModelLoader: { input: { required: { model_name: [['RealESRGAN_x4plus_anime_6B.pth']] } } },
  ImageUpscaleWithModel: { input: { required: { upscale_model: ['UPSCALE_MODEL'], image: ['IMAGE'] } } },
  CheckpointLoaderKJ: { input: { required: {
    ckpt_name: [['furrytoonmix_xlV3B.safetensors']], weight_dtype: [['default']], compute_dtype: [['default']],
    patch_cublaslinear: ['BOOLEAN'], sage_attention: [['auto']], enable_fp16_accumulation: ['BOOLEAN'],
  } } },
  LoraLoaderModelOnly: { input: { required: {
    model: ['MODEL'], lora_name: ['STRING'], strength_model: ['FLOAT'],
  } } },
};
// A valid raster fixture exercises the real header checks and thumbnail decoder without inference.
function pngChunk(type, data) {
  const name = Buffer.from(type);
  let crc = 0xffffffff;
  for (const byte of Buffer.concat([name, data])) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  const length = Buffer.alloc(4); length.writeUInt32BE(data.length);
  const checksum = Buffer.alloc(4); checksum.writeUInt32BE((crc ^ 0xffffffff) >>> 0);
  return Buffer.concat([length, name, data, checksum]);
}
const pngHeader = Buffer.alloc(13);
pngHeader.writeUInt32BE(32, 0); pngHeader.writeUInt32BE(32, 4);
pngHeader[8] = 8; pngHeader[9] = 6; // Eight-bit RGBA.
const pngRows = Buffer.alloc((32 * 4 + 1) * 32);
for (let y = 0; y < 32; y++) {
  for (let x = 0; x < 32; x++) pngRows.set([100 + x * 3, 90 + y * 3, 120, 255], y * 129 + 1 + x * 4);
}
const png = Buffer.concat([
  Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
  pngChunk('IHDR', pngHeader), pngChunk('IDAT', deflateSync(pngRows)), pngChunk('IEND', Buffer.alloc(0)),
]);

function send(type, data, clientId) {
  const clients = clientId ? [sockets.get(clientId)].filter(Boolean) : [...sockets.values()];
  for (const socket of clients) if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ type, data }));
}
function status() { send('status', { status: { exec_info: { queue_remaining: pending.length + (active ? 1 : 0) } } }); }
function next() {
  if (active || !pending.length) return;
  active = pending.shift();
  const item = active;
  const start = Date.now();
  const clientId = item[3].client_id;
  let step = 0;
  send('execution_start', { prompt_id: item[1] }, clientId);
  send('executing', { prompt_id: item[1], node: '5' }, clientId);
  status();
  timer = setInterval(() => {
    step++;
    send('progress', { prompt_id: item[1], node: '5', value: step, max: 28 }, clientId);
    if (step % 3 === 0) {
      const socket = sockets.get(clientId);
      if (socket?.readyState === WebSocket.OPEN) {
        const header = Buffer.alloc(8); header.writeUInt32BE(1); header.writeUInt32BE(2, 4);
        socket.send(Buffer.concat([header, png]));
      }
    }
    if (step >= 28) {
      clearInterval(timer);
      // Like ComfyUI: Save Image keeps its files, Preview Image writes temp files.
      const output = Object.values(item[2]).find(node => ['SaveImage', 'PreviewImage'].includes(node.class_type));
      const type = output?.class_type === 'PreviewImage' ? 'temp' : 'output';
      const prefix = String(output?.inputs.filename_prefix ?? 'ComfyUI');
      const subfolder = prefix.includes('/') ? prefix.slice(0, prefix.lastIndexOf('/')) : '';
      const batch = Math.max(1, Number(item[2]['4']?.inputs.batch_size ?? 1));
      const images = Array.from({ length: batch }, (_, index) => {
        const filename = `test-${item[1]}-${index}.png`;
        files.set(`${type}|${subfolder}|${filename}`, png);
        return { filename, subfolder, type };
      });
      history[item[1]] = {
        prompt: item,
        outputs: { '7': { images } },
        status: { status_str: 'success', completed: true,
          messages: [['execution_start', { timestamp: start }], ['execution_success', { timestamp: Date.now() }]] },
      };
      send('execution_success', { prompt_id: item[1] }, clientId);
      send('executing', { prompt_id: item[1], node: null }, clientId);
      active = undefined; status(); next();
    }
  }, 350);
}
function interrupt(id) {
  if (!active || id && active[1] !== id) return;
  clearInterval(timer);
  const item = active;
  history[item[1]] = { prompt: item, outputs: {}, status: { status_str: 'error', completed: true,
    messages: [['execution_interrupted', { timestamp: Date.now() }]] } };
  send('execution_interrupted', { prompt_id: item[1] }, item[3].client_id);
  active = undefined; status(); next();
}
async function body(req) {
  const chunks = []; for await (const chunk of req) chunks.push(chunk);
  const text = Buffer.concat(chunks).toString();
  return text ? JSON.parse(text) : {};
}
const server = createServer(async (req, res) => {
  const url = new URL(req.url, `http://127.0.0.1:${port}`);
  const json = (value, statusCode = 200) => { res.writeHead(statusCode, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(value)); };
  try {
    if (url.pathname === '/system_stats') return json({
      system: { os: 'Protocol test server', comfyui_version: 'TEST ONLY', python_version: 'Not running', ram_total: 64 * 2 ** 30, ram_free: 40 * 2 ** 30 },
      devices: [{ name: 'Simulated GPU (no inference)', type: 'Test', vram_total: 24 * 2 ** 30, vram_free: 17 * 2 ** 30 }],
    });
    if (url.pathname === '/object_info') return json(definitions);
    if (url.pathname === '/models') return json(['checkpoints', 'diffusion_models', 'loras', 'vae']);
    if (url.pathname.startsWith('/models/')) return json(url.pathname.endsWith('/checkpoints') ? ['test-model.safetensors'] : []);
    if (url.pathname === '/queue' && req.method === 'GET') return json({ queue_running: active ? [active] : [], queue_pending: pending });
    if (url.pathname.startsWith('/history') && historyDelay) await new Promise(done => setTimeout(done, historyDelay));
    if (url.pathname === '/history') return json(history);
    if (url.pathname.startsWith('/history/')) {
      const id = url.pathname.slice(9); return json(history[id] ? { [id]: history[id] } : {});
    }
    if (url.pathname === '/userdata') {
      const names = await readdir(workflowDirectory).catch(() => []);
      return json(names.filter(name => name.endsWith('.json')));
    }
    if (url.pathname.startsWith('/userdata/')) {
      const name = decodeURIComponent(url.pathname.slice(10)).replace(/^workflows\//, '');
      if (name.includes('/') || name.includes('..') || name.includes('\\')) return json({ error: 'Invalid file' }, 400);
      const raw = await readFile(resolve(workflowDirectory, name), 'utf8');
      res.writeHead(200, { 'Content-Type': 'application/json' }); res.end(raw); return;
    }
    if (url.pathname === '/comfy-studio/status' && req.method === 'GET') {
      // COMFY_STUDIO_TEST_HELPER=0 behaves like a server without the helper node installed.
      if (process.env.COMFY_STUDIO_TEST_HELPER === '0') return json({ error: '404: Not Found' }, 404);
      return json({ version: 1, delete: true });
    }
    if (url.pathname === '/comfy-studio/delete' && req.method === 'POST') {
      const data = await body(req);
      if (!['output', 'temp'].includes(data.type)) return json({ code: 'invalid', error: 'Only output and temp files can be deleted.' }, 400);
      const key = `${data.type}|${data.subfolder ?? ''}|${data.filename}`;
      if (!files.delete(key)) return json({ code: 'missing', error: 'That file is already gone.' }, 404);
      const entry = history[data.prompt_id];
      const cleared = Boolean(entry) && !Object.values(entry.outputs).flatMap(output => output.images)
        .some(image => files.has(`${image.type}|${image.subfolder}|${image.filename}`));
      if (cleared) delete history[data.prompt_id];
      return json({ deleted: true, history_cleared: cleared });
    }
    if (url.pathname === '/view') {
      const file = files.get(`${url.searchParams.get('type')}|${url.searchParams.get('subfolder') ?? ''}|${url.searchParams.get('filename')}`);
      if (!file) return json({ error: 'Missing test output' }, 404);
      res.writeHead(200, { 'Content-Type': 'image/png' }); res.end(file); return;
    }
    if (url.pathname === '/prompt' && req.method === 'POST') {
      const data = await body(req);
      if (!data.prompt || !Object.keys(data.prompt).length) return json({ error: { message: 'Empty test prompt' }, node_errors: {} }, 400);
      for (const [id, node] of Object.entries(data.prompt)) {
        if (!definitions[node.class_type]) return json({
          error: { message: 'Missing test node' }, node_errors: { [id]: { errors: [{ message: `${node.class_type} is not installed on the test server.` }] } },
        }, 400);
      }
      const id = data.prompt_id ?? randomUUID();
      const item = [Date.now(), id, data.prompt, { ...data.extra_data, client_id: data.client_id, create_time: Date.now() }, ['7']];
      pending.push(item);
      json({ prompt_id: id, number: pending.length, node_errors: {} });
      status(); setTimeout(next, 100); return;
    }
    if (url.pathname === '/queue' && req.method === 'POST') {
      const data = await body(req);
      for (const id of data.delete ?? []) { const index = pending.findIndex(item => item[1] === id); if (index >= 0) pending.splice(index, 1); }
      json({}); status(); return;
    }
    if (url.pathname === '/interrupt' && req.method === 'POST') { const data = await body(req); interrupt(data.prompt_id); return json({}); }
    if (url.pathname === '/upload/image' && req.method === 'POST') {
      for await (const _ of req) { /* Consume multipart body without storing personal files. */ }
      return json({ name: 'test-upload.png', subfolder: '', type: 'input' });
    }
    json({ error: 'Unsupported test endpoint' }, 404);
  } catch (error) { json({ error: String(error) }, 500); }
});
const ws = new WebSocketServer({ server, path: '/ws' });
ws.on('connection', (socket, req) => {
  const id = new URL(req.url, `http://127.0.0.1:${port}`).searchParams.get('clientId') ?? randomUUID();
  sockets.set(id, socket);
  socket.on('close', () => { if (sockets.get(id) === socket) sockets.delete(id); });
  socket.send(JSON.stringify({ type: 'status', data: { status: { exec_info: { queue_remaining: pending.length + (active ? 1 : 0) } }, sid: id } }));
});
server.listen(port, '127.0.0.1', () => console.log(`ComfyStudio protocol test server: http://127.0.0.1:${port}. No inference or real server writes.`));
function stop() { clearInterval(timer); sockets.forEach(socket => socket.terminate()); ws.close(); server.close(() => process.exit(0)); }
process.on('SIGINT', stop); process.on('SIGTERM', stop);
