import { describe, expect, it } from 'vitest';
import { readFileSync, existsSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { controlsFor, importWorkflow, resultsFromHistory, runPrompt, starterWorkflow, withInput } from './workflows';
import { normalizeServer } from './client';
import type { History } from './types';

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

it('normalizes reverse-proxy URLs and keeps credentials out of profiles', () => {
  expect(normalizeServer('https://desktop.example/comfy/')).toBe('https://desktop.example/comfy');
  expect(() => normalizeServer('https://user:secret@example.com')).toThrow();
});
