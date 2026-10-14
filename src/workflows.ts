import type { Control, History, Json, NodeDefinitions, OutputMode, Prompt, PromptNode, Result, Workflow } from './types';

interface UiInput {
  name: string;
  type?: string;
  link?: number | string | null;
  widget?: { name?: string } | null;
}
interface UiNode {
  id: number | string;
  type: string;
  title?: string;
  mode?: number;
  inputs?: UiInput[];
  widgets_values?: Json[] | Record<string, Json> | null;
}
interface UiGraph {
  nodes: UiNode[];
  links: ([number, number, number, number, number, string] | {
    id: number; origin_id: number; origin_slot: number; target_id: number; target_slot: number;
  })[];
  definitions?: Json;
}

const FIELD_LABELS: Record<string, string> = {
  ckpt_name: 'Model', unet_name: 'Model', sampler_name: 'Sampler', scheduler: 'Scheduler',
  cfg: 'CFG scale', denoise: 'Denoise', lora_name: 'LoRA', clip_name: 'Text encoder',
  vae_name: 'VAE', noise_seed: 'Seed', batch_size: 'Batch size', strength_model: 'LoRA strength',
};
export const humanize = (value: string) => FIELD_LABELS[value] ??
  value.replace(/_/g, ' ').replace(/\b(cfg|vae|clip|lora)\b/gi, word => word.toUpperCase())
    .replace(/^./, letter => letter.toUpperCase());

export function isLink(value: Json, prompt: Prompt): value is [string, number] {
  return Array.isArray(value) && value.length === 2 &&
    typeof value[0] === 'string' && typeof value[1] === 'number' && Boolean(prompt[value[0]]);
}

export function validatePrompt(value: unknown): Prompt {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('The workflow must be a JSON object.');
  const entries = Object.entries(value);
  if (!entries.length || entries.some(([, node]) =>
    !node || typeof node !== 'object' || typeof node.class_type !== 'string' ||
    !node.inputs || typeof node.inputs !== 'object' || Array.isArray(node.inputs)
  )) throw new Error('This is not a ComfyUI API workflow. Export “API format” from ComfyUI, or import an editor workflow.');
  return value as Prompt;
}

const UI_ONLY = new Set(['Note', 'MarkdownNote', 'Reroute', 'PrimitiveNode']);
const SEED_MODES = ['randomize', 'fixed', 'increment', 'decrement'];

/** The widget names, in saved order, that a node's `widgets_values` array holds. */
function widgetKeys(node: UiNode, definitions: NodeDefinitions): string[] {
  const definition = definitions[node.type];
  const declared = { ...definition?.input.required, ...definition?.input.optional };
  const widgetInputs = node.inputs?.filter(input => input.widget) ?? [];
  return widgetInputs.length
    ? widgetInputs.map(input => input.widget?.name || input.name)
    : Object.keys(declared).filter(key => {
      const [type, options] = declared[key];
      return !options?.forceInput && (Array.isArray(type) || ['INT', 'FLOAT', 'STRING', 'BOOLEAN'].includes(String(type)));
    });
}

function uiToPrompt(graph: UiGraph, definitions: NodeDefinitions): { prompt: Prompt; issues: string[] } {
  const issues: string[] = [];
  const prompt: Prompt = {};
  const nodes = new Map(graph.nodes.map(node => [String(node.id), node]));
  const links = new Map(graph.links.map(link => {
    const parsed = Array.isArray(link)
      ? { id: link[0], origin_id: link[1], origin_slot: link[2], target_id: link[3], target_slot: link[4] }
      : link;
    return [String(parsed.id), parsed];
  }));
  const uiOnly = UI_ONLY;
  const resolve = (linkId: string | number, seen = new Set<string>()): Json | undefined => {
    const link = links.get(String(linkId));
    if (!link || seen.has(String(linkId))) return undefined;
    seen.add(String(linkId));
    const source = nodes.get(String(link.origin_id));
    if (!source || source.mode === 2) return undefined;
    if (source.type === 'PrimitiveNode') return Array.isArray(source.widgets_values) ? source.widgets_values[0] : undefined;
    if (source.type === 'Reroute') {
      const upstream = source.inputs?.find(input => input.link != null)?.link;
      return upstream != null ? resolve(upstream, seen) : undefined;
    }
    if (source.mode === 4) {
      issues.push(`${source.title || source.type} #${source.id}: bypassed nodes need API-format export.`);
      return undefined;
    }
    return [String(source.id), link.origin_slot];
  };

  for (const node of graph.nodes) {
    if (uiOnly.has(node.type) || node.mode === 2) continue;
    if (node.mode === 4) continue;
    if (/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(node.type)) {
      issues.push(`${node.title || 'Subgraph'} #${node.id}: export API format to flatten this subgraph safely.`);
      continue;
    }
    const definition = definitions[node.type];
    const inputs: Record<string, Json> = {};
    const values = node.widgets_values ?? [];
    const widgets = widgetKeys(node, definitions);
    if (Array.isArray(values)) {
      let cursor = 0;
      for (const key of widgets) {
        // Upload buttons do not become execution inputs, but older saved graphs can serialize their label.
        if (key === 'upload') {
          if (cursor < values.length) cursor++;
          continue;
        }
        if (cursor >= values.length) {
          issues.push(`${node.type} #${node.id}: no saved value for ${key}.`);
          continue;
        }
        inputs[key] = values[cursor++];
        if (/seed/i.test(key) && SEED_MODES.includes(String(values[cursor]))) cursor++;
      }
      if (cursor < values.length && widgets.length === 0) {
        issues.push(`${node.type} #${node.id}: connect to the server to map its ${values.length} saved widget values.`);
      } else if (cursor < values.length) {
        issues.push(`${node.type} #${node.id}: widget ordering is ambiguous. Export API format rather than guessing.`);
      }
    } else {
      Object.assign(inputs, values);
    }
    for (const input of node.inputs ?? []) {
      if (input.link != null) {
        const value = resolve(input.link);
        if (value === undefined) issues.push(`${node.type} #${node.id}: could not resolve ${input.name}.`);
        else inputs[input.name] = value;
      }
    }
    prompt[String(node.id)] = {
      class_type: node.type, inputs, _meta: { title: node.title || node.type },
    };
    if (definition) {
      for (const key of Object.keys(definition.input.required ?? {})) {
        if (!(key in inputs)) issues.push(`${node.type} #${node.id}: required input ${key} needs API-format export.`);
      }
    }
  }
  for (const [id, node] of Object.entries(prompt)) {
    for (const [key, value] of Object.entries(node.inputs)) {
      if (Array.isArray(value) && typeof value[0] === 'string' && typeof value[1] === 'number' &&
          nodes.has(value[0]) && !prompt[value[0]]) {
        issues.push(`${node.class_type} #${id}: ${key} depends on an unsupported node.`);
      }
    }
  }
  return { prompt, issues: [...new Set(issues)] };
}

/** JSON with sorted keys, so equal content always compares and hashes equal. */
export function stableStringify(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stableStringify).join(',')}]`;
  if (value && typeof value === 'object') {
    return `{${Object.keys(value).sort().map(key => `${JSON.stringify(key)}:${stableStringify((value as Record<string, unknown>)[key])}`).join(',')}}`;
  }
  return JSON.stringify(value) ?? 'null';
}
export function hashPrompt(prompt: Prompt): string {
  let hash = 0x811c9dc5;
  for (const char of stableStringify(prompt)) hash = Math.imul(hash ^ char.charCodeAt(0), 0x01000193) >>> 0;
  return hash.toString(16).padStart(8, '0');
}
/** True when a workflow tied to a server file has edits that are not saved there. */
export const hasUnsavedEdits = (workflow: Workflow | undefined) =>
  Boolean(workflow?.serverFile && workflow.syncedHash && hashPrompt(workflow.prompt) !== workflow.syncedHash);

/**
 * Writes the current input values back into a copy of the original editor workflow, keeping its
 * layout, groups and notes. `verified` is true only when converting the patched graph reproduces
 * `prompt` exactly, so a file the app cannot map safely is never saved.
 */
export function patchEditorGraph(original: Json, prompt: Prompt, definitions: NodeDefinitions): { graph: Json; verified: boolean } {
  const graph = structuredClone(original) as unknown as UiGraph;
  if (!Array.isArray(graph.nodes) || !Array.isArray(graph.links)) return { graph: original, verified: false };
  const nodes = new Map(graph.nodes.map(node => [String(node.id), node]));
  const links = new Map(graph.links.map(link => {
    const parsed = Array.isArray(link) ? { id: link[0], origin_id: link[1] } : link;
    return [String(parsed.id), parsed];
  }));
  for (const node of graph.nodes) {
    const target = prompt[String(node.id)];
    if (!target || UI_ONLY.has(node.type)) continue;
    const values = node.widgets_values;
    const editable = (key: string) => key in target.inputs && !isLink(target.inputs[key], prompt);
    if (Array.isArray(values)) {
      let cursor = 0;
      for (const key of widgetKeys(node, definitions)) {
        if (key === 'upload') { if (cursor < values.length) cursor++; continue; }
        if (cursor >= values.length) continue;
        if (editable(key)) values[cursor] = structuredClone(target.inputs[key]);
        cursor++;
        if (/seed/i.test(key) && SEED_MODES.includes(String(values[cursor]))) cursor++;
      }
    } else if (values && typeof values === 'object') {
      for (const key of Object.keys(values)) if (editable(key)) values[key] = structuredClone(target.inputs[key]);
    }
    // A widget driven by a primitive node takes its value from that node.
    for (const input of node.inputs ?? []) {
      if (input.link == null || !editable(input.name)) continue;
      const source = nodes.get(String(links.get(String(input.link))?.origin_id));
      if (source?.type === 'PrimitiveNode' && Array.isArray(source.widgets_values)) {
        source.widgets_values[0] = structuredClone(target.inputs[input.name]);
      }
    }
  }
  const check = uiToPrompt(graph, definitions);
  const verified = check.issues.length === 0 && stableStringify(check.prompt) === stableStringify(prompt);
  return { graph: graph as unknown as Json, verified };
}

export function importWorkflow(
  raw: unknown, name: string, definitions: NodeDefinitions = {},
  source: Workflow['source'] = 'imported', server?: string,
): Workflow {
  if (!raw || typeof raw !== 'object') throw new Error('Choose a ComfyUI JSON workflow.');
  const value = raw as Record<string, unknown>;
  let prompt: Prompt;
  let issues: string[] = [];
  if (Array.isArray(value.nodes)) {
    if (!Array.isArray(value.links)) throw new Error('Editor workflow has no link table.');
    ({ prompt, issues } = uiToPrompt(value as unknown as UiGraph, definitions));
    if (!Object.keys(prompt).length) issues.push('This workflow needs API-format export before it can run.');
  } else {
    prompt = validatePrompt(value.prompt ?? raw);
  }
  return {
    id: crypto.randomUUID(), name: name.replace(/\.json$/i, ''), source, prompt,
    original: Array.isArray(value.nodes) ? raw as Json : undefined,
    issues, pinned: [], updated: Date.now(), server,
  };
}

function textSources(prompt: Prompt, input: string): Set<string> {
  const results = new Set<string>();
  const visit = (id: string, seen: Set<string>) => {
    if (seen.has(id)) return;
    seen.add(id);
    const node = prompt[id];
    if (!node) return;
    if (typeof node.inputs.text === 'string' || typeof node.inputs.prompt === 'string') results.add(id);
    for (const value of Object.values(node.inputs)) if (isLink(value, prompt)) visit(value[0], seen);
  };
  for (const node of Object.values(prompt)) {
    if (/sampler/i.test(node.class_type) && isLink(node.inputs[input], prompt)) visit(node.inputs[input][0], new Set());
  }
  return results;
}

export function controlsFor(prompt: Prompt, definitions: NodeDefinitions = {}): Control[] {
  const positives = textSources(prompt, 'positive');
  const negatives = textSources(prompt, 'negative');
  const controls: Control[] = [];
  for (const [id, node] of Object.entries(prompt)) {
    const definition = definitions[node.class_type];
    const declared = { ...definition?.input.required, ...definition?.input.optional };
    for (const [key, value] of Object.entries(node.inputs)) {
      if (isLink(value, prompt)) continue;
      const [type, options = {}] = declared[key] ?? [typeof value, {}];
      const choices = Array.isArray(type) ? type : undefined;
      let group: Control['group'] = 'Other';
      let label = humanize(key);
      let kind: Control['kind'] = typeof value === 'number' ? 'number'
        : typeof value === 'boolean' ? 'boolean' : typeof value === 'string' ? 'text' : 'json';
      if (choices) kind = 'select';
      if (key === 'image' && /loadimage/i.test(node.class_type)) {
        group = 'Reference images'; kind = 'image';
      } else if (['text', 'prompt', 'positive', 'negative'].includes(key) && typeof value === 'string') {
        group = 'Prompt';
        label = negatives.has(id) ? 'Negative prompt' : positives.has(id) ? 'Prompt' : (node._meta?.title || humanize(key));
      } else if (['width', 'height', 'batch_size', 'length', 'frames', 'frame_rate'].includes(key)) {
        group = 'Image';
      } else if (/seed|steps|cfg|sampler|scheduler|denoise|strength|ckpt_name|unet_name|clip_name|vae_name|lora_name|model_name|guidance/.test(key)) {
        group = 'Sampling';
      }
      controls.push({
        id: `${id}:${key}`, nodeId: id, key, label, value, kind, group, options: choices,
        nodeTitle: node._meta?.title || definition?.display_name || node.class_type,
        min: typeof options.min === 'number' ? options.min : undefined,
        max: typeof options.max === 'number' ? options.max : undefined,
        step: typeof options.step === 'number' ? options.step : undefined,
      });
    }
  }
  return controls.sort((a, b) => Number(a.label === 'Negative prompt') - Number(b.label === 'Negative prompt'));
}

export function promptText(prompt: Prompt): string {
  const controls = controlsFor(prompt);
  return String(controls.find(control => control.label === 'Prompt')?.value
    ?? controls.find(control => control.group === 'Prompt' && control.label !== 'Negative prompt')?.value ?? '');
}

export function withInput(prompt: Prompt, nodeId: string, key: string, value: Json): Prompt {
  return { ...prompt, [nodeId]: { ...prompt[nodeId], inputs: { ...prompt[nodeId].inputs, [key]: value } } };
}

export function runPrompt(prompt: Prompt, seedMode: 'random' | 'fixed' | 'increment', iteration: number): Prompt {
  const result = structuredClone(prompt);
  for (const node of Object.values(result)) {
    for (const [key, value] of Object.entries(node.inputs)) {
      if (/^(seed|noise_seed)$/.test(key) && typeof value === 'number') {
        if (seedMode === 'random') {
          const bytes = crypto.getRandomValues(new Uint32Array(2));
          node.inputs[key] = (bytes[0] & 0xffff) * 0x100000000 + bytes[1];
        } else if (seedMode === 'increment') node.inputs[key] = value + iteration;
      }
    }
  }
  return result;
}

/**
 * Leaves nodes out of a run the way ComfyUI's bypass does: whatever read a bypassed node's output reads the
 * node's own input of the same type instead (by declared type when known, else the nth linked input).
 */
export function bypassNodes(prompt: Prompt, ids: string[] = [], definitions: NodeDefinitions = {}): Prompt {
  const skip = new Set(ids.filter(id => prompt[id]));
  if (!skip.size) return prompt;
  const passThrough = (link: [string, number], seen = new Set<string>()): Json => {
    const [id, slot] = link;
    if (!skip.has(id) || seen.has(id)) return link;
    seen.add(id);
    const node = prompt[id];
    const definition = definitions[node.class_type];
    const declared = { ...definition?.input.required, ...definition?.input.optional };
    const links = Object.entries(node.inputs).filter(([, value]) => isLink(value, prompt)) as [string, [string, number]][];
    const type = definition?.output?.[slot];
    const match = (type && links.find(([key]) => declared[key]?.[0] === type)) || links[slot];
    return match ? passThrough(match[1], seen) : link;
  };
  const result: Prompt = {};
  for (const [id, node] of Object.entries(prompt)) {
    if (skip.has(id)) continue;
    result[id] = { ...node, inputs: Object.fromEntries(Object.entries(node.inputs).map(([key, value]) =>
      [key, isLink(value, prompt) ? passThrough(value) : value])) };
  }
  return result;
}

/**
 * The prompt to submit for a run. `save` turns image preview nodes into SaveImage and `preview` turns
 * SaveImage into PreviewImage. The workflow itself is never changed, so write-back to the server is unaffected.
 */
export function applyOutputMode(prompt: Prompt, mode: OutputMode, workflowName = 'Studio'): Prompt {
  if (mode === 'workflow') return prompt;
  const from = mode === 'save' ? 'PreviewImage' : 'SaveImage';
  if (!Object.values(prompt).some(node => node.class_type === from)) return prompt;
  const result = structuredClone(prompt);
  for (const node of Object.values(result)) {
    if (node.class_type !== from) continue;
    if (mode === 'save') {
      node.class_type = 'SaveImage';
      node.inputs.filename_prefix = `ComfyStudio/${workflowName.replace(/[^\w.-]+/g, '_').replace(/^[._]+|[._]+$/g, '') || 'Studio'}`;
    } else {
      node.class_type = 'PreviewImage';
      delete node.inputs.filename_prefix;
    }
  }
  return result;
}

/** Whether a run of this prompt keeps its images (any Save node) or only previews them (temp files). */
export function outputKind(prompt: Prompt): 'saved' | 'temporary' | 'mixed' | 'unknown' {
  const classes = Object.values(prompt).map(node => node.class_type);
  const saves = classes.some(name => /^Save/.test(name));
  const previews = classes.includes('PreviewImage');
  return saves && previews ? 'mixed' : saves ? 'saved' : previews ? 'temporary' : 'unknown';
}

export function workflowProblems(workflow: Workflow, definitions: NodeDefinitions): string[] {
  const problems = [...workflow.issues];
  if (!Object.keys(definitions).length) return problems;
  for (const [id, node] of Object.entries(workflow.prompt)) {
    if (workflow.bypassed?.includes(id)) continue;
    const definition = definitions[node.class_type];
    if (!definition) {
      problems.push(`Missing node: ${node.class_type} #${id}. Install it on the server, not in this app.`);
      continue;
    }
    const declared = { ...definition.input.required, ...definition.input.optional };
    for (const [key, value] of Object.entries(node.inputs)) {
      const choices = declared[key]?.[0];
      if (Array.isArray(choices) && choices.length && !isLink(value, workflow.prompt) &&
          !choices.some(choice => JSON.stringify(choice) === JSON.stringify(value)) &&
          /name$/.test(key)) problems.push(`${node.class_type} #${id}: ${String(value)} is not available on this server.`);
    }
  }
  return [...new Set(problems)];
}

export function resultsFromHistory(history: History, server: string): Result[] {
  const results: Result[] = [];
  for (const [promptId, entry] of Object.entries(history)) {
    if (!entry.prompt || !entry.outputs) continue;
    const prompt = entry.prompt[2] ?? {};
    const extra = entry.prompt[3] ?? {};
    const messages = entry.status?.messages ?? [];
    const start = messages.find(([event]) => event === 'execution_start')?.[1].timestamp;
    const end = [...messages].reverse().find(([event]) => ['execution_success', 'execution_error'].includes(event))?.[1].timestamp;
    for (const [nodeId, output] of Object.entries(entry.outputs)) {
      for (const values of Object.values(output)) {
        if (!Array.isArray(values)) continue;
        for (const value of values) {
          if (!value || typeof value !== 'object' || Array.isArray(value) || typeof value.filename !== 'string') continue;
          const asset = {
            filename: value.filename,
            subfolder: typeof value.subfolder === 'string' ? value.subfolder : '',
            type: typeof value.type === 'string' ? value.type : 'output',
          };
          const extension = asset.filename.split('.').pop()?.toLowerCase() ?? '';
          results.push({
            id: `${server}|${promptId}|${nodeId}|${asset.subfolder}/${asset.filename}`,
            promptId, nodeId, asset, prompt,
            title: promptText(prompt) || asset.filename,
            workflow: typeof extra.studio_workflow === 'string' ? extra.studio_workflow : 'Server history',
            created: typeof extra.create_time === 'number' ? extra.create_time : typeof start === 'number' ? start : 0,
            duration: typeof start === 'number' && typeof end === 'number' ? (end - start) / 1000 : null,
            media: ['mp4', 'webm', 'mov', 'mkv'].includes(extension) ? 'video'
              : ['wav', 'mp3', 'flac', 'ogg'].includes(extension) ? 'audio' : 'image',
            server,
            byStudio: typeof extra.studio_workflow === 'string',
          });
        }
      }
    }
  }
  return results.sort((a, b) => b.created - a.created);
}

export function graphLayout(prompt: Prompt) {
  const levels = new Map<string, number>();
  const visit = (id: string, seen: Set<string>): number => {
    if (levels.has(id)) return levels.get(id)!;
    if (seen.has(id)) return 0;
    const next = new Set(seen).add(id);
    const inputs = Object.values(prompt[id]?.inputs ?? {}).filter(value => isLink(value, prompt)) as [string, number][];
    const level = inputs.length ? Math.max(...inputs.map(([source]) => visit(source, next))) + 1 : 0;
    levels.set(id, level);
    return level;
  };
  const rows = new Map<number, number>();
  return Object.keys(prompt).map(id => {
    const level = visit(id, new Set());
    const row = rows.get(level) ?? 0;
    rows.set(level, row + 1);
    return { id, x: 24 + level * 260, y: 24 + row * 126, node: prompt[id] };
  });
}

export function starterWorkflow(): Workflow {
  const prompt: Prompt = {
    '1': { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: '' }, _meta: { title: 'Checkpoint' } },
    '2': { class_type: 'CLIPTextEncode', inputs: { text: '', clip: ['1', 1] }, _meta: { title: 'Prompt' } },
    '3': { class_type: 'CLIPTextEncode', inputs: { text: '', clip: ['1', 1] }, _meta: { title: 'Negative prompt' } },
    '4': { class_type: 'EmptyLatentImage', inputs: { width: 1024, height: 1024, batch_size: 1 } },
    '5': { class_type: 'KSampler', inputs: { model: ['1', 0], positive: ['2', 0], negative: ['3', 0],
      latent_image: ['4', 0], seed: 42, steps: 28, cfg: 7, sampler_name: 'euler', scheduler: 'normal', denoise: 1 } },
    '6': { class_type: 'VAEDecode', inputs: { samples: ['5', 0], vae: ['1', 2] } },
    '7': { class_type: 'SaveImage', inputs: { images: ['6', 0], filename_prefix: 'ComfyStudio' } },
  };
  return { id: 'starter-sdxl', name: 'Text to image', source: 'starter', prompt,
    issues: [], pinned: [], updated: 0 };
}

export function errorMessage(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error);
  try {
    const parsed = JSON.parse(raw);
    const details = Object.entries(parsed.node_errors ?? {}).flatMap(([id, node]) => {
      const typed = node as { errors?: { message?: string; details?: string }[] };
      return (typed.errors ?? []).map(item => `Node #${id}: ${item.message ?? ''} ${item.details ?? ''}`.trim());
    });
    return [parsed.error?.message ?? parsed.message ?? 'ComfyUI rejected this run.', ...details].join('\n');
  } catch { return raw; }
}
