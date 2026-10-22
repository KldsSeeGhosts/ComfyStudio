import type { Control, History, Json, NodeDefinition, NodeDefinitions, OutputMode, Prompt, Result, Workflow } from './types';
import { canonicalJson, isSavedStateSignature, savedStateSignature } from './savedState';

interface UiInput {
  name: string;
  type?: string;
  link?: number | string | null;
  widget?: { name?: string } | null;
}
interface UiOutput {
  name?: string;
  type?: string;
  links?: (number | string)[] | null;
}
interface UiNode {
  id: number | string;
  type: string;
  title?: string;
  mode?: number;
  inputs?: UiInput[];
  outputs?: UiOutput[];
  pos?: unknown;
  size?: unknown;
  widgets_values?: Json[] | Record<string, Json> | null;
}
type UiLink = [number | string, number | string, number, number | string, number, string?] | {
  id: number | string; origin_id: number | string; origin_slot: number; target_id: number | string; target_slot: number; type?: string;
};
interface UiGraph {
  nodes: UiNode[];
  links: UiLink[];
  definitions?: Json;
  last_node_id?: unknown;
  last_link_id?: unknown;
  state?: unknown;
}

const FIELD_LABELS: Record<string, string> = {
  ckpt_name: 'Model', unet_name: 'Model', sampler_name: 'Sampler', scheduler: 'Scheduler',
  cfg: 'CFG scale', denoise: 'Denoise', lora_name: 'LoRA', clip_name: 'Text encoder',
  vae_name: 'VAE', noise_seed: 'Seed', batch_size: 'Batch size', strength_model: 'LoRA strength',
};
export const humanize = (value: string) => Object.hasOwn(FIELD_LABELS, value) ? FIELD_LABELS[value] :
  value.replace(/_/g, ' ').replace(/\b(cfg|vae|clip|lora)\b/gi, word => word.toUpperCase())
    .replace(/^./, letter => letter.toUpperCase());

export function isLink(value: Json, prompt: Prompt): value is [string, number] {
  return Array.isArray(value) && value.length === 2 &&
    typeof value[0] === 'string' && Number.isInteger(value[1]) && Number(value[1]) >= 0 && Object.hasOwn(prompt, value[0]);
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  Boolean(value) && typeof value === 'object' && !Array.isArray(value);
const definitionFor = (definitions: NodeDefinitions, type: string) =>
  Object.hasOwn(definitions, type) ? definitions[type] : undefined;

export function validatePrompt(value: unknown): Prompt {
  canonicalJson(value);
  if (!isRecord(value)) throw new Error('The workflow must be a JSON object.');
  const entries = Object.entries(value);
  if (!entries.length || entries.some(([, node]) =>
    !isRecord(node) || typeof node.class_type !== 'string' || !node.class_type.trim() ||
    !isRecord(node.inputs) ||
    (node._meta != null && (!isRecord(node._meta) ||
      (node._meta.title != null && typeof node._meta.title !== 'string')))
  )) throw new Error('This is not a ComfyUI API workflow. Export “API format” from ComfyUI, or import an editor workflow.');
  return value as Prompt;
}

function isEditorGraph(value: unknown): value is UiGraph {
  if (!isRecord(value) || !Array.isArray(value.nodes) || !Array.isArray(value.links)) return false;
  const id = (item: unknown) => typeof item === 'string' ? item.length > 0 : Number.isSafeInteger(item) && Number(item) >= 0;
  const slot = (item: unknown) => Number.isSafeInteger(item) && Number(item) >= 0;
  return value.nodes.every(node => isRecord(node) && id(node.id) && typeof node.type === 'string' && node.type.length > 0 &&
    (node.title == null || typeof node.title === 'string') &&
    (node.inputs == null || (Array.isArray(node.inputs) && node.inputs.every(input => isRecord(input) &&
      typeof input.name === 'string' && (input.link == null || id(input.link)) &&
      (input.widget == null || (isRecord(input.widget) && (input.widget.name == null || typeof input.widget.name === 'string')))))) &&
    (node.widgets_values == null || Array.isArray(node.widgets_values) || isRecord(node.widgets_values))) &&
    value.links.every(link => Array.isArray(link)
      ? link.length >= 6 && id(link[0]) && id(link[1]) && slot(link[2]) && id(link[3]) && slot(link[4])
      : isRecord(link) && id(link.id) && id(link.origin_id) && slot(link.origin_slot) && id(link.target_id) && slot(link.target_slot));
}

const UI_ONLY = new Set(['Note', 'MarkdownNote', 'Reroute', 'PrimitiveNode']);
const SEED_MODES = ['randomize', 'fixed', 'increment', 'decrement'];

function declaredInputs(definition: NodeDefinition | undefined) {
  const result = { ...definition?.input.required, ...definition?.input.optional };
  const order = [...(definition?.input_order?.required ?? []), ...(definition?.input_order?.optional ?? [])];
  return Object.assign(Object.create(null), Object.fromEntries([...new Set([...order, ...Object.keys(result)])]
    .filter(key => Object.hasOwn(result, key)).map(key => {
      const [type, options] = result[key];
      return [key, type === 'COMBO' && Array.isArray(options?.options) ? [options.options, options] : result[key]];
    }))) as Record<string, [string | Json[], Record<string, Json>?]>;
}

/** The widget names, in saved order, that a node's `widgets_values` array holds. */
function widgetKeys(node: UiNode, definitions: NodeDefinitions): string[] {
  const declared = declaredInputs(definitionFor(definitions, node.type));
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
  const prompt: Prompt = Object.create(null);
  const nodes = new Map(graph.nodes.map(node => [String(node.id), node]));
  const links = new Map(graph.links.map(link => {
    const parsed = Array.isArray(link)
      ? { id: link[0], origin_id: link[1], origin_slot: link[2], target_id: link[3], target_slot: link[4] }
      : link;
    return [String(parsed.id), parsed];
  }));
  if (nodes.size !== graph.nodes.length) issues.push('This workflow has duplicate node ids. Export API format instead.');
  if (links.size !== graph.links.length) issues.push('This workflow has duplicate link ids. Export API format instead.');
  const uiOnly = UI_ONLY;
  const resolve = (initial: string | number): Json | undefined => {
    let linkId = initial;
    const seen = new Set<string>();
    while (true) {
      const link = links.get(String(linkId));
      if (!link || seen.has(String(linkId))) return undefined;
      seen.add(String(linkId));
      const source = nodes.get(String(link.origin_id));
      if (!source || source.mode === 2) return undefined;
      if (source.type === 'PrimitiveNode') return Array.isArray(source.widgets_values) ? source.widgets_values[0] : undefined;
      if (source.type === 'Reroute') {
        const upstream = source.inputs?.find(input => input.link != null)?.link;
        if (upstream == null) return undefined;
        linkId = upstream;
        continue;
      }
      if (source.mode === 4) {
        issues.push(`${source.title || source.type} #${source.id}: bypassed nodes need API-format export.`);
        return undefined;
      }
      return [String(source.id), link.origin_slot];
    }
  };

  for (const node of graph.nodes) {
    if (uiOnly.has(node.type) || node.mode === 2) continue;
    if (node.mode === 4) {
      issues.push(`${node.title || node.type} #${node.id}: bypassed nodes need API-format export.`);
      continue;
    }
    if (/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(node.type)) {
      issues.push(`${node.title || 'Subgraph'} #${node.id}: export API format to flatten this subgraph safely.`);
      continue;
    }
    const definition = definitionFor(definitions, node.type);
    const inputs: Record<string, Json> = Object.create(null);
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
        const link = links.get(String(input.link));
        if (link && String(link.target_id) !== String(node.id)) {
          issues.push(`${node.type} #${node.id}: ${input.name} has a mismatched link target.`);
          continue;
        }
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

/** JSON with sorted keys, so equal content always compares equal. */
export const stableStringify = canonicalJson;
/** A versioned SHA-256 signature of canonical JSON, kept under its historical public name. */
export const hashPrompt = (prompt: Prompt): string => savedStateSignature(prompt);
/** Recipes also save pin and bypass settings, whereas ComfyUI editor files do not. */
export function hashWorkflowState(workflow: Pick<Workflow, 'prompt' | 'pinned' | 'bypassed' | 'serverFile'>): string {
  return workflow.serverFile?.startsWith('comfy-studio/recipes/')
    ? savedStateSignature({ prompt: workflow.prompt, pinned: [...new Set(workflow.pinned)].sort(), bypassed: [...new Set(workflow.bypassed)].sort() })
    : hashPrompt(workflow.prompt);
}
/** True when a workflow tied to a server file has edits that are not saved there. */
export function hasUnsavedEdits(workflow: Workflow | undefined): boolean {
  if (!workflow?.serverFile) return false;
  // Missing or legacy signatures cannot prove equality. Keep these local copies on refresh.
  if (!isSavedStateSignature(workflow.syncedHash)) return true;
  try { return hashWorkflowState(workflow) !== workflow.syncedHash; }
  catch { return true; }
}

const LORA_CLASSES = new Set(['LoraLoader', 'LoraLoaderModelOnly']);
const isLoraType = (type: string, definitions: NodeDefinitions) =>
  LORA_CLASSES.has(type) || Object.hasOwn(declaredInputs(definitionFor(definitions, type)), 'lora_name');
const linkParts = (link: UiLink) => Array.isArray(link)
  ? { id: link[0], origin_id: link[1], origin_slot: link[2], target_id: link[3], target_slot: link[4] }
  : link;
const counter = (value: unknown) => Number.isSafeInteger(Number(value)) && value !== null && value !== '' ? Number(value) : 0;
const point = (value: unknown, fallback: [number, number]): [number, number] => {
  const item = value as Record<number, unknown> | null | undefined;
  const x = Number(item?.[0]), y = Number(item?.[1]);
  return Number.isFinite(x) && Number.isFinite(y) ? [x, y] : fallback;
};

/**
 * Mirrors LoRA loaders added or removed in `prompt` into the editor graph: new nodes with their links, removed
 * nodes with theirs, and the consumers rewired. Anything else that differs is left alone, so the round-trip
 * check in `patchEditorGraph` fails and the workflow stays recipe-only.
 */
function mirrorLoraStructure(graph: UiGraph, prompt: Prompt, definitions: NodeDefinitions) {
  const present = new Set(graph.nodes.map(node => String(node.id)));
  const added = new Set(Object.keys(prompt).filter(id => !present.has(id) && isLoraType(prompt[id].class_type, definitions)));
  const removed = new Set(graph.nodes.filter(node => !Object.hasOwn(prompt, String(node.id)) && !node.mode &&
    isLoraType(node.type, definitions)).map(node => String(node.id)));
  if (!added.size && !removed.size) return;
  const byId = () => new Map(graph.nodes.map(node => [String(node.id), node]));
  const asObjects = graph.links.length > 0 && !Array.isArray(graph.links[0]);
  let nextLink = Math.max(counter(graph.last_link_id), counter(isRecord(graph.state) ? graph.state.lastLinkId : 0),
    ...graph.links.map(link => counter(linkParts(link).id))) + 1;
  const dropLink = (linkId: number | string, nodes: Map<string, UiNode>) => {
    const index = graph.links.findIndex(link => String(linkParts(link).id) === String(linkId));
    if (index < 0) return;
    const link = linkParts(graph.links[index]);
    graph.links.splice(index, 1);
    const output = nodes.get(String(link.origin_id))?.outputs?.[link.origin_slot];
    if (output?.links) output.links = output.links.filter(item => String(item) !== String(linkId));
    const input = nodes.get(String(link.target_id))?.inputs?.[link.target_slot];
    if (input && String(input.link) === String(linkId)) input.link = null;
  };

  // Removed loaders take every link that touches them along.
  let nodes = byId();
  const detached = new Set<string>();
  for (const link of [...graph.links].map(linkParts)) {
    if (removed.has(String(link.target_id)) || removed.has(String(link.origin_id))) {
      if (removed.has(String(link.origin_id))) detached.add(`${link.target_id}:${link.target_slot}`);
      dropLink(link.id, nodes);
    }
  }
  graph.nodes = graph.nodes.filter(node => !removed.has(String(node.id)));

  // New loaders sit below the node their model comes from.
  let stacked = 0;
  for (const id of added) {
    const node = prompt[id];
    const definition = definitionFor(definitions, node.class_type);
    if (!definition) continue;
    const declared = declaredInputs(definition);
    const widgets = widgetKeys({ id, type: node.class_type }, definitions);
    const sockets = Object.keys(declared).filter(key => !widgets.includes(key));
    const model = node.inputs.model;
    const source = isLink(model, prompt) ? nodes.get(model[0]) : undefined;
    const [x, y] = point(source?.pos, [0, 0]);
    const [, height] = point(source?.size, [315, 98]);
    graph.nodes.push({
      id: /^\d+$/.test(id) ? Number(id) : id, type: node.class_type, title: node._meta?.title ?? node.class_type,
      pos: [x, y + height + 60 + stacked++ * 160], size: [315, sockets.length > 1 ? 126 : 82], flags: {},
      order: graph.nodes.length, mode: 0,
      inputs: sockets.map(key => ({ name: key, type: String(declared[key][0]), link: null })),
      outputs: (definition.output ?? []).map((type, slot) => ({ name: type, type, links: [], slot_index: slot })),
      properties: { 'Node name for S&R': node.class_type },
      widgets_values: widgets.map(key => structuredClone(node.inputs[key] ?? null)),
    } as UiNode);
  }

  // Inputs that now read from a new loader, belong to one, or lost their source are reconnected as the prompt says.
  nodes = byId();
  for (const [id, node] of Object.entries(prompt)) {
    const target = nodes.get(id);
    if (!target?.inputs) continue;
    target.inputs.forEach((input, slot) => {
      const value = node.inputs[input.name];
      if (!isLink(value, prompt)) return;
      if (!added.has(id) && !added.has(value[0]) && !detached.has(`${target.id}:${slot}`)) return;
      const origin = nodes.get(value[0]);
      if (!origin) return;
      if (input.link != null) dropLink(input.link, nodes);
      const linkId = nextLink++;
      const type = origin.outputs?.[value[1]]?.type ?? input.type ?? '*';
      graph.links.push(asObjects
        ? { id: linkId, origin_id: origin.id, origin_slot: value[1], target_id: target.id, target_slot: slot, type }
        : [linkId, origin.id, value[1], target.id, slot, type]);
      input.link = linkId;
      const output = origin.outputs?.[value[1]];
      if (output) output.links = [...(output.links ?? []), linkId];
    });
  }

  const lastNode = Math.max(counter(graph.last_node_id), ...graph.nodes.map(node => counter(node.id)));
  if (graph.last_node_id !== undefined) graph.last_node_id = lastNode;
  if (graph.last_link_id !== undefined) graph.last_link_id = nextLink - 1;
  if (isRecord(graph.state)) {
    if (graph.state.lastNodeId !== undefined) graph.state.lastNodeId = Math.max(counter(graph.state.lastNodeId), lastNode);
    if (graph.state.lastLinkId !== undefined) graph.state.lastLinkId = nextLink - 1;
  }
}

/**
 * Writes the current input values back into a copy of the original editor workflow, keeping its
 * layout, groups and notes. `verified` is true only when converting the patched graph reproduces
 * `prompt` exactly, so a file the app cannot map safely is never saved.
 */
export function patchEditorGraph(original: Json, prompt: Prompt, definitions: NodeDefinitions): { graph: Json; verified: boolean } {
  try { canonicalJson(original); canonicalJson(prompt); }
  catch { return { graph: original, verified: false }; }
  if (!isEditorGraph(original)) return { graph: original, verified: false };
  const graph = structuredClone(original) as unknown as UiGraph;
  mirrorLoraStructure(graph, prompt, definitions);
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
  canonicalJson(raw);
  if (!raw || typeof raw !== 'object') throw new Error('Choose a ComfyUI JSON workflow.');
  const value = raw as Record<string, unknown>;
  let prompt: Prompt;
  let issues: string[] = [];
  if (Array.isArray(value.nodes)) {
    if (!Array.isArray(value.links)) throw new Error('Editor workflow has no link table.');
    if (!isEditorGraph(value)) throw new Error('This editor workflow contains malformed nodes or links. Export API format from ComfyUI instead.');
    ({ prompt, issues } = uiToPrompt(value, definitions));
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
  const pending: string[] = [];
  for (const node of Object.values(prompt)) {
    if (/sampler/i.test(node.class_type) && isLink(node.inputs[input], prompt)) pending.push(node.inputs[input][0]);
  }
  const seen = new Set<string>();
  while (pending.length) {
    const id = pending.pop()!;
    if (seen.has(id)) continue;
    seen.add(id);
    const node = prompt[id];
    if (typeof node.inputs.text === 'string' || typeof node.inputs.prompt === 'string') results.add(id);
    for (const value of Object.values(node.inputs)) if (isLink(value, prompt)) pending.push(value[0]);
  }
  return results;
}

export function controlsFor(prompt: Prompt, definitions: NodeDefinitions = {}): Control[] {
  const positives = textSources(prompt, 'positive');
  const negatives = textSources(prompt, 'negative');
  const controls: Control[] = [];
  for (const [id, node] of Object.entries(prompt)) {
    const definition = definitionFor(definitions, node.class_type);
    const declared = declaredInputs(definition);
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
  const skip = new Set(ids.filter(id => Object.hasOwn(prompt, id)));
  if (!skip.size) return prompt;
  const resolved = new Map<string, [string, number]>();
  const passThrough = (initial: [string, number]): [string, number] => {
    let link = initial;
    const path: string[] = [];
    const seen = new Set<string>();
    while (skip.has(link[0])) {
      const [id, slot] = link;
      const cacheKey = JSON.stringify(link);
      if (resolved.has(cacheKey)) { link = resolved.get(cacheKey)!; break; }
      if (seen.has(id)) throw new Error(`Cannot bypass node #${id}: its connections contain a cycle. Turn the node back on.`);
      seen.add(id);
      path.push(cacheKey);
      const node = prompt[id];
      const definition = definitionFor(definitions, node.class_type);
      const declared = declaredInputs(definition);
      const links = Object.entries(node.inputs).filter(([, value]) => isLink(value, prompt)) as [string, [string, number]][];
      const type = definition?.output?.[slot];
      const matches = type ? links.filter(([key]) => declared[key]?.[0] === type) : [];
      const match = definition?.output ? (matches.length === 1 ? matches[0] : undefined) : links[slot];
      if (!match) throw new Error(`Cannot bypass ${node.class_type} #${id}: output ${slot} has no unambiguous matching input. Turn the node back on.`);
      link = match[1];
    }
    for (const key of path) resolved.set(key, link);
    return link;
  };
  const result: Prompt = Object.create(null);
  for (const [id, node] of Object.entries(prompt)) {
    if (skip.has(id)) continue;
    result[id] = { ...node, inputs: Object.fromEntries(Object.entries(node.inputs).map(([key, value]) =>
      [key, isLink(value, prompt) ? passThrough(value) : value])) };
  }
  return result;
}

export interface LoraTarget {
  /** `LoraLoader` when the text encoders' CLIP comes from the same model loader, else `LoraLoaderModelOnly`. */
  type: 'LoraLoader' | 'LoraLoaderModelOnly';
  /** The outputs a new LoRA goes after: the last LoRA in each chain, or the loader itself. */
  model: [string, number];
  clip?: [string, number];
}

/**
 * Where a new LoRA would go: walks back from every sampler's model and every prompt encoder's clip, through
 * nodes with a single input of that type, to the loader. Throws instead of guessing when the paths disagree.
 */
export function loraTarget(prompt: Prompt, definitions: NodeDefinitions): LoraTarget {
  const typeOf = (node: Prompt[string], key: string) => {
    const definition = definitionFor(definitions, node.class_type);
    if (definition) { const type = declaredInputs(definition)[key]?.[0]; return typeof type === 'string' ? type : undefined; }
    return key === 'model' ? 'MODEL' : key === 'clip' ? 'CLIP' : undefined;
  };
  const linksOf = (id: string, type: string) => Object.entries(prompt[id].inputs)
    .filter(([key, value]) => isLink(value, prompt) && typeOf(prompt[id], key) === type).map(([, value]) => value as [string, number]);
  const walk = (start: [string, number], type: string) => {
    let link = start;
    let after: [string, number] | undefined;
    const seen = new Set<string>();
    while (true) {
      const [id] = link;
      if (seen.has(id)) throw new Error(`The ${type} connections loop back on themselves, so a LoRA can't be placed.`);
      seen.add(id);
      if (!after && isLoraType(prompt[id].class_type, definitions)) after = link;
      const upstream = linksOf(id, type);
      if (upstream.length > 1) throw new Error(`${prompt[id]._meta?.title || prompt[id].class_type} #${id} combines several ${type} inputs, so it's unclear where a LoRA goes.`);
      if (!upstream.length) return { root: id, after: after ?? link };
      link = upstream[0];
    }
  };
  const chain = (sinks: string[], type: string) => {
    const paths = sinks.flatMap(id => linksOf(id, type)).map(link => walk(link, type));
    const places = new Set(paths.map(path => JSON.stringify(path.after)));
    if (new Set(paths.map(path => path.root)).size > 1) throw new Error(`The samplers use more than one ${type} loader, so it's unclear which one gets the LoRA.`);
    if (places.size > 1) throw new Error(`The samplers take ${type} through different LoRA chains, so it's unclear where a LoRA goes.`);
    return paths[0] as (typeof paths)[number] | undefined;
  };
  const samplers = Object.keys(prompt).filter(id => /sampler|guider/i.test(prompt[id].class_type));
  const model = chain(samplers, 'MODEL');
  if (!model) throw new Error('No sampler takes a model here, so there is nowhere to add a LoRA.');
  // Text encoders are whatever turns CLIP into something else upstream of a sampler: CLIPTextEncode, its SDXL
  // and Flux variants, or encoders behind a guider. LoRAs and CLIP patches only pass CLIP along.
  const upstream = new Set<string>();
  for (const pending = [...samplers]; pending.length;) {
    const id = pending.pop()!;
    if (upstream.has(id)) continue;
    upstream.add(id);
    for (const value of Object.values(prompt[id].inputs)) if (isLink(value, prompt)) pending.push(value[0]);
  }
  const encoders = [...upstream].filter(id => {
    const node = prompt[id];
    const definition = definitionFor(definitions, node.class_type);
    if (!linksOf(id, 'CLIP').length || isLoraType(node.class_type, definitions)) return false;
    return definition?.output ? !definition.output.includes('CLIP') : Object.values(node.inputs).some(value => typeof value === 'string');
  });
  const clip = chain(encoders, 'CLIP');
  const type = clip?.root === model.root ? 'LoraLoader' : 'LoraLoaderModelOnly';
  const definition = definitionFor(definitions, type);
  if (!definition) throw new Error(`This server has no ${type} node.`);
  for (const output of type === 'LoraLoader' ? ['MODEL', 'CLIP'] : ['MODEL']) {
    if (definition.output && !definition.output.includes(output)) throw new Error(`${type} on this server has no ${output} output.`);
  }
  return type === 'LoraLoader' ? { type, model: model.after, clip: clip!.after } : { type, model: model.after };
}

/** LoRA files the server offers for a loader type, from its `lora_name` choices. */
export function loraChoices(definitions: NodeDefinitions, type = 'LoraLoader'): string[] {
  const [choices] = declaredInputs(definitionFor(definitions, type)).lora_name ?? [];
  return Array.isArray(choices) ? choices.filter((choice): choice is string => typeof choice === 'string') : [];
}

/** The next node id that is free in the prompt and, for editor workflows, in the editor graph too (notes, reroutes). */
function nextNodeId(prompt: Prompt, original?: Json): string {
  const graph = isRecord(original) ? original : {};
  const taken = [...Object.keys(prompt), graph.last_node_id, isRecord(graph.state) ? graph.state.lastNodeId : 0,
    ...(Array.isArray(graph.nodes) ? graph.nodes.map(node => isRecord(node) ? node.id : 0) : [])];
  return String(Math.max(0, ...taken.map(counter)) + 1);
}

/**
 * Adds a LoRA after the last one feeding the samplers and prompt encoders, or after the model loader, and moves
 * every reader of those outputs onto it. Pass the editor graph so the new id is free there too.
 */
export function addLora(prompt: Prompt, definitions: NodeDefinitions, loraName: string, original?: Json): { prompt: Prompt; id: string } {
  const target = loraTarget(prompt, definitions);
  const definition = definitionFor(definitions, target.type)!;
  const id = nextNodeId(prompt, original);
  const slot = (type: string, fallback: number) => definition.output ? definition.output.indexOf(type) : fallback;
  const model: [string, number] = [id, slot('MODEL', 0)];
  const clip: [string, number] = [id, slot('CLIP', 1)];
  const same = (value: Json, link?: [string, number]) => Boolean(link) && isLink(value, prompt) && value[0] === link![0] && value[1] === link![1];
  const result: Prompt = Object.create(null);
  for (const [key, node] of Object.entries(prompt)) {
    result[key] = { ...node, inputs: Object.fromEntries(Object.entries(node.inputs).map(([name, value]) =>
      [name, same(value, target.model) ? model : same(value, target.clip) ? clip : value])) };
  }
  result[id] = {
    class_type: target.type,
    inputs: target.clip
      ? { model: target.model, clip: target.clip, lora_name: loraName, strength_model: 1, strength_clip: 1 }
      : { model: target.model, lora_name: loraName, strength_model: 1 },
    _meta: { title: definition.display_name || 'LoRA' },
  };
  // A model chain and clip chain that cross (one LoRA's model feeding another whose clip is used) would loop.
  const seen = new Set<string>();
  for (const pending = Object.values(result[id].inputs).filter(value => isLink(value, result)).map(value => (value as [string, number])[0]); pending.length;) {
    const node = pending.pop()!;
    if (node === id) throw new Error('The model and text encoder chains cross here, so it\'s unclear where a LoRA goes.');
    if (seen.has(node)) continue;
    seen.add(node);
    for (const value of Object.values(result[node].inputs)) if (isLink(value, result)) pending.push(value[0]);
  }
  return { prompt: result, id };
}

/** Takes a LoRA out for good: whatever read its outputs reads its own inputs again, as with the bypass. */
export function removeLora(prompt: Prompt, nodeId: string, definitions: NodeDefinitions = {}): Prompt {
  if (!Object.hasOwn(prompt, nodeId) || !isLoraType(prompt[nodeId].class_type, definitions)) {
    throw new Error(`Node #${nodeId} is not a LoRA loader.`);
  }
  return bypassNodes(prompt, [nodeId], definitions);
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
  if (workflow.bypassed?.length) {
    try { bypassNodes(workflow.prompt, workflow.bypassed, definitions); }
    catch (cause) { problems.push(errorMessage(cause)); }
  }
  if (!Object.keys(definitions).length) return problems;
  for (const [id, node] of Object.entries(workflow.prompt)) {
    if (workflow.bypassed?.includes(id)) continue;
    const definition = definitionFor(definitions, node.class_type);
    if (!definition) {
      problems.push(`Missing node: ${node.class_type} #${id}. Install it on the server, not in this app.`);
      continue;
    }
    const declared = declaredInputs(definition);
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
    let title: string | undefined;
    for (const [nodeId, output] of Object.entries(entry.outputs)) {
      for (const values of Object.values(output)) {
        if (!Array.isArray(values)) continue;
        for (const value of values) {
          if (!value || typeof value !== 'object' || Array.isArray(value) || typeof value.filename !== 'string') continue;
          const asset = {
            filename: value.filename,
            subfolder: typeof value.subfolder === 'string' ? value.subfolder : '',
            type: typeof value.type === 'string' ? value.type : 'output',
            revision: promptId,
          };
          const metadata = isRecord(value.metadata) ? value.metadata : {};
          const dimensions = typeof metadata.width === 'number' && Number.isSafeInteger(metadata.width) && metadata.width > 0 &&
            typeof metadata.height === 'number' && Number.isSafeInteger(metadata.height) && metadata.height > 0
            ? { width: metadata.width, height: metadata.height } : undefined;
          const extension = asset.filename.split('.').pop()?.toLowerCase() ?? '';
          title ??= promptText(prompt);
          results.push({
            id: `${server}|${promptId}|${nodeId}|${asset.subfolder}/${asset.filename}`,
            promptId, nodeId, asset, prompt,
            title: title || asset.filename,
            workflow: typeof extra.studio_workflow === 'string' ? extra.studio_workflow : 'Server history',
            created: typeof extra.create_time === 'number' ? extra.create_time : typeof start === 'number' ? start : 0,
            duration: typeof start === 'number' && typeof end === 'number' ? (end - start) / 1000 : null,
            ...(dimensions ? { dimensions } : {}),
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
  const downstream = new Map<string, string[]>();
  const remaining = new Map<string, number>();
  const ready: string[] = [];
  for (const [id, node] of Object.entries(prompt)) {
    const sources = new Set(Object.values(node.inputs).filter(value => isLink(value, prompt)).map(value => (value as [string, number])[0]));
    remaining.set(id, sources.size);
    levels.set(id, 0);
    if (!sources.size) ready.push(id);
    for (const source of sources) {
      if (!downstream.has(source)) downstream.set(source, []);
      downstream.get(source)!.push(id);
    }
  }
  for (let index = 0; index < ready.length; index++) {
    const id = ready[index];
    for (const target of downstream.get(id) ?? []) {
      levels.set(target, Math.max(levels.get(target)!, levels.get(id)! + 1));
      remaining.set(target, remaining.get(target)! - 1);
      if (remaining.get(target) === 0) ready.push(target);
    }
  }
  const rows = new Map<number, number>();
  return Object.keys(prompt).map(id => {
    const level = levels.get(id)!;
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
