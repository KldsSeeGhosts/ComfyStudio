import { describe, expect, it } from 'vitest';
import { readFileSync, existsSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  applyOutputMode, bypassNodes, controlsFor, importWorkflow, outputKind, resultsFromHistory, runPrompt, starterWorkflow, withInput,
  workflowProblems,
} from './workflows';
import { normalizeServer } from './client';
import type { History, NodeDefinitions, Prompt, Workflow } from './types';

describe('workflow execution snapshots', () => {
  it('discovers positive and negative prompts by their graph connections', () => {
    const controls = controlsFor(starterWorkflow().prompt);
    expect(controls.find(control => control.label === 'Prompt')?.nodeId).toBe('2');
    expect(controls.find(control => control.label === 'Negative prompt')?.nodeId).toBe('3');
  });
  it('edits and randomizes without mutating the imported workflow', () => {
    const original = starterWorkflow().prompt;
    const changed = withInput(original, '2', 'text', 'A test image');
    const run = runPrompt(changed, 'random', 0);
    expect(original['2'].inputs.text).toBe('');
    expect(run['2'].inputs.text).toBe('A test image');
    expect(run['5'].inputs.seed).not.toBe(42);
    expect(Number.isSafeInteger(run['5'].inputs.seed)).toBe(true);
    expect(runPrompt(changed, 'increment', 3)['5'].inputs.seed).toBe(45);
  });
  it('accepts raw API prompts and submission envelopes', () => {
    const prompt = starterWorkflow().prompt;
    expect(importWorkflow(prompt, 'Test').issues).toEqual([]);
    expect(importWorkflow({ prompt }, 'Test').prompt).toEqual(prompt);
    expect(() => importWorkflow({ random: true }, 'Bad')).toThrow();
  });
});

describe('editor-format import', () => {
  it('does not shift sampler values after the extra seed control', () => {
    const workflow = importWorkflow({
      nodes: [
        { id: 1, type: 'KSampler', inputs: [
          { name: 'seed', widget: { name: 'seed' } },
          { name: 'steps', widget: { name: 'steps' } },
          { name: 'cfg', widget: { name: 'cfg' } },
        ], widgets_values: [42, 'randomize', 28, 7] },
      ], links: [],
    }, 'Test');
    expect(workflow.issues).toEqual([]);
    expect(workflow.prompt['1'].inputs).toEqual({ seed: 42, steps: 28, cfg: 7 });
  });
  it('blocks ambiguous widgets and subgraphs instead of guessing', () => {
    expect(importWorkflow({ nodes: [{ id: 1, type: 'Custom', widgets_values: [1, 2] }], links: [] }, 'Test').issues).not.toEqual([]);
    expect(importWorkflow({ nodes: [{ id: 1, type: '4c314f31-ecda-4b08-ae98-faaba1bf613f' }], links: [] }, 'Test').issues[0]).toContain('API format');
  });
  const savedDirectory = resolve('../ComfyUI/user/default/workflows');
  if (existsSync(savedDirectory)) {
    for (const file of readdirSync(savedDirectory).filter(name => name.endsWith('.json'))) {
      it(`inspects the host's ${file} without changing it`, () => {
        const raw = JSON.parse(readFileSync(resolve(savedDirectory, file), 'utf8'));
        const workflow = importWorkflow(raw, file);
        expect(workflow.name).toBe(file.replace('.json', ''));
        expect(workflow.original).toEqual(raw);
        if (['SDXL.json', 'Anima.json', 'Anima2.json'].includes(file)) {
          expect(workflow.issues).toEqual([]);
          expect(controlsFor(workflow.prompt).some(control => control.key === 'steps')).toBe(true);
        } else {
          expect(workflow.issues.length).toBeGreaterThan(0);
        }
      });
    }
  }
});

it('uses original result paths and the recorded recipe, including video', () => {
  const prompt = starterWorkflow().prompt;
  const history: History = {
    test: {
      prompt: [0, 'test', prompt, { create_time: 100, studio_workflow: 'My workflow' }, []],
      outputs: { '7': { images: [{ filename: 'result.mp4', subfolder: 'videos', type: 'output' }] } },
      status: { completed: true, messages: [
        ['execution_start', { timestamp: 100 }], ['execution_success', { timestamp: 2100 }],
      ] },
    },
  };
  const result = resultsFromHistory(history, 'http://test')[0];
  expect(result.media).toBe('video');
  expect(result.asset.subfolder).toBe('videos');
  expect(result.workflow).toBe('My workflow');
  expect(result.duration).toBe(2);
  expect(result.prompt).toEqual(prompt);
});

it('marks results by whether this app started the run, so only those can be deleted', () => {
  const prompt = starterWorkflow().prompt;
  const entry = (extra: Record<string, unknown>) => ({
    prompt: [0, 'x', prompt, extra, []] as unknown as History[string]['prompt'],
    outputs: { '7': { images: [{ filename: 'a.png', subfolder: '', type: 'temp' }] } },
  });
  const results = resultsFromHistory({
    studio: entry({ studio_workflow: 'Anima2', create_time: 2 }),
    comfy: entry({ create_time: 1 }),
  }, 'http://test');
  expect(results.map(result => [result.promptId, result.byStudio, result.asset.type])).toEqual([
    ['studio', true, 'temp'], ['comfy', false, 'temp'],
  ]);
});

describe('image output mode', () => {
  const withNode = (classType: string, inputs: Record<string, unknown> = {}): Prompt => ({
    ...starterWorkflow().prompt,
    '7': { class_type: classType, inputs: { images: ['6', 0], ...inputs } as Prompt[string]['inputs'], _meta: { title: 'Output' } },
  });
  it('leaves the prompt alone in workflow mode and when there is nothing to convert', () => {
    const preview = withNode('PreviewImage');
    expect(applyOutputMode(preview, 'workflow')).toBe(preview);
    const starter = starterWorkflow().prompt;
    expect(applyOutputMode(starter, 'save')).toBe(starter);
    const saved = withNode('SaveImage', { filename_prefix: 'X' });
    expect(applyOutputMode(saved, 'save')).toBe(saved);
    expect(applyOutputMode(preview, 'preview')).toBe(preview);
  });
  it('turns preview nodes into saves under a ComfyStudio folder named for the workflow', () => {
    const preview = withNode('PreviewImage');
    const run = applyOutputMode(preview, 'save', 'Anima 2 / draft');
    expect(run['7']).toEqual({ class_type: 'SaveImage', inputs: { images: ['6', 0], filename_prefix: 'ComfyStudio/Anima_2_draft' },
      _meta: { title: 'Output' } });
    expect(applyOutputMode(preview, 'save', '///')['7'].inputs.filename_prefix).toBe('ComfyStudio/Studio');
    expect(preview['7'].class_type).toBe('PreviewImage');
    expect(preview['7'].inputs).toEqual({ images: ['6', 0] });
    expect(run['5']).toEqual(preview['5']);
  });
  it('turns saves into previews without the filename prefix and never edits the original', () => {
    const saved = withNode('SaveImage', { filename_prefix: 'Keep' });
    const run = applyOutputMode(saved, 'preview');
    expect(run['7'].class_type).toBe('PreviewImage');
    expect(run['7'].inputs).toEqual({ images: ['6', 0] });
    expect(saved['7'].class_type).toBe('SaveImage');
    expect(saved['7'].inputs.filename_prefix).toBe('Keep');
  });
  it('converts every matching node and leaves video and other outputs alone', () => {
    const prompt: Prompt = {
      ...withNode('SaveImage', { filename_prefix: 'a' }),
      '8': { class_type: 'SaveImage', inputs: { images: ['6', 0], filename_prefix: 'b' } },
      '9': { class_type: 'SaveVideo', inputs: { video: ['6', 0], filename_prefix: 'video/x' } },
    };
    const run = applyOutputMode(prompt, 'preview');
    expect([run['7'], run['8'], run['9']].map(node => node.class_type)).toEqual(['PreviewImage', 'PreviewImage', 'SaveVideo']);
    expect(run['9'].inputs.filename_prefix).toBe('video/x');
  });
  it('says whether a prompt saves or only previews', () => {
    expect(outputKind(withNode('SaveImage'))).toBe('saved');
    expect(outputKind(withNode('SaveVideo'))).toBe('saved');
    expect(outputKind(withNode('PreviewImage'))).toBe('temporary');
    expect(outputKind({ ...withNode('PreviewImage'), '8': { class_type: 'SaveImage', inputs: {} } })).toBe('mixed');
    expect(outputKind({ '1': { class_type: 'KSampler', inputs: {} } })).toBe('unknown');
    expect(outputKind(applyOutputMode(withNode('PreviewImage'), 'save'))).toBe('saved');
    expect(outputKind(applyOutputMode(withNode('SaveImage'), 'preview'))).toBe('temporary');
  });
});

it('normalizes reverse-proxy URLs and keeps credentials out of profiles', () => {
  expect(normalizeServer('https://desktop.example/comfy/')).toBe('https://desktop.example/comfy');
  expect(() => normalizeServer('https://user:secret@example.com')).toThrow();
});

describe('LoRA set to None', () => {
  // Checkpoint -> LoRA (model only) -> LoRA (model and clip) -> sampler and text encoder.
  const prompt: Prompt = {
    '1': { class_type: 'CheckpointLoaderSimple', inputs: { ckpt_name: 'base.safetensors' } },
    '2': { class_type: 'LoraLoaderModelOnly', inputs: { model: ['1', 0], lora_name: 'style.safetensors', strength_model: 0.8 } },
    '3': { class_type: 'LoraLoader', inputs: { model: ['2', 0], clip: ['1', 1], lora_name: 'gone.safetensors', strength_model: 1, strength_clip: 1 } },
    '4': { class_type: 'CLIPTextEncode', inputs: { text: 'a cat', clip: ['3', 1] } },
    '5': { class_type: 'KSampler', inputs: { model: ['3', 0], positive: ['4', 0], seed: 1 } },
  };
  const definitions = {
    LoraLoader: { input: { required: { model: ['MODEL'], clip: ['CLIP'], lora_name: [['style.safetensors']] } }, output: ['MODEL', 'CLIP'] },
    LoraLoaderModelOnly: { input: { required: { model: ['MODEL'], lora_name: [['style.safetensors']] } }, output: ['MODEL'] },
  } as unknown as NodeDefinitions;
  it('leaves bypassed loaders out and wires their inputs through by type', () => {
    const run = bypassNodes(prompt, ['3'], definitions);
    expect(run['3']).toBeUndefined();
    expect(run['5'].inputs.model).toEqual(['2', 0]);
    expect(run['4'].inputs.clip).toEqual(['1', 1]);
    expect(prompt['3']).toBeDefined();
  });
  it('follows chains of bypassed nodes, also without definitions', () => {
    const run = bypassNodes(prompt, ['2', '3']);
    expect(Object.keys(run)).toEqual(['1', '4', '5']);
    expect(run['5'].inputs.model).toEqual(['1', 0]);
    expect(run['4'].inputs.clip).toEqual(['1', 1]);
    expect(bypassNodes(prompt, [])).toBe(prompt);
  });
  it('does not report a missing LoRA that is set to None', () => {
    const workflow: Workflow = { id: 'w', name: 'w', source: 'server', prompt, issues: [], pinned: [], updated: 0 };
    const all: NodeDefinitions = { ...definitions, CheckpointLoaderSimple: { input: {} }, CLIPTextEncode: { input: {} }, KSampler: { input: {} } };
    expect(workflowProblems(workflow, all).some(problem => problem.includes('gone.safetensors'))).toBe(true);
    expect(workflowProblems({ ...workflow, bypassed: ['3'] }, all)).toEqual([]);
  });
});
