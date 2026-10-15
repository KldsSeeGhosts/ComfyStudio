import { describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
import { canonicalJson, MAX_WORKFLOW_BYTES, savedStateSignature } from './savedState';
import { hashPrompt, hasUnsavedEdits, importWorkflow, patchEditorGraph } from './workflows';
import type { Json, Prompt, Workflow } from './types';

describe('compact saved-state signatures', () => {
  it('distinguishes a known collision in the old 32-bit FNV hash', () => {
    const prompt = (text: string): Prompt => ({ 1: { class_type: 'Test', inputs: { text } } });
    // Both prompts previously hashed to 6f9609d9.
    expect(hashPrompt(prompt('10sm89d'))).not.toBe(hashPrompt(prompt('17fd67g')));
  });

  it('compares objects independent of key order and preserves JSON values exactly', () => {
    expect(canonicalJson({ b: [true, null, 'a,b:"'], a: { x: 1 } }))
      .toBe(canonicalJson({ a: { x: 1 }, b: [true, null, 'a,b:"'] }));
    expect(canonicalJson(JSON.parse('{"__proto__":{"safe":true}}'))).toBe('{"__proto__":{"safe":true}}');
    expect(savedStateSignature({ a: 'null' })).not.toBe(savedStateSignature({ a: null }));
    expect(() => canonicalJson({ value: NaN })).toThrow('only JSON');
    expect(() => canonicalJson({ value: undefined })).toThrow('only JSON');
  });

  it('matches native SHA-256 while keeping a fixed-size signature', () => {
    const value = { prompt: 'A prompt with Unicode 😀 日本語 and a lone surrogate \ud800', seed: 42 };
    const expected = createHash('sha256').update(canonicalJson(value)).digest('hex');
    expect(savedStateSignature(value)).toBe(`sha256:v1:${expected}`);
    expect(savedStateSignature({ prompt: 'x'.repeat(100_000) })).toHaveLength(74);
  });

  it('retains old or unverified saved copies as dirty rather than silently trusting a hash', () => {
    const workflow: Workflow = { id: 'test', name: 'test', source: 'server', serverFile: 'workflows/test.json',
      prompt: { 1: { class_type: 'Test', inputs: {} } }, issues: [], pinned: [], updated: 0 };
    expect(hasUnsavedEdits(workflow)).toBe(true);
    expect(hasUnsavedEdits({ ...workflow, syncedHash: '6f9609d9' })).toBe(true);
    expect(hasUnsavedEdits({ ...workflow, syncedHash: `canonical-json:v1:${canonicalJson(workflow.prompt)}` })).toBe(true);
    expect(hasUnsavedEdits({ ...workflow, syncedHash: hashPrompt(workflow.prompt) })).toBe(false);
  });
});

describe('workflow JSON budgets', () => {
  it('rejects deeply nested JSON before importing or cloning it', () => {
    const value: Record<string, Json> = {};
    let leaf = value;
    for (let index = 0; index < 200; index++) {
      const child: Record<string, Json> = {};
      leaf.next = child;
      leaf = child;
    }
    expect(() => canonicalJson(value)).toThrow('nested too deeply');
    expect(() => importWorkflow({ 1: { class_type: 'Test', inputs: { nested: value } } }, 'Deep')).toThrow('nested too deeply');
    expect(patchEditorGraph(value, {}, {}).verified).toBe(false);
  });

  it('rejects oversized, excessively wide and circular input without stack overflow', () => {
    expect(() => canonicalJson('x'.repeat(MAX_WORKFLOW_BYTES))).toThrow('too large');
    expect(() => canonicalJson(Array(250_001).fill(null))).toThrow('too many values');
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(() => canonicalJson(circular)).toThrow('circular');
    expect(canonicalJson([{ value: 1 }, { value: 1 }])).toBe('[{"value":1},{"value":1}]');
  });
});
