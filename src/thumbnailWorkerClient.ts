let supported = true;
const idle: Worker[] = [];

/** At most two jobs are admitted by the thumbnail pipeline. Reuse workers between jobs. */
export function thumbnailOffThread(blob: Blob, width: number, height: number, signal: AbortSignal): Promise<Blob | null> {
  signal.throwIfAborted();
  if (!supported || typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return Promise.resolve(null);
  let worker: Worker;
  try { worker = idle.pop() ?? new Worker(new URL('./thumbnailWorker.ts', import.meta.url), { type: 'module' }); }
  catch { supported = false; return Promise.resolve(null); }
  return new Promise((resolve, reject) => {
    let finished = false;
    const cleanup = () => {
      finished = true;
      signal.removeEventListener('abort', cancel);
      worker.onmessage = null; worker.onerror = null;
      clearTimeout(timeout);
    };
    const cancel = () => {
      if (finished) return;
      cleanup(); worker.terminate();
      reject(new DOMException('Thumbnail cancelled.', 'AbortError'));
    };
    const fallback = () => {
      if (finished) return;
      cleanup(); worker.terminate(); supported = false;
      for (const unused of idle.splice(0)) unused.terminate();
      resolve(null);
    };
    // A broken webview worker must not indefinitely occupy a pipeline slot.
    const timeout = setTimeout(fallback, 15000);
    signal.addEventListener('abort', cancel, { once: true });
    worker.onmessage = ({ data }: MessageEvent<{ blob?: Blob }>) => {
      if (finished) return;
      if (!(data.blob instanceof Blob)) { fallback(); return; }
      cleanup();
      if (supported) idle.push(worker); else worker.terminate();
      resolve(data.blob);
    };
    worker.onerror = event => { event.preventDefault(); fallback(); };
    try { worker.postMessage({ blob, width, height }); } catch { fallback(); }
  });
}
