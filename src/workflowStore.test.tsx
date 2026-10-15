// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mergeStoredWorkflows, readStoredWorkflows, useWorkflowStore, writeStoredWorkflows } from './workflowStore';
import { starterWorkflow } from './workflows';
import type { Workflow } from './types';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const workflow = (id: string): Workflow => ({ ...starterWorkflow(), id, name: id });
let root: Root | undefined;
let container: HTMLDivElement;
let state: ReturnType<typeof useWorkflowStore>;
beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory());
  const stored = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => { stored.set(key, value); },
    removeItem: (key: string) => { stored.delete(key); },
  });
});
afterEach(async () => {
  if (root) await act(async () => root?.unmount());
  root = undefined;
  container?.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
async function mount(fallback = [workflow('starter')]) {
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
  function Harness() { state = useWorkflowStore(fallback); return null; }
  await act(async () => root!.render(<Harness />));
}

it('distinguishes an uninitialized store from an intentionally empty collection', async () => {
  expect(await readStoredWorkflows()).toBeUndefined();
  await writeStoredWorkflows([], new Map());
  expect(await readStoredWorkflows()).toEqual([]);
});

it('stores changed workflows individually and preserves display order', async () => {
  const first = workflow('z');
  const second = workflow('a');
  await writeStoredWorkflows([first, second], new Map());
  expect((await readStoredWorkflows())?.map(item => item.id)).toEqual(['z', 'a']);
  const put = vi.spyOn(IDBObjectStore.prototype, 'put');
  const edited = { ...first, name: 'Edited' };
  await writeStoredWorkflows([edited, second], new Map([[first.id, first], [second.id, second]]));
  expect(put.mock.calls.filter(([value]) => value && typeof value === 'object' && 'id' in value)).toEqual([[edited]]);
  const remaining = await readStoredWorkflows();
  expect(remaining?.map(item => item.name)).toEqual(['Edited', 'a']);
  await writeStoredWorkflows([second], new Map([[edited.id, edited], [second.id, second]]));
  expect((await readStoredWorkflows())?.map(item => item.id)).toEqual(['a']);
});

it('keeps edits and removals made while older disk records are loading', () => {
  const original = workflow('old');
  const removed = workflow('removed');
  const edited = { ...original, name: 'Edited while loading' };
  const added = workflow('new');
  const saved = [workflow('disk-only'), workflow('old'), workflow('removed')];
  expect(mergeStoredWorkflows(saved, [original, removed], [edited, added])).toEqual([saved[0], edited, added]);
});

it('migrates the legacy collection before removing its recovery copy', async () => {
  const legacy = [workflow('legacy')];
  localStorage.setItem('comfy-studio:workflows', JSON.stringify(legacy));
  await mount();
  await vi.waitFor(async () => {
    let saved: Workflow[] | undefined;
    await act(async () => { saved = await readStoredWorkflows(); });
    expect(saved).toEqual(legacy);
  });
  expect(state[0]).toEqual(legacy);
  await vi.waitFor(() => expect(localStorage.getItem('comfy-studio:workflows')).toBeNull());
});

it('loads durable workflows instead of the default starter and persists edits without JSON collection writes', async () => {
  const saved = workflow('saved');
  await writeStoredWorkflows([saved], new Map());
  const stringify = vi.spyOn(JSON, 'stringify');
  await mount();
  await vi.waitFor(async () => {
    await act(async () => { await readStoredWorkflows(); });
    expect(state[0][0].id).toBe('saved');
  });
  stringify.mockClear();
  await act(async () => state[1](items => items.map(item => ({ ...item, name: 'Changed' }))));
  await vi.waitFor(async () => {
    let saved: Workflow[] | undefined;
    await act(async () => { saved = await readStoredWorkflows(); });
    expect(saved?.[0].name).toBe('Changed');
  });
  expect(stringify.mock.calls.some(([value]) => Array.isArray(value) &&
    value.some(item => item && typeof item === 'object' && 'prompt' in item))).toBe(false);
});

it('keeps legacy recovery data and exposes a warning when persistence is unavailable', async () => {
  vi.stubGlobal('indexedDB', undefined);
  const legacy = [workflow('legacy')];
  localStorage.setItem('comfy-studio:workflows', JSON.stringify(legacy));
  await mount();
  expect(state[2]).toContain('storage is unavailable');
  await act(async () => state[1](items => items.map(item => ({ ...item, name: 'In-memory edit' }))));
  expect(state[0][0].name).toBe('In-memory edit');
  expect(JSON.parse(localStorage.getItem('comfy-studio:workflows')!)).toEqual(legacy);
});

it('never destroys the recovery copy of malformed legacy data during migration', async () => {
  const damaged = '{"workflows": "unknown legacy format"}';
  localStorage.setItem('comfy-studio:workflows', damaged);
  await mount();
  await vi.waitFor(async () => {
    await act(async () => { await readStoredWorkflows(); });
    expect(state[3]).toBe(true);
  });
  expect(state[2]).toContain('recovery copy');
  expect(localStorage.getItem('comfy-studio:workflows')).toBe(damaged);
});
