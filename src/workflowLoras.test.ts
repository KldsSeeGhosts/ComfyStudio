import { describe, expect, it } from 'vitest';
import {
  addLora, bypassNodes, controlsFor, hasUnsavedEdits, hashWorkflowState, importWorkflow, loraTarget, patchEditorGraph, removeLora, starterWorkflow,
} from './workflows';
import { recipeFile, workflowFromRecipe } from './serverFiles';
import type { Json, NodeDefinitions, Prompt } from './types';

const LORAS = ['detail.safetensors', 'style.safetensors'];
const definitions: NodeDefinitions = {
  CheckpointLoaderSimple: { input: { required: { ckpt_name: [['base.safetensors']] } }, output: ['MODEL', 'CLIP', 'VAE'] },
  UNETLoader: { input: { required: { unet_name: [['unet.safetensors']] } }, output: ['MODEL'] },
  CLIPLoader: { input: { required: { clip_name: [['clip.safetensors']] } }, output: ['CLIP'] },
  CLIPTextEncode: { input: { required: { text: ['STRING', { multiline: true }], clip: ['CLIP'] } }, output: ['CONDITIONING'] },
  EmptyLatentImage: { input: { required: { width: ['INT'], height: ['INT'], batch_size: ['INT'] } }, output: ['LATENT'] },
  KSampler: {
    input: { required: {
      model: ['MODEL'], seed: ['INT'], steps: ['INT'], cfg: ['FLOAT'], sampler_name: [['euler']], scheduler: [['normal']],
      positive: ['CONDITIONING'], negative: ['CONDITIONING'], latent_image: ['LATENT'], denoise: ['FLOAT'],
    } },
    input_order: { required: ['model', 'seed', 'steps', 'cfg', 'sampler_name', 'scheduler', 'positive', 'negative', 'latent_image', 'denoise'] },
    output: ['LATENT'],
  },
  VAEDecode: { input: { required: { samples: ['LATENT'], vae: ['VAE'] } }, output: ['IMAGE'] },
  SaveImage: { output_node: true, input: { required: { images: ['IMAGE'], filename_prefix: ['STRING'] } } },
  ModelSamplingDiscrete: { input: { required: { model: ['MODEL'], sampling: [['eps']] } }, output: ['MODEL'] },
  ModelMergeSimple: { input: { required: { model1: ['MODEL'], model2: ['MODEL'], ratio: ['FLOAT'] } }, output: ['MODEL'] },
  LoraLoader: { display_name: 'Load LoRA', input: { required: {
    model: ['MODEL'], clip: ['CLIP'], lora_name: [LORAS], strength_model: ['FLOAT'], strength_clip: ['FLOAT'],
  } }, output: ['MODEL', 'CLIP'] },
  LoraLoaderModelOnly: { display_name: 'LoraLoaderModelOnly', input: { required: {
    model: ['MODEL'], lora_name: [LORAS], strength_model: ['FLOAT'],
  } }, output: ['MODEL'] },
};

// Checkpoint -> LoRA (model only) -> LoRA (model and clip) -> sampler and text encoder.
const chained = (): Prompt => ({
  1: { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } },
  2: { class_type: 'LoraLoaderModelOnly', inputs: { model: ['1', 0], lora_name: 'style.safetensors', strength_model: 0.8 } },
  3: { class_type: 'LoraLoader', inputs: { model: ['2', 0], clip: ['1', 1], lora_name: 'detail.safetensors', strength_model: 1, strength_clip: 1 } },
  4: { class_type: 'CLIPTextEncode', inputs: { text: 'a cat', clip: ['3', 1] } },
  5: { class_type: 'KSampler', inputs: { model: ['3', 0], positive: ['4', 0], negative: ['4', 0], seed: 1 } },
});

describe('adding a LoRA', () => {
  it('goes after the checkpoint in the starter workflow and takes over its model and clip readers', () => {
    const prompt = starterWorkflow().prompt;
    const before = structuredClone(prompt);
    const { prompt: next, id } = addLora(prompt, definitions, 'detail.safetensors');
    expect(id).toBe('8');
    expect(next[id]).toEqual({ class_type: 'LoraLoader', _meta: { title: 'Load LoRA' }, inputs: {
      model: ['1', 0], clip: ['1', 1], lora_name: 'detail.safetensors', strength_model: 1, strength_clip: 1 } });
    expect(next['5'].inputs.model).toEqual(['8', 0]);
    expect(next['2'].inputs.clip).toEqual(['8', 1]);
    expect(next['3'].inputs.clip).toEqual(['8', 1]);
    expect(next['6'].inputs.vae).toEqual(['1', 2]);
    expect(prompt).toEqual(before);
    expect(controlsFor(next, definitions).filter(control => control.key === 'lora_name').map(control => control.nodeId)).toEqual(['8']);
  });
  it('goes after the last LoRA already in the chain', () => {
    const { prompt, id } = addLora(chained(), definitions, 'style.safetensors');
    expect(id).toBe('6');
    expect(prompt[id].inputs).toMatchObject({ model: ['3', 0], clip: ['3', 1] });
    expect(prompt['5'].inputs.model).toEqual(['6', 0]);
    expect(prompt['4'].inputs.clip).toEqual(['6', 1]);
    expect(prompt['3'].inputs).toMatchObject({ model: ['2', 0], clip: ['1', 1] });
  });
  it('follows each chain separately when only the model passes through a LoRA', () => {
    const prompt = chained();
    delete prompt['3'];
    prompt['4'].inputs.clip = ['1', 1];
    prompt['5'].inputs.model = ['2', 0];
    expect(loraTarget(prompt, definitions)).toEqual({ type: 'LoraLoader', model: ['2', 0], clip: ['1', 1] });
  });
  it('goes before model patches that sit between the LoRAs and the sampler', () => {
    const prompt = chained();
    prompt['7'] = { class_type: 'ModelSamplingDiscrete', inputs: { model: ['3', 0], sampling: 'eps' } };
    prompt['5'].inputs.model = ['7', 0];
    const { prompt: next, id } = addLora(prompt, definitions, 'style.safetensors');
    expect(next['7'].inputs.model).toEqual([id, 0]);
    expect(next['5'].inputs.model).toEqual(['7', 0]);
  });
  it('loads the model only when the text encoder has its own loader', () => {
    const prompt: Prompt = {
      1: { class_type: 'UNETLoader', inputs: { unet_name: 'unet.safetensors' } },
      2: { class_type: 'CLIPLoader', inputs: { clip_name: 'clip.safetensors' } },
      3: { class_type: 'CLIPTextEncode', inputs: { text: 'a cat', clip: ['2', 0] } },
      4: { class_type: 'KSampler', inputs: { model: ['1', 0], positive: ['3', 0], negative: ['3', 0] } },
    };
    const { prompt: next, id } = addLora(prompt, definitions, 'detail.safetensors');
    expect(next[id]).toMatchObject({ class_type: 'LoraLoaderModelOnly', inputs: { model: ['1', 0], lora_name: 'detail.safetensors', strength_model: 1 } });
    expect(next[id].inputs).not.toHaveProperty('clip');
    expect(next['4'].inputs.model).toEqual([id, 0]);
    expect(next['3'].inputs.clip).toEqual(['2', 0]);
  });
  it('finds text encoders it cannot read text from, and encoders behind a guider', () => {
    const sdxl: Prompt = {
      1: { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } },
      2: { class_type: 'CLIPSetLastLayer', inputs: { clip: ['1', 1], stop_at_clip_layer: -2 } },
      3: { class_type: 'CLIPTextEncodeSDXL', inputs: { clip: ['2', 0], text_g: 'a cat', text_l: 'a cat' } },
      4: { class_type: 'KSampler', inputs: { model: ['1', 0], positive: ['3', 0], negative: ['3', 0] } },
    };
    const sdxlDefinitions: NodeDefinitions = { ...definitions,
      CLIPSetLastLayer: { input: { required: { clip: ['CLIP'], stop_at_clip_layer: ['INT'] } }, output: ['CLIP'] },
      CLIPTextEncodeSDXL: { input: { required: { clip: ['CLIP'], text_g: ['STRING'], text_l: ['STRING'] } }, output: ['CONDITIONING'] },
    };
    expect(loraTarget(sdxl, sdxlDefinitions)).toEqual({ type: 'LoraLoader', model: ['1', 0], clip: ['1', 1] });
    const { prompt, id } = addLora(sdxl, sdxlDefinitions, 'detail.safetensors');
    expect(prompt['2'].inputs.clip).toEqual([id, 1]);

    const guided: Prompt = {
      1: { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } },
      2: { class_type: 'CLIPTextEncode', inputs: { text: 'a cat', clip: ['1', 1] } },
      3: { class_type: 'CFGGuider', inputs: { model: ['1', 0], positive: ['2', 0], negative: ['2', 0], cfg: 4 } },
      4: { class_type: 'SamplerCustomAdvanced', inputs: { guider: ['3', 0] } },
    };
    const guidedDefinitions: NodeDefinitions = { ...definitions,
      CFGGuider: { input: { required: { model: ['MODEL'], positive: ['CONDITIONING'], negative: ['CONDITIONING'], cfg: ['FLOAT'] } }, output: ['GUIDER'] },
      SamplerCustomAdvanced: { input: { required: { guider: ['GUIDER'] } }, output: ['LATENT', 'LATENT'] },
    };
    expect(loraTarget(guided, guidedDefinitions)).toEqual({ type: 'LoraLoader', model: ['1', 0], clip: ['1', 1] });
  });
  it('picks an id that is free in the editor graph too', () => {
    const graph = { last_node_id: 40, nodes: [{ id: 41, type: 'Note' }], links: [] } as unknown as Json;
    expect(addLora(starterWorkflow().prompt, definitions, 'detail.safetensors', graph).id).toBe('42');
  });
  it('refuses unclear chains instead of guessing', () => {
    const twoCheckpoints = starterWorkflow().prompt;
    twoCheckpoints['8'] = { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } };
    twoCheckpoints['9'] = { class_type: 'KSampler', inputs: { model: ['8', 0], positive: ['2', 0], negative: ['3', 0] } };
    expect(() => addLora(twoCheckpoints, definitions, 'detail.safetensors')).toThrow('more than one MODEL loader');

    const merged = starterWorkflow().prompt;
    merged['8'] = { class_type: 'ModelMergeSimple', inputs: { model1: ['1', 0], model2: ['1', 0], ratio: 0.5 } };
    merged['5'].inputs.model = ['8', 0];
    expect(() => addLora(merged, definitions, 'detail.safetensors')).toThrow('combines several MODEL inputs');

    const branched = chained();
    branched['6'] = { class_type: 'KSampler', inputs: { model: ['2', 0], positive: ['4', 0], negative: ['4', 0] } };
    expect(() => addLora(branched, definitions, 'detail.safetensors')).toThrow('different LoRA chains');

    // LoRA A feeds LoRA B; the sampler reads A's model but the encoder reads B's clip, so a new LoRA would loop.
    const crossed: Prompt = {
      1: { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } },
      2: { class_type: 'LoraLoader', inputs: { model: ['1', 0], clip: ['1', 1], lora_name: 'style.safetensors', strength_model: 1, strength_clip: 1 } },
      3: { class_type: 'LoraLoader', inputs: { model: ['2', 0], clip: ['2', 1], lora_name: 'detail.safetensors', strength_model: 1, strength_clip: 1 } },
      4: { class_type: 'CLIPTextEncode', inputs: { text: 'a cat', clip: ['3', 1] } },
      5: { class_type: 'KSampler', inputs: { model: ['2', 0], positive: ['4', 0], negative: ['4', 0] } },
    };
    expect(() => addLora(crossed, definitions, 'detail.safetensors')).toThrow('chains cross');

    const noSampler = starterWorkflow().prompt;
    delete noSampler['5'];
    expect(() => addLora(noSampler, definitions, 'detail.safetensors')).toThrow('No sampler');

    const { LoraLoader: _, ...withoutLoader } = definitions;
    expect(() => addLora(starterWorkflow().prompt, withoutLoader, 'detail.safetensors')).toThrow('no LoraLoader node');
  });
});

describe('removing a LoRA', () => {
  it('reconnects its readers to its own inputs', () => {
    const prompt = removeLora(chained(), '3', definitions);
    expect(prompt['3']).toBeUndefined();
    expect(prompt['5'].inputs.model).toEqual(['2', 0]);
    expect(prompt['4'].inputs.clip).toEqual(['1', 1]);
    expect(removeLora(chained(), '3', definitions)).toEqual(bypassNodes(chained(), ['3'], definitions));
  });
  it('undoes an add exactly, so the workflow is no longer unsaved', () => {
    const workflow = { ...starterWorkflow(), serverFile: 'comfy-studio/recipes/test.json' };
    workflow.syncedHash = hashWorkflowState(workflow);
    const { prompt, id } = addLora(workflow.prompt, definitions, 'detail.safetensors');
    expect(hasUnsavedEdits({ ...workflow, prompt })).toBe(true);
    expect(removeLora(prompt, id, definitions)).toEqual(workflow.prompt);
    expect(hasUnsavedEdits({ ...workflow, prompt: removeLora(prompt, id, definitions) })).toBe(false);
  });
  it('only removes LoRA loaders', () => {
    expect(() => removeLora(chained(), '1', definitions)).toThrow('not a LoRA loader');
    expect(() => removeLora(chained(), '99', definitions)).toThrow('not a LoRA loader');
  });
});

type Link = [number, number, number, number, number, string];
/** The starter workflow as the ComfyUI editor saves it, with a note that holds the next free id. */
function editorGraph(format: 'arrays' | 'objects', withLora = false): Record<string, Json> {
  const links: Link[] = [
    [1, 1, 0, 5, 0, 'MODEL'], [2, 1, 1, 2, 0, 'CLIP'], [3, 1, 1, 3, 0, 'CLIP'], [4, 1, 2, 6, 1, 'VAE'],
    [5, 2, 0, 5, 1, 'CONDITIONING'], [6, 3, 0, 5, 2, 'CONDITIONING'], [7, 4, 0, 5, 3, 'LATENT'], [8, 5, 0, 6, 0, 'LATENT'], [9, 6, 0, 7, 0, 'IMAGE'],
  ];
  const nodes: Record<string, Json>[] = [
    { id: 1, type: 'CheckpointLoaderSimple', pos: [0, 100], size: [315, 98], mode: 0, outputs: [
      { name: 'MODEL', type: 'MODEL', links: [1] }, { name: 'CLIP', type: 'CLIP', links: [2, 3] }, { name: 'VAE', type: 'VAE', links: [4] },
    ], widgets_values: ['base.safetensors'] },
    { id: 2, type: 'CLIPTextEncode', title: 'Prompt', mode: 0, inputs: [{ name: 'clip', type: 'CLIP', link: 2 }],
      outputs: [{ name: 'CONDITIONING', type: 'CONDITIONING', links: [5] }], widgets_values: ['a cat'] },
    { id: 3, type: 'CLIPTextEncode', title: 'Negative prompt', mode: 0, inputs: [{ name: 'clip', type: 'CLIP', link: 3 }],
      outputs: [{ name: 'CONDITIONING', type: 'CONDITIONING', links: [6] }], widgets_values: ['blurry'] },
    { id: 4, type: 'EmptyLatentImage', mode: 0, outputs: [{ name: 'LATENT', type: 'LATENT', links: [7] }], widgets_values: [1024, 1024, 1] },
    { id: 5, type: 'KSampler', mode: 0, inputs: [
      { name: 'model', type: 'MODEL', link: 1 }, { name: 'positive', type: 'CONDITIONING', link: 5 },
      { name: 'negative', type: 'CONDITIONING', link: 6 }, { name: 'latent_image', type: 'LATENT', link: 7 },
    ], outputs: [{ name: 'LATENT', type: 'LATENT', links: [8] }], widgets_values: [42, 'randomize', 28, 7, 'euler', 'normal', 1] },
    { id: 6, type: 'VAEDecode', mode: 0, inputs: [{ name: 'samples', type: 'LATENT', link: 8 }, { name: 'vae', type: 'VAE', link: 4 }],
      outputs: [{ name: 'IMAGE', type: 'IMAGE', links: [9] }] },
    { id: 7, type: 'SaveImage', mode: 0, inputs: [{ name: 'images', type: 'IMAGE', link: 9 }], widgets_values: ['ComfyUI'] },
    { id: 8, type: 'Note', mode: 0, widgets_values: ['Keep the seed fixed for comparisons.'] },
  ];
  if (withLora) {
    // An existing LoRA (#9) between the checkpoint and its readers.
    nodes.push({ id: 9, type: 'LoraLoader', mode: 0, inputs: [{ name: 'model', type: 'MODEL', link: 10 }, { name: 'clip', type: 'CLIP', link: 11 }],
      outputs: [{ name: 'MODEL', type: 'MODEL', links: [1] }, { name: 'CLIP', type: 'CLIP', links: [2, 3] }],
      widgets_values: ['style.safetensors', 0.7, 0.6] });
    links[0][1] = 9; links[1][1] = 9; links[2][1] = 9; links[1][2] = 1; links[2][2] = 1;
    links.push([10, 1, 0, 9, 0, 'MODEL'], [11, 1, 1, 9, 1, 'CLIP']);
    (nodes[0].outputs as Record<string, Json>[])[0].links = [10];
    (nodes[0].outputs as Record<string, Json>[])[1].links = [11];
  }
  const lastLink = links.length;
  return format === 'arrays'
    ? { last_node_id: withLora ? 9 : 8, last_link_id: lastLink, nodes, links, version: 0.4 }
    : { nodes, version: 1, state: { lastNodeId: withLora ? 9 : 8, lastLinkId: lastLink, lastGroupId: 0, lastRerouteId: 0 },
      links: links.map(([id, origin_id, origin_slot, target_id, target_slot, type]) => ({ id, origin_id, origin_slot, target_id, target_slot, type })) };
}

/** Every link is listed on both of its ends, and every end points at a link that exists. */
function expectConsistent(graph: Json) {
  const value = graph as { nodes: { id: number; inputs?: { link: number | null }[]; outputs?: { links: number[] }[] }[]; links: (Link | Record<string, number>)[] };
  const links = value.links.map(link => Array.isArray(link)
    ? { id: link[0], origin_id: link[1], origin_slot: link[2], target_id: link[3], target_slot: link[4] } : link);
  const nodes = new Map(value.nodes.map(node => [node.id, node]));
  const ids = new Set(links.map(link => link.id));
  expect(ids.size).toBe(links.length);
  for (const link of links) {
    expect(nodes.get(link.origin_id)?.outputs?.[link.origin_slot].links).toContain(link.id);
    expect(nodes.get(link.target_id)?.inputs?.[link.target_slot].link).toBe(link.id);
  }
  for (const node of value.nodes) {
    for (const input of node.inputs ?? []) if (input.link != null) expect(ids.has(input.link)).toBe(true);
    for (const output of node.outputs ?? []) for (const id of output.links ?? []) expect(ids.has(id)).toBe(true);
  }
}

describe('writing LoRA changes back to editor workflows', () => {
  for (const format of ['arrays', 'objects'] as const) {
    it(`adds the node and its links to a graph with ${format} for links`, () => {
      const workflow = importWorkflow(editorGraph(format), 'Test', definitions, 'server');
      expect(workflow.issues).toEqual([]);
      const { prompt, id } = addLora(workflow.prompt, definitions, 'detail.safetensors', workflow.original);
      expect(id).toBe('9');
      const patched = patchEditorGraph(workflow.original!, prompt, definitions);
      expect(patched.verified).toBe(true);
      expectConsistent(patched.graph);
      const graph = patched.graph as Record<string, Json> & { nodes: Record<string, Json>[]; links: Json[] };
      const node = graph.nodes.find(item => item.id === 9)!;
      expect(node).toMatchObject({ type: 'LoraLoader', title: 'Load LoRA', mode: 0, pos: [0, 258],
        widgets_values: ['detail.safetensors', 1, 1], inputs: [{ name: 'model', type: 'MODEL' }, { name: 'clip', type: 'CLIP' }] });
      expect(graph.links.every(link => Array.isArray(link) === (format === 'arrays'))).toBe(true);
      expect(graph.links).toHaveLength(11);
      if (format === 'arrays') expect([graph.last_node_id, graph.last_link_id]).toEqual([9, 14]);
      else expect(graph.state).toEqual({ lastNodeId: 9, lastLinkId: 14, lastGroupId: 0, lastRerouteId: 0 });
      expect(importWorkflow(graph, 'Again', definitions).prompt).toEqual(prompt);
      // The note keeps its place and the original file is untouched.
      expect(graph.nodes.some(item => item.type === 'Note')).toBe(true);
      expect(workflow.original).toEqual(editorGraph(format));
    });
    it(`removes the node and reconnects its readers in a graph with ${format} for links`, () => {
      const workflow = importWorkflow(editorGraph(format, true), 'Test', definitions, 'server');
      expect(workflow.issues).toEqual([]);
      const prompt = removeLora(workflow.prompt, '9', definitions);
      const patched = patchEditorGraph(workflow.original!, prompt, definitions);
      expect(patched.verified).toBe(true);
      expectConsistent(patched.graph);
      const graph = patched.graph as { nodes: { id: number }[]; links: Json[] };
      expect(graph.nodes.some(node => node.id === 9)).toBe(false);
      expect(graph.links).toHaveLength(9);
      expect(importWorkflow(graph, 'Again', definitions).prompt).toEqual(importWorkflow(editorGraph(format), 'Plain', definitions).prompt);
    });
  }
  it('adds after an existing LoRA and keeps the strengths edited alongside', () => {
    const workflow = importWorkflow(editorGraph('arrays', true), 'Test', definitions, 'server');
    const { prompt, id } = addLora(workflow.prompt, definitions, 'detail.safetensors', workflow.original);
    expect(id).toBe('10');
    expect(prompt[id].inputs).toMatchObject({ model: ['9', 0], clip: ['9', 1] });
    prompt[id].inputs.strength_model = 0.5;
    const patched = patchEditorGraph(workflow.original!, prompt, definitions);
    expect(patched.verified).toBe(true);
    expectConsistent(patched.graph);
    expect(importWorkflow(patched.graph, 'Again', definitions).prompt).toEqual(prompt);
  });
  it('round-trips a model-only LoRA', () => {
    const graph = editorGraph('arrays');
    const workflow = importWorkflow(graph, 'Test', definitions, 'server');
    const prompt = structuredClone(workflow.prompt);
    prompt['9'] = { class_type: 'LoraLoaderModelOnly', _meta: { title: 'LoraLoaderModelOnly' },
      inputs: { model: ['1', 0], lora_name: 'style.safetensors', strength_model: 0.4 } };
    prompt['5'].inputs.model = ['9', 0];
    const patched = patchEditorGraph(workflow.original!, prompt, definitions);
    expect(patched.verified).toBe(true);
    expectConsistent(patched.graph);
    const node = (patched.graph as { nodes: Record<string, Json>[] }).nodes.find(item => item.id === 9)!;
    expect(node.widgets_values).toEqual(['style.safetensors', 0.4]);
    expect(node.outputs).toEqual([{ name: 'MODEL', type: 'MODEL', links: [10], slot_index: 0 }]);
  });
  it('stays unverified for structural changes other than LoRAs', () => {
    const workflow = importWorkflow(editorGraph('arrays'), 'Test', definitions, 'server');
    const prompt = structuredClone(workflow.prompt);
    prompt['9'] = { class_type: 'ModelSamplingDiscrete', inputs: { model: ['1', 0], sampling: 'eps' } };
    prompt['5'].inputs.model = ['9', 0];
    expect(patchEditorGraph(workflow.original!, prompt, definitions).verified).toBe(false);
  });
  it('stays unverified when a removed LoRA fed a reroute', () => {
    const graph = editorGraph('arrays', true) as { nodes: Record<string, Json>[]; links: Link[]; last_node_id: number; last_link_id: number };
    // The sampler reads the LoRA's model through a reroute (#10).
    graph.nodes.push({ id: 10, type: 'Reroute', mode: 0, inputs: [{ name: '', type: '*', link: 12 }], outputs: [{ name: '', type: 'MODEL', links: [1] }] });
    graph.links[0] = [1, 10, 0, 5, 0, 'MODEL'];
    graph.links.push([12, 9, 0, 10, 0, 'MODEL']);
    (graph.nodes.find(node => node.id === 9)!.outputs as Record<string, Json>[])[0].links = [12];
    graph.last_node_id = 10; graph.last_link_id = 12;
    const workflow = importWorkflow(graph as unknown as Json, 'Test', definitions, 'server');
    expect(workflow.issues).toEqual([]);
    expect(patchEditorGraph(workflow.original!, removeLora(workflow.prompt, '9', definitions), definitions).verified).toBe(false);
  });
});

describe('recipes with an added LoRA', () => {
  it('save and load back with the LoRA in place', () => {
    const base = { ...starterWorkflow(), prompt: { ...starterWorkflow().prompt, 1: { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } } } };
    const { prompt, id } = addLora(base.prompt, definitions, 'style.safetensors');
    const saved = JSON.parse(JSON.stringify(recipeFile({ ...base, prompt, bypassed: [] }, 'LoRA test')));
    const loaded = workflowFromRecipe(saved, 'comfy-studio/recipes/LoRA test.json', 'http://server')!;
    expect(loaded.prompt).toEqual(prompt);
    expect(hasUnsavedEdits(loaded)).toBe(false);
    expect(controlsFor(loaded.prompt, definitions).find(control => control.key === 'lora_name')).toMatchObject({ nodeId: id, value: 'style.safetensors' });
    expect(loraTarget(loaded.prompt, definitions)).toEqual({ type: 'LoraLoader', model: [id, 0], clip: [id, 1] });
    const removed = removeLora(loaded.prompt, id, definitions);
    expect(hasUnsavedEdits({ ...loaded, prompt: removed })).toBe(true);
    expect(removed).toEqual(base.prompt);
  });
});
