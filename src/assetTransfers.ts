/** Concurrent views share work, but each retains its own cancellation lifetime. */
export class TransferPool<T> {
  private entries = new Map<string, {
    controller: AbortController; promise: Promise<T>; consumers: number; settled: boolean;
  }>();

  run(key: string, create: (signal: AbortSignal) => Promise<T>, signal?: AbortSignal): Promise<T> {
    if (signal?.aborted) return Promise.reject(abortError());
    let entry = this.entries.get(key);
    if (!entry) {
      const controller = new AbortController();
      const created = { controller, promise: undefined as unknown as Promise<T>, consumers: 0, settled: false };
      created.promise = Promise.resolve().then(() => {
        controller.signal.throwIfAborted();
        return create(controller.signal);
      }).finally(() => {
        created.settled = true;
        if (this.entries.get(key) === created) this.entries.delete(key);
      });
      this.entries.set(key, created);
      entry = created;
    }
    const shared = entry;
    shared.consumers++;
    return new Promise((resolve, reject) => {
      let finished = false;
      const release = () => {
        if (finished) return false;
        finished = true;
        signal?.removeEventListener('abort', cancel);
        shared.controller.signal.removeEventListener('abort', cancel);
        shared.consumers--;
        if (!shared.consumers && !shared.settled) {
          if (this.entries.get(key) === shared) this.entries.delete(key);
          shared.controller.abort();
        }
        return true;
      };
      const cancel = () => { if (release()) reject(abortError()); };
      signal?.addEventListener('abort', cancel, { once: true });
      shared.controller.signal.addEventListener('abort', cancel, { once: true });
      shared.promise.then(value => { if (release()) resolve(value); }, cause => { if (release()) reject(cause); });
    });
  }

  cancel(key: string) {
    const entry = this.entries.get(key);
    if (!entry) return;
    this.entries.delete(key);
    entry.controller.abort();
  }
}

export const abortError = () => new DOMException('Asset transfer cancelled.', 'AbortError');

/** Keep large native IPC buffers and image decodes from piling up while a gallery fills. */
export class TransferSlots {
  private running = 0;
  private waiting: (() => void)[] = [];
  constructor(private limit: number) {}

  async run<T>(signal: AbortSignal, task: () => Promise<T>): Promise<T> {
    signal.throwIfAborted();
    await new Promise<void>((resolve, reject) => {
      const start = () => {
        signal.removeEventListener('abort', cancel);
        this.running++;
        resolve();
      };
      const cancel = () => {
        this.waiting = this.waiting.filter(item => item !== start);
        reject(abortError());
      };
      if (this.running < this.limit) start();
      else {
        this.waiting.push(start);
        signal.addEventListener('abort', cancel, { once: true });
      }
    });
    try { signal.throwIfAborted(); return await task(); }
    finally { this.running--; this.waiting.shift()?.(); }
  }
}
