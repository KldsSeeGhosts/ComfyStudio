import { describe, expect, it } from 'vitest';
import { hashPrompt, hashWorkflowState, hasUnsavedEdits, importWorkflow, patchEditorGraph, withInput } from './workflows';
import { backupPath, recipeFile, safeName, workflowFromRecipe } from './serverFiles';
import type { Json } from './types';

const widget = (name: string) => ({ name, widget: { name } });
// An editor graph: loader -> text encode -> sampler, with the sampler's steps driven by a primitive node.
const editorGraph = () => ({
  last_node_id: 10, extra: { ds: { scale: 0.8 } }, groups: [{ title: 'Sampling' }],
  nodes: [
    { id: 1, type: 'CheckpointLoaderSimple', pos: [10, 20], inputs: [widget('ckpt_name')], widgets_values: ['a.safetensors'] },
    { id: 2, type: 'CLIPTextEncode', pos: [300, 20], inputs: [{ name: 'clip', type: 'CLIP', link: 1 }, widget('text')], widgets_values: ['a quiet room'] },
    { id: 3, type: 'KSampler', pos: [600, 20], inputs: [
      { name: 'positive', type: 'CONDITIONING', link: 2 }, widget('seed'), { name: 'steps', widget: { name: 'steps' }, link: 3 }, widget('cfg'),
    ], widgets_values: [42, 'randomize', 20, 7] },
    { id: 10, type: 'PrimitiveNode', pos: [0, 0], outputs: [{ name: 'INT', links: [3] }], widgets_values: [20, 'fixed'] },
    { id: 11, type: 'Note', pos: [0, 200], widgets_values: ['leave me alone'] },
  ],
  links: [[1, 1, 1, 2, 0, 'CLIP'], [2, 2, 0, 3, 0, 'CONDITIONING'], [3, 10, 0, 3, 2, 'INT']],
});

describe('writing edits back into an editor workflow', () => {
  it('patches changed values and keeps layout, notes, groups and the seed control', () => {
    const raw = editorGraph();
    const workflow = importWorkflow(raw, 'Test');
    expect(workflow.issues).toEqual([]);
    let prompt = withInput(workflow.prompt, '2', 'text', 'a loud street');
    prompt = withInput(prompt, '3', 'seed', 7);
    prompt = withInput(prompt, '3', 'steps', 12);
    const { graph, verified } = patchEditorGraph(raw as unknown as Json, prompt, {});
    expect(verified).toBe(true);
    const saved = graph as unknown as ReturnType<typeof editorGraph>;
    expect(saved.nodes[1].widgets_values).toEqual(['a loud street']);
    expect(saved.nodes[2].widgets_values).toEqual([7, 'randomize', 12, 7]);
    expect(saved.nodes[3].widgets_values).toEqual([12, 'fixed']);
    expect(saved.nodes[4]).toEqual(raw.nodes[4]);
    expect(saved.nodes.map(node => node.pos)).toEqual(raw.nodes.map(node => node.pos));
    expect(saved.extra).toEqual(raw.extra);
    expect(saved.groups).toEqual(raw.groups);
  });
  it('does not mutate the original and round-trips an unedited workflow unchanged', () => {
    const raw = editorGraph();
    const before = JSON.stringify(raw);
    const workflow = importWorkflow(raw, 'Test');
    const { graph, verified } = patchEditorGraph(raw as unknown as Json, workflow.prompt, {});
    expect(verified).toBe(true);
    expect(graph).toEqual(raw);
    expect(JSON.stringify(raw)).toBe(before);
  });
  it('refuses to save when the edit cannot be mapped back', () => {
    const raw = editorGraph();
    const workflow = importWorkflow(raw, 'Test');
    const prompt = withInput(workflow.prompt, '2', 'not_a_widget', 'x');
    expect(patchEditorGraph(raw as unknown as Json, prompt, {}).verified).toBe(false);
    expect(patchEditorGraph({ nodes: 'nope' } as unknown as Json, workflow.prompt, {}).verified).toBe(false);
    expect(patchEditorGraph(null, workflow.prompt, {}).verified).toBe(false);
  });
  it('never verifies a graph with a bypassed node, even when it has no consumers', () => {
    const raw = { nodes: [{ id: 1, type: 'Custom' }, { id: 2, type: 'Custom', mode: 4 }], links: [] };
    const workflow = importWorkflow(raw, 'Test');
    expect(workflow.issues.some(issue => issue.includes('bypassed'))).toBe(true);
    expect(patchEditorGraph(raw as unknown as Json, workflow.prompt, {}).verified).toBe(false);
  });
});

describe('unsaved edits', () => {
  it('compares content, not key order', () => {
    const workflow = importWorkflow(editorGraph(), 'Test');
    const tracked = { ...workflow, serverFile: 'workflows/Test.json', syncedHash: hashPrompt(workflow.prompt) };
    expect(hasUnsavedEdits(tracked)).toBe(false);
    expect(hashPrompt({ b: { class_type: 'B', inputs: {} }, a: { class_type: 'A', inputs: { x: 1, y: 2 } } }))
      .toBe(hashPrompt({ a: { inputs: { y: 2, x: 1 }, class_type: 'A' }, b: { inputs: {}, class_type: 'B' } }));
    expect(hasUnsavedEdits({ ...tracked, prompt: withInput(tracked.prompt, '2', 'text', 'changed') })).toBe(true);
    expect(hasUnsavedEdits({ ...workflow })).toBe(false);
  });
  it('distinguishes edits between astral Unicode characters', () => {
    const workflow = importWorkflow(editorGraph(), 'Test');
    expect(hashPrompt(withInput(workflow.prompt, '2', 'text', '😀')))
      .not.toBe(hashPrompt(withInput(workflow.prompt, '2', 'text', '😁')));
  });
  it('tracks recipe pin and bypass edits, independent of their order', () => {
    const workflow = { ...importWorkflow(editorGraph(), 'Test'), serverFile: 'comfy-studio/recipes/Test.json',
      pinned: ['2:text', '3:cfg'], bypassed: ['1', '3'] };
    const tracked = { ...workflow, syncedHash: hashWorkflowState(workflow) };
    expect(hasUnsavedEdits(tracked)).toBe(false);
    expect(hasUnsavedEdits({ ...tracked, pinned: ['3:cfg', '2:text', '2:text'], bypassed: ['3', '1'] })).toBe(false);
    expect(hasUnsavedEdits({ ...tracked, pinned: [] })).toBe(true);
    expect(hasUnsavedEdits({ ...tracked, bypassed: [] })).toBe(true);
    const editor = { ...tracked, serverFile: 'workflows/Test.json', syncedHash: hashPrompt(workflow.prompt) };
    expect(hasUnsavedEdits({ ...editor, pinned: [], bypassed: [] })).toBe(false);
  });
});

describe('server file names and recipes', () => {
  it('keeps names safe for the server and every filesystem', () => {
    expect(safeName('../etc/passwd')).toBe('etcpasswd');
    expect(safeName('  My: workflow? (v2)  ')).toBe('My workflow (v2)');
    expect(safeName('///')).toBe('Untitled');
    expect(safeName('Ünïcode 日本語')).toBe('Ünïcode 日本語');
    expect(safeName('x'.repeat(200)).length).toBe(80);
    expect(safeName('CON')).toBe('_CON');
    expect(safeName('lpt1.json')).toBe('_lpt1.json');
    expect(safeName('console')).toBe('console');
    const unicode = safeName('𐐀'.repeat(80));
    expect(Array.from(unicode).every(char => char === '𐐀')).toBe(true);
    expect(new TextEncoder().encode(backupPath(`workflows/${unicode}.json`)).length).toBeLessThanOrEqual(255);
  });
  it('names backups after the file with a sortable stamp', () => {
    expect(backupPath('workflows/SDXL.json', new Date(2026, 9, 14, 2, 22, 7, 45)))
      .toBe('comfy-studio/backups/SDXL-20261014-022207-045.json');
  });
  it('round-trips a recipe and rejects other files', () => {
    const workflow = { ...importWorkflow(editorGraph(), 'Test'), pinned: ['3:cfg'], serverFile: 'workflows/Test.json' };
    const file = recipeFile(workflow, 'Night city');
    expect(file).toMatchObject({ format: 'comfy-studio-recipe', version: 1, name: 'Night city', basedOn: 'workflows/Test.json' });
    const restored = workflowFromRecipe(JSON.parse(JSON.stringify(file)), 'comfy-studio/recipes/Night city.json', 'http://s')!;
    expect(restored).toMatchObject({ name: 'Night city', pinned: ['3:cfg'], source: 'preset', server: 'http://s', id: 'recipe:http://s:comfy-studio/recipes/Night city.json' });
    expect(restored.prompt).toEqual(workflow.prompt);
    expect(hasUnsavedEdits(restored)).toBe(false);
    expect(workflowFromRecipe({ nodes: [] }, 'x', 's')).toBeNull();
    expect(workflowFromRecipe({ ...file, prompt: { 1: { nope: true } } }, 'x', 's')).toBeNull();
    expect(workflowFromRecipe(null, 'x', 's')).toBeNull();
  });
  it('does not accept inherited prompt properties as bypassed nodes', () => {
    const file = recipeFile(importWorkflow(editorGraph(), 'Test'), 'Test');
    const restored = workflowFromRecipe({ ...file, bypassed: ['toString', '2', '2'] }, 'comfy-studio/recipes/Test.json', 's')!;
    expect(restored.bypassed).toEqual(['2']);
    expect(hasUnsavedEdits(restored)).toBe(false);
  });
});
