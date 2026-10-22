import type { Asset, History, NodeDefinitions, Prompt, Queue, QueueItem, ServerStats } from './types';
import { starterWorkflow } from './workflows';

export const DEMO_SERVER = 'demo://workspace';
export const demoStats: ServerStats = {
  system: { os: 'Demo', comfyui_version: 'Simulated', python_version: 'Simulated', ram_total: 64 * 2 ** 30, ram_free: 42 * 2 ** 30 },
  devices: [{ name: 'Demo GPU, no real device', type: 'Simulated', vram_total: 24 * 2 ** 30, vram_free: 16 * 2 ** 30 }],
};
const string = ['STRING', { multiline: true }] as const;
export const demoDefinitions: NodeDefinitions = {
  CheckpointLoaderSimple: { display_name: 'Load checkpoint', input: { required: { ckpt_name: [['demo-model.safetensors']] } } },
  CLIPTextEncode: { display_name: 'Text prompt', input: { required: { text: [...string], clip: ['CLIP'] } } },
  EmptyLatentImage: { input: { required: {
    width: ['INT', { min: 64, max: 4096, step: 64 }], height: ['INT', { min: 64, max: 4096, step: 64 }],
    batch_size: ['INT', { min: 1, max: 16 }],
  } } },
  KSampler: { display_name: 'Sampler', input: { required: {
    model: ['MODEL'], positive: ['CONDITIONING'], negative: ['CONDITIONING'], latent_image: ['LATENT'],
    seed: ['INT', { min: 0 }], steps: ['INT', { min: 1, max: 100 }], cfg: ['FLOAT', { min: 0, max: 30, step: 0.5 }],
    sampler_name: [['euler', 'dpmpp_2m', 'heun']], scheduler: [['normal', 'karras', 'simple']],
    denoise: ['FLOAT', { min: 0, max: 1, step: 0.05 }],
  } } },
  LoraLoader: { display_name: 'Load LoRA', input: { required: {
    model: ['MODEL'], clip: ['CLIP'], lora_name: [['demo-detail.safetensors', 'demo-film-grain.safetensors']],
    strength_model: ['FLOAT', { min: -100, max: 100, step: 0.01 }], strength_clip: ['FLOAT', { min: -100, max: 100, step: 0.01 }],
  } }, output: ['MODEL', 'CLIP'] },
  LoraLoaderModelOnly: { display_name: 'Load LoRA (model only)', input: { required: {
    model: ['MODEL'], lora_name: [['demo-detail.safetensors', 'demo-film-grain.safetensors']],
    strength_model: ['FLOAT', { min: -100, max: 100, step: 0.01 }],
  } }, output: ['MODEL'] },
  VAEDecode: { input: { required: { samples: ['LATENT'], vae: ['VAE'] } } },
  SaveImage: { output_node: true, input: { required: { images: ['IMAGE'], filename_prefix: ['STRING'] } } },
};

export const demoPrompt = (): Prompt => {
  const prompt = starterWorkflow().prompt;
  prompt['1'].inputs.ckpt_name = 'demo-model.safetensors';
  prompt['2'].inputs.text = 'Demo study: sculptural light, quiet architecture, cyanotype shadows';
  prompt['3'].inputs.text = 'Demo negative prompt';
  prompt['4'].inputs.width = 832; prompt['4'].inputs.height = 1216;
  prompt['8'] = { class_type: 'LoraLoader', _meta: { title: 'LoRA' }, inputs: {
    model: ['1', 0], clip: ['1', 1], lora_name: 'demo-detail.safetensors', strength_model: 0.8, strength_clip: 0.8 } };
  prompt['2'].inputs.clip = ['8', 1]; prompt['3'].inputs.clip = ['8', 1]; prompt['5'].inputs.model = ['8', 0];
  return prompt;
};

export function demoArt(index: number) {
  // Vector "light studies": clearly labeled demo artwork, never mistaken for a real result.
  const palettes = [
    { sky: ['#f3c9a6', '#7b8fa6', '#22303f'], sun: '#fff1da', arch: ['#f6e3c8', '#b98d6c'], shade: '#2a3442', floor: '#1b2430', glow: '#ffcf9a' },
    { sky: ['#c9d8e0', '#6f8fa3', '#1d2c38'], sun: '#f4fbff', arch: ['#e3edf0', '#8fa9b6'], shade: '#24384a', floor: '#152331', glow: '#bfe6ff' },
    { sky: ['#e8c3cf', '#8e7aa6', '#2a2440'], sun: '#fff0f3', arch: ['#f3dbe1', '#a9879d'], shade: '#352d4a', floor: '#1f1a2e', glow: '#ffc1d6' },
    { sky: ['#dfe0c4', '#8e9f86', '#25322b'], sun: '#fbfbe8', arch: ['#efe7cf', '#a8a07e'], shade: '#2f3d33', floor: '#1b2620', glow: '#f3eaa8' },
    { sky: ['#bcd3f2', '#4f6ea8', '#151f3d'], sun: '#eef5ff', arch: ['#d9e5f7', '#7d93c2'], shade: '#1f2b52', floor: '#111833', glow: '#a9c6ff' },
    { sky: ['#f1d3a1', '#c27e5a', '#3a1f25'], sun: '#fff4dc', arch: ['#f7e0bb', '#c48d64'], shade: '#4a2a2c', floor: '#2a161b', glow: '#ffb27a' },
  ];
  const c = palettes[Math.abs(index) % palettes.length];
  const variant = Math.abs(index) % 3;
  const sunX = [560, 300, 470][variant];
  const sunY = [300, 250, 360][variant];
  const archX = [0, -70, 60][variant];
  const arch = variant === 1
    ? 'M150 1216V560C150 330 682 330 682 560V1216H560V600C560 470 272 470 272 600V1216Z'
    : 'M120 1216V500C120 270 712 250 712 500V1216H586V560C586 400 246 400 246 560V1216Z';
  const shafts = Array.from({ length: 5 }, (_, shaft) => {
    const x = 300 + shaft * 52 + archX;
    return `<path d="M${sunX} ${sunY}L${x} 1216H${x + 22 + shaft * 6}Z" fill="${c.glow}" opacity="${.05 + shaft * .012}"/>`;
  }).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="832" height="1216" viewBox="0 0 832 1216">
    <defs>
      <linearGradient id="sky" x2="0" y2="1"><stop stop-color="${c.sky[0]}"/><stop offset=".55" stop-color="${c.sky[1]}"/><stop offset="1" stop-color="${c.sky[2]}"/></linearGradient>
      <radialGradient id="sun" cx="${sunX}" cy="${sunY}" r="520" gradientUnits="userSpaceOnUse"><stop stop-color="${c.glow}" stop-opacity=".85"/><stop offset=".35" stop-color="${c.glow}" stop-opacity=".25"/><stop offset="1" stop-color="${c.glow}" stop-opacity="0"/></radialGradient>
      <linearGradient id="arch" x1="0" x2="1"><stop stop-color="${c.arch[1]}"/><stop offset=".45" stop-color="${c.arch[0]}"/><stop offset="1" stop-color="${c.arch[1]}"/></linearGradient>
      <linearGradient id="floor" x2="0" y2="1"><stop stop-color="${c.shade}"/><stop offset="1" stop-color="${c.floor}"/></linearGradient>
      <filter id="soft"><feGaussianBlur stdDeviation="18"/></filter>
      <filter id="grain"><feTurbulence type="fractalNoise" baseFrequency=".9" numOctaves="2" stitchTiles="stitch"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 .07 0"/></filter>
    </defs>
    <rect width="832" height="1216" fill="url(#sky)"/>
    <rect width="832" height="1216" fill="url(#sun)"/>
    <circle cx="${sunX}" cy="${sunY}" r="86" fill="${c.sun}"/>
    <path d="M0 860C220 820 600 820 832 870V1216H0Z" fill="url(#floor)"/>
    <g filter="url(#soft)">${shafts}</g>
    <g transform="translate(${archX} 0)">
      <path d="${arch}" fill="${c.shade}" opacity=".55" transform="translate(26 18)" filter="url(#soft)"/>
      <path d="${arch}" fill="url(#arch)"/>
      <path d="M246 1216V840L586 980V1216Z" fill="${c.floor}" opacity=".55"/>
    </g>
    <ellipse cx="${416 + archX}" cy="1150" rx="330" ry="40" fill="${c.glow}" opacity=".12" filter="url(#soft)"/>
    <rect width="832" height="1216" filter="url(#grain)"/>
    <rect x="28" y="28" width="196" height="40" rx="20" fill="#141317" opacity=".72"/>
    <circle cx="50" cy="48" r="6" fill="#ffd97a"/>
    <text x="66" y="54" font-size="17" font-weight="600" font-family="system-ui, sans-serif" fill="#f4f1ec">Demo study ${index + 1}</text>
  </svg>`;
}

export function demoBlob(asset: Asset) {
  const index = Number(asset.filename.match(/\d+/)?.[0] ?? 0);
  return new Blob([demoArt(index)], { type: 'image/svg+xml' });
}

export const demoPreview = (index: number) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(demoArt(index))}`;

export function initialDemoHistory(): History {
  return Object.fromEntries(Array.from({ length: 4 }, (_, index) => {
    const id = `demo-history-${index}`;
    const prompt = demoPrompt();
    prompt['5'].inputs.seed = 300 + index;
    return [id, {
      prompt: [index, id, prompt, { studio_workflow: 'Light studies (demo)', create_time: Date.now() - index * 60000 }, ['7']],
      outputs: { '7': { images: [{ filename: `demo-${index}.svg`, subfolder: '', type: 'output' }] } },
      status: { status_str: 'success', completed: true, messages: [] },
    }];
  })) as History;
}

let history = initialDemoHistory();
let queue: Queue = { queue_running: [], queue_pending: [] };
export function demoQueue() { return queue; }
export function addDemoRun(item: QueueItem) {
  queue = { ...queue, queue_pending: [...queue.queue_pending, item] };
}
export function startDemoRun(): QueueItem | undefined {
  if (queue.queue_running.length || !queue.queue_pending.length) return;
  const item = queue.queue_pending[0];
  queue = { queue_running: [item], queue_pending: queue.queue_pending.slice(1) };
  return item;
}
export function finishDemoRun(item: QueueItem) {
  const index = Object.keys(history).length;
  history = { ...history, [item[1]]: {
    prompt: item, outputs: { '7': { images: [{ filename: `demo-${index}.svg`, subfolder: '', type: 'output' }] } },
    status: { status_str: 'success', completed: true, messages: [] },
  } };
  queue = { ...queue, queue_running: [] };
}
export function interruptDemoRun() { queue = { ...queue, queue_running: [] }; }
export function removeDemoRun(id: string) { queue = { ...queue, queue_pending: queue.queue_pending.filter(item => item[1] !== id) }; }
export function demoHistory() { return history; }
