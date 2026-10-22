// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { History, Json, Queue, Settings, Workflow } from './types';
import { DEFAULT_SETTINGS, EMPTY_QUEUE } from './types';
import { demoDefinitions, demoHistory, demoPrompt, demoQueue, interruptDemoRun, removeDemoRun } from './demo';
import { hashWorkflowState } from './workflows';
import { FileConflictError, RECIPE_DIR, serverFileRevision, WORKFLOW_DIR } from './serverFiles';
import { useStudio, type Studio } from './useStudio';
import * as client from './client';
import * as files from './serverFiles';
import * as cache from './cache';

vi.mock('./client', () => ({
  native: false, request: vi.fn(), subscribe: vi.fn(), fetchHelperStatus: vi.fn(), fetchTagCsv: vi.fn(),
  serviceControl: vi.fn(), forgetAsset: vi.fn(), deleteServerFile: vi.fn(), downloadAsset: vi.fn(),
  getAsset: vi.fn(), normalizeServer: vi.fn((value: string) => value), uploadImage: vi.fn(),
}));
vi.mock('./cache', () => ({ readHistory: vi.fn(), writeHistory: vi.fn(async () => undefined) }));
vi.mock('./serverFiles', async importOriginal => ({
  ...await importOriginal<typeof import('./serverFiles')>(),
  listServerFiles: vi.fn(), readServerFile: vi.fn(), readServerFileAtRevision: vi.fn(), writeServerFile: vi.fn(),
}));

const server = 'http://first.test:8188';
const second = 'http://second.test:8188';
const rawPrompt = () => demoPrompt() as unknown as Json;
const settings: Settings = {
  ...DEFAULT_SETTINGS, profiles: [{ id: 'one', name: 'First', url: server }, { id: 'two', name: 'Second', url: second }],
  activeProfile: 'one', tagSuggestions: false,
};
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
};
const makeWorkflow = (overrides: Partial<Workflow> = {}): Workflow => ({
  id: 'test', name: 'Test', source: 'imported', prompt: demoPrompt(), issues: [], pinned: [], updated: 1, ...overrides,
});
let studio: Studio;
let root: Root;
let host: HTMLDivElement;

async function mount(workflow = makeWorkflow(), config = settings) {
  localStorage.setItem('comfy-studio:settings', JSON.stringify(config));
  localStorage.setItem('comfy-studio:workflows', JSON.stringify([workflow]));
  localStorage.setItem('comfy-studio:active-workflow', JSON.stringify(workflow.id));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  function Harness() { studio = useStudio(); return null; }
  await act(async () => { root.render(<Harness />); });
}

beforeEach(() => {
  (globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const stored = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => { stored.set(key, value); },
  });
  vi.resetAllMocks();
  vi.mocked(cache.readHistory).mockResolvedValue(undefined);
  vi.mocked(cache.writeHistory).mockResolvedValue(undefined);
  vi.mocked(client.request).mockImplementation(async (_server, path) => {
    if (path === '/system_stats') return {};
    if (path === '/queue') return EMPTY_QUEUE;
    if (path === '/object_info') return demoDefinitions;
    if (path.startsWith('/history')) return {};
    if (path === '/prompt') return { prompt_id: 'submitted' };
    throw new Error(`Unexpected path ${path}`);
  });
  vi.mocked(client.subscribe).mockResolvedValue(() => undefined);
  vi.mocked(client.fetchHelperStatus).mockResolvedValue(false);
  vi.mocked(client.fetchTagCsv).mockResolvedValue(null);
  vi.mocked(files.listServerFiles).mockResolvedValue([]);
  vi.mocked(files.readServerFileAtRevision).mockResolvedValue(rawPrompt());
});
afterEach(async () => {
  if (root) await act(async () => { root.unmount(); });
  host?.remove();
  interruptDemoRun();
  for (const run of demoQueue().queue_pending) removeDemoRun(run[1]);
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('workspace async isolation', () => {
  it('stops a batch when the connection changes and does not put old runs in the new session', async () => {
    await mount();
    const pending = deferred<{ prompt_id: string }>();
    const original = vi.mocked(client.request).getMockImplementation()!;
    vi.mocked(client.request).mockImplementation((target, path, ...rest) =>
      path === '/prompt' ? pending.promise : original(target, path, ...rest));
    let batch!: Promise<void>;
    await act(async () => { batch = studio.generate(3); });
    await act(async () => { studio.setSettings(current => ({ ...current, activeProfile: 'two' })); });
    await act(async () => { pending.resolve({ prompt_id: 'old-run' }); await batch; });
    expect(client.request).toHaveBeenCalledWith(server, '/prompt', 'POST', expect.anything());
    expect(vi.mocked(client.request).mock.calls.filter(([, path]) => path === '/prompt')).toHaveLength(1);
    expect(studio.server).toBe(second);
    expect(studio.sessionIds).toEqual([]);
    expect(studio.submitting).toBe(false);
    expect(studio.auto).toBe(false);
  });

  it('locks submission immediately, including two Generate actions in the same tick', async () => {
    await mount();
    await act(async () => { await Promise.all([studio.generate(), studio.generate()]); });
    expect(vi.mocked(client.request).mock.calls.filter(([, path]) => path === '/prompt')).toHaveLength(1);
  });

  it('waits for an in-flight submission before stopping and does not submit the rest of the batch', async () => {
    await mount();
    const pending = deferred<{ prompt_id: string }>();
    const original = vi.mocked(client.request).getMockImplementation()!;
    let submitted = false;
    vi.mocked(client.request).mockImplementation((target, path, method, body) => {
      if (path === '/prompt') return pending.promise.then(value => { submitted = true; return value; });
      if (path === '/queue' && method !== 'POST' && submitted) return Promise.resolve({
        queue_running: [], queue_pending: [[1, 'new-run', demoPrompt(), {}, []]],
      } satisfies Queue);
      if (path === '/queue' && method === 'POST') return Promise.resolve({});
      return original(target, path, method, body);
    });
    let batch!: Promise<void>;
    let stopped!: Promise<void>;
    await act(async () => { batch = studio.generate(3); stopped = studio.stopRuns(); });
    await act(async () => { pending.resolve({ prompt_id: 'new-run' }); await Promise.all([batch, stopped]); });
    expect(vi.mocked(client.request).mock.calls.filter(([, path]) => path === '/prompt')).toHaveLength(1);
    expect(client.request).toHaveBeenCalledWith(server, '/queue', 'POST', { delete: ['new-run'] });
  });

  it('does not issue mutations from a cached queue after a queue authentication denial', async () => {
    await mount();
    vi.mocked(client.request).mockRejectedValue(new Error('Authentication denied. Check the server access policy.'));
    await act(async () => { await studio.stopRuns(); });
    expect(studio.connection).toBe('denied');
    expect(vi.mocked(client.request).mock.calls.filter(([, , method]) => method === 'POST')).toHaveLength(0);
  });

  it('aborts socket reconnection after HTTP denial and stays denied until an explicit retry', async () => {
    vi.mocked(client.request).mockRejectedValueOnce(new Error('Authentication denied. Check the server access policy.'));
    await mount();
    const [, , onEvent, signal] = vi.mocked(client.subscribe).mock.calls[0];
    expect(signal?.aborted).toBe(true);
    expect(studio.connection).toBe('denied');
    await act(async () => { onEvent({ type: 'connection', data: { state: 'connected' } }); });
    const calls = vi.mocked(client.request).mock.calls.length;
    await act(async () => { window.dispatchEvent(new Event('focus')); });
    expect(client.request).toHaveBeenCalledTimes(calls);
    expect(studio.connection).toBe('denied');
    await act(async () => { await studio.testConnection(); });
    expect(studio.connection).toBe('connected');
    expect(vi.mocked(client.subscribe).mock.calls.at(-1)?.[3]?.aborted).toBe(false);
  });

  it.each(['helper', 'tags'])('stops reconnection after authentication denial from the %s route', async route => {
    if (route === 'helper') vi.mocked(client.fetchHelperStatus).mockRejectedValue(new Error('Authentication denied.'));
    else vi.mocked(client.fetchTagCsv).mockRejectedValue(new Error('Authentication denied.'));
    await mount(makeWorkflow(), { ...settings, tagSuggestions: route === 'tags' });
    expect(studio.connection).toBe('denied');
    expect(vi.mocked(client.subscribe).mock.calls[0][3]?.aborted).toBe(true);
  });

  it('keeps edits made while a recipe save is in flight visibly unsaved', async () => {
    const workflow = makeWorkflow({ server, serverFile: `${RECIPE_DIR}/saved.json`, serverRevision: serverFileRevision(rawPrompt()) });
    workflow.syncedHash = hashWorkflowState(workflow);
    await mount(workflow);
    const pending = deferred<void>();
    vi.mocked(files.writeServerFile).mockReturnValue(pending.promise);
    let saving!: Promise<void>;
    await act(async () => { saving = studio.saveToServer('update-recipe', 'saved'); });
    await act(async () => { studio.changeInput('2', 'text', 'Edited during save'); });
    await act(async () => { pending.resolve(); await saving; });
    expect(studio.active.prompt['2'].inputs.text).toBe('Edited during save');
    expect(studio.active.syncedHash).toBe(workflow.syncedHash);
    expect(studio.unsaved).toBe(true);
  });

  it('refuses a stale server revision without writing a backup or replacement', async () => {
    const path = `${RECIPE_DIR}/saved.json`;
    const workflow = makeWorkflow({ server, serverFile: path, serverRevision: serverFileRevision(rawPrompt()) });
    await mount(workflow);
    vi.mocked(files.readServerFileAtRevision).mockRejectedValueOnce(new FileConflictError(path));
    await act(async () => {
      await expect(studio.saveToServer('update-recipe', 'saved')).rejects.toBeInstanceOf(FileConflictError);
    });
    expect(files.writeServerFile).not.toHaveBeenCalled();
  });

  it('rechecks after backing up and never overwrites a file changed during the backup', async () => {
    const path = `${RECIPE_DIR}/saved.json`;
    const revision = serverFileRevision(rawPrompt());
    await mount(makeWorkflow({ server, serverFile: path, serverRevision: revision }));
    vi.mocked(files.readServerFileAtRevision)
      .mockResolvedValueOnce(rawPrompt())
      .mockRejectedValueOnce(new FileConflictError(path));
    await act(async () => {
      await expect(studio.saveToServer('update-recipe', 'saved')).rejects.toBeInstanceOf(FileConflictError);
    });
    expect(files.readServerFileAtRevision).toHaveBeenCalledTimes(2);
    expect(files.writeServerFile).toHaveBeenCalledTimes(1);
    expect(vi.mocked(files.writeServerFile).mock.calls[0][3]).toBe(false);
  });

  it('does not contact a server before first-run connection setup', async () => {
    await mount(makeWorkflow(), DEFAULT_SETTINGS);
    expect(studio.page).toBe('server');
    expect(studio.connection).toBe('offline');
    expect(client.request).not.toHaveBeenCalled();
    expect(client.subscribe).not.toHaveBeenCalled();
    expect(client.serviceControl).not.toHaveBeenCalled();
    await act(async () => { await studio.testConnection(); });
    expect(studio.error).toContain('Enter your ComfyUI server URL');
    expect(client.request).not.toHaveBeenCalled();
  });

  it('rejects oversized workflow imports before reading the file', async () => {
    await mount();
    const file = new File(['{}'], 'large.json');
    Object.defineProperty(file, 'size', { value: 8 * 1024 * 1024 + 1 });
    const text = vi.spyOn(file, 'text');
    await act(async () => { await studio.importFile(file); });
    expect(text).not.toHaveBeenCalled();
    expect(studio.error).toContain('8 MiB maximum');
  });

  it('keeps edits made while server workflows are loading', async () => {
    const workflow = makeWorkflow({ id: `server:${server}:saved.json`, server, serverFile: `${WORKFLOW_DIR}/saved.json` });
    workflow.syncedHash = hashWorkflowState(workflow);
    await mount(workflow);
    vi.mocked(files.listServerFiles).mockImplementation(async (_server, directory) => directory === WORKFLOW_DIR ? ['saved.json'] : []);
    const pending = deferred<unknown>();
    vi.mocked(files.readServerFile).mockReturnValue(pending.promise as ReturnType<typeof files.readServerFile>);
    let loading!: Promise<void>;
    await act(async () => { loading = studio.loadServerWorkflows(); });
    await act(async () => { studio.changeInput('2', 'text', 'Edited during load'); });
    await act(async () => { pending.resolve(demoPrompt()); await loading; });
    expect(studio.active.prompt['2'].inputs.text).toBe('Edited during load');
    expect(studio.notice).toContain('1 with unsaved edits kept');
  });

  it('does not replace a matching path on a different server', async () => {
    const workflow = makeWorkflow({ server, serverFile: `${RECIPE_DIR}/saved.json` });
    workflow.syncedHash = hashWorkflowState(workflow);
    await mount(workflow);
    await act(async () => { studio.setSettings(current => ({ ...current, activeProfile: 'two' })); });
    await expect(studio.saveToServer('update-recipe', 'saved')).rejects.toThrow('different server');
    expect(files.writeServerFile).not.toHaveBeenCalled();
  });

  it('detaches a device-only snapshot from its original server file', async () => {
    const workflow = makeWorkflow({ server, serverFile: `${RECIPE_DIR}/saved.json` });
    workflow.syncedHash = hashWorkflowState(workflow);
    await mount(workflow);
    await act(async () => { studio.saveRecipe('Device copy'); });
    expect(studio.active.serverFile).toBeUndefined();
    expect(studio.active.syncedHash).toBeUndefined();
    expect(studio.active.original).toBeUndefined();
  });

  it('loads fresh node definitions when switching from an already connected server', async () => {
    await mount();
    const original = vi.mocked(client.request).getMockImplementation()!;
    const secondDefinitions = { ...demoDefinitions, OtherNode: { input: {} } };
    vi.mocked(client.request).mockImplementation((target, path, ...rest) =>
      target === second && path === '/object_info' ? Promise.resolve(secondDefinitions) : original(target, path, ...rest));
    await act(async () => { studio.setSettings(current => ({ ...current, activeProfile: 'two' })); });
    expect(studio.definitions).toEqual(secondDefinitions);
    expect(client.request).toHaveBeenCalledWith(second, '/object_info');
  });

  it('does not make the next server inherit a stale SSH status response', async () => {
    const pending = deferred<string>();
    vi.mocked(client.serviceControl).mockReturnValue(pending.promise);
    await mount(makeWorkflow(), { ...settings, profiles: [{ ...settings.profiles[0], ssh: 'first', service: 'comfyui.service' }, settings.profiles[1]] });
    expect(client.serviceControl).toHaveBeenCalled();
    await act(async () => { studio.setSettings(current => ({ ...current, activeProfile: 'two' })); });
    await act(async () => { pending.resolve('active'); });
    expect(studio.service.state).toBe('unset');
  });

  it('does not poll or reconnect an old profile after its Start command finishes', async () => {
    const pending = deferred<string>();
    vi.mocked(client.serviceControl).mockImplementation(async (_ssh, _unit, action) => action === 'start' ? pending.promise : 'active');
    await mount(makeWorkflow(), { ...settings, profiles: [{ ...settings.profiles[0], ssh: 'first', service: 'comfyui.service' }, settings.profiles[1]] });
    let starting!: Promise<void>;
    await act(async () => { starting = studio.controlService('start'); });
    await act(async () => { studio.setSettings(current => ({ ...current, activeProfile: 'two' })); });
    const requests = vi.mocked(client.request).mock.calls.length;
    await act(async () => { pending.resolve('active'); await starting; });
    expect(client.request).toHaveBeenCalledTimes(requests);
    expect(studio.service.state).toBe('unset');
    expect(studio.notice).toBeNull();
  });

  it('does not repeat an SSH action or status check after authentication denial', async () => {
    vi.mocked(client.serviceControl).mockImplementation(async (_ssh, _unit, action) => {
      if (action === 'start') throw new Error('Permission denied (publickey).');
      return 'inactive';
    });
    await mount(makeWorkflow(), { ...settings, profiles: [{ ...settings.profiles[0], ssh: 'first', service: 'comfyui.service' }, settings.profiles[1]] });
    const checks = vi.mocked(client.serviceControl).mock.calls.length;
    await act(async () => { await studio.controlService('start'); });
    expect(client.serviceControl).toHaveBeenCalledTimes(checks + 1);
    expect(studio.error).toContain('Permission denied');
  });

  it('checks a fresh queue before requesting confirmation to restart the service', async () => {
    vi.mocked(client.serviceControl).mockResolvedValue('active');
    await mount(makeWorkflow(), { ...settings, profiles: [{ ...settings.profiles[0], ssh: 'first', service: 'comfyui.service' }, settings.profiles[1]] });
    const original = vi.mocked(client.request).getMockImplementation()!;
    vi.mocked(client.request).mockImplementation((target, path, ...rest) => path === '/queue'
      ? Promise.resolve({ queue_running: [[1, 'new-run', demoPrompt(), {}, []]], queue_pending: [] } satisfies Queue)
      : original(target, path, ...rest));
    await act(async () => { await studio.requestService('restart'); });
    expect(studio.serviceConfirm).toBe('restart');
    expect(studio.queue.queue_running[0][1]).toBe('new-run');
    expect(vi.mocked(client.serviceControl).mock.calls.every(([, , action]) => action === 'status')).toBe(true);
  });

  it('enforces the startup deadline even if an HTTP readiness request hangs', async () => {
    vi.useFakeTimers();
    vi.mocked(client.serviceControl).mockResolvedValue('active');
    await mount(makeWorkflow(), { ...settings, profiles: [{ ...settings.profiles[0], ssh: 'first', service: 'comfyui.service' }, settings.profiles[1]] });
    const original = vi.mocked(client.request).getMockImplementation()!;
    vi.mocked(client.request).mockImplementation((target, path, ...rest) =>
      path === '/system_stats' ? new Promise(() => undefined) : original(target, path, ...rest));
    let starting!: Promise<void>;
    await act(async () => { starting = studio.controlService('start'); });
    await act(async () => { await vi.advanceTimersByTimeAsync(120000); await starting; });
    expect(studio.service.busy).toBeNull();
    expect(studio.error).toContain('within two minutes');
    expect(studio.notice).toBeNull();
  });
});

describe('demo simulation', () => {
  it('finishes multiple jobs and later batches without a workspace reload', async () => {
    vi.useFakeTimers();
    const baseline = Object.keys(demoHistory()).length;
    await mount(makeWorkflow(), { ...settings, demo: true });
    await act(async () => { await studio.generate(2); });
    for (let index = 0; index < 65; index++) await act(async () => { vi.advanceTimersByTime(200); });
    expect(Object.keys(studio.history)).toHaveLength(baseline + 2);
    expect(studio.queue).toEqual(EMPTY_QUEUE);
    await act(async () => { await studio.generate(); });
    for (let index = 0; index < 32; index++) await act(async () => { vi.advanceTimersByTime(200); });
    expect(Object.keys(studio.history)).toHaveLength(baseline + 3);
    expect(studio.progress.state).toBe('done');
  });
});

describe('adding and removing LoRAs', () => {
  it('adds and removes a LoRA in the active workflow, dropping its None setting and pins', async () => {
    await mount(makeWorkflow({ bypassed: ['8'], pinned: ['8:strength_model', '5:cfg'] }));
    let added: string | undefined;
    await act(async () => { added = studio.addLora('demo-film-grain.safetensors'); });
    expect(added).toBe('9');
    expect(studio.active?.prompt['9'].inputs).toMatchObject({ model: ['8', 0], clip: ['8', 1] });
    expect(studio.active?.prompt['5'].inputs.model).toEqual(['9', 0]);
    await act(async () => { studio.removeLora('8'); });
    expect(studio.active?.prompt['8']).toBeUndefined();
    expect(studio.active?.prompt['9'].inputs).toMatchObject({ model: ['1', 0], clip: ['1', 1] });
    expect(studio.active?.bypassed).toEqual([]);
    expect(studio.active?.pinned).toEqual(['5:cfg']);
  });
  it('keeps every edit made together on the untouched demo starter', async () => {
    const starter: Workflow = { ...makeWorkflow(), id: 'starter-sdxl', source: 'starter', prompt: (await import('./workflows')).starterWorkflow().prompt };
    await mount(starter, { ...settings, demo: true });
    expect(studio.active?.prompt['8']?.class_type).toBe('LoraLoader');
    await act(async () => { studio.changeInput('4', 'width', 1344); studio.changeInput('4', 'height', 768); });
    expect([studio.active?.prompt['4'].inputs.width, studio.active?.prompt['4'].inputs.height]).toEqual([1344, 768]);
    expect(studio.active?.prompt['5'].inputs.model).toEqual(['8', 0]);
    await act(async () => { studio.removeLora('8'); });
    expect(studio.active?.prompt['8']).toBeUndefined();
    expect(studio.active?.prompt['5'].inputs.model).toEqual(['1', 0]);
  });
});
