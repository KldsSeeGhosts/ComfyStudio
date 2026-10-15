// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

class WorkerStub {
  static workers: WorkerStub[] = [];
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  postMessage = vi.fn();
  terminate = vi.fn();
  constructor() { WorkerStub.workers.push(this); }
}
beforeEach(() => {
  vi.resetModules();
  WorkerStub.workers = [];
  vi.stubGlobal('Worker', WorkerStub);
  vi.stubGlobal('OffscreenCanvas', class {});
});
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

describe('off-thread thumbnail rendering', () => {
  it('reuses a worker without serializing originals to numeric arrays', async () => {
    const { thumbnailOffThread } = await import('./thumbnailWorkerClient');
    const blob = new Blob(['original']);
    const rendered = new Blob(['small']);
    const first = thumbnailOffThread(blob, 384, 192, new AbortController().signal);
    const worker = WorkerStub.workers[0];
    expect(worker.postMessage).toHaveBeenCalledWith({ blob, width: 384, height: 192 });
    worker.onmessage!({ data: { blob: rendered } } as MessageEvent);
    expect(await first).toBe(rendered);
    const next = thumbnailOffThread(blob, 384, 192, new AbortController().signal);
    expect(WorkerStub.workers).toHaveLength(1);
    worker.onmessage!({ data: { blob: rendered } } as MessageEvent);
    await next;
  });

  it('terminates cancelled decodes and never reuses that worker', async () => {
    const { thumbnailOffThread } = await import('./thumbnailWorkerClient');
    const controller = new AbortController();
    const pending = thumbnailOffThread(new Blob(), 1, 1, controller.signal);
    const cancelled = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    controller.abort();
    await cancelled;
    expect(WorkerStub.workers[0].terminate).toHaveBeenCalledOnce();
    const next = thumbnailOffThread(new Blob(), 1, 1, new AbortController().signal);
    expect(WorkerStub.workers).toHaveLength(2);
    WorkerStub.workers[1].onmessage!({ data: { blob: new Blob() } } as MessageEvent);
    await next;
  });

  it('falls back without repeatedly creating workers in unsupported webviews', async () => {
    const { thumbnailOffThread } = await import('./thumbnailWorkerClient');
    const first = thumbnailOffThread(new Blob(), 1, 1, new AbortController().signal);
    WorkerStub.workers[0].onmessage!({ data: { unsupported: true } } as MessageEvent);
    expect(await first).toBeNull();
    expect(await thumbnailOffThread(new Blob(), 1, 1, new AbortController().signal)).toBeNull();
    expect(WorkerStub.workers).toHaveLength(1);
  });

  it('releases a hung worker instead of starving the thumbnail queue', async () => {
    vi.useFakeTimers();
    const { thumbnailOffThread } = await import('./thumbnailWorkerClient');
    const pending = thumbnailOffThread(new Blob(), 1, 1, new AbortController().signal);
    await vi.advanceTimersByTimeAsync(15000);
    expect(await pending).toBeNull();
    expect(WorkerStub.workers[0].terminate).toHaveBeenCalledOnce();
  });
});
