import { describe, expect, it } from 'vitest';
import { TransferPool, TransferSlots } from './assetTransfers';

const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(yes => { resolve = yes; });
  return { promise, resolve };
};

describe('bounded transfer scheduling', () => {
  it('never starts more tasks than the concurrency limit and skips cancelled waiters', async () => {
    const slots = new TransferSlots(1);
    const pending = deferred<number>();
    const started: number[] = [];
    const first = slots.run(new AbortController().signal, () => { started.push(1); return pending.promise; });
    const controller = new AbortController();
    const second = slots.run(controller.signal, async () => { started.push(2); return 2; });
    const cancelled = expect(second).rejects.toMatchObject({ name: 'AbortError' });
    const third = slots.run(new AbortController().signal, async () => { started.push(3); return 3; });
    await Promise.resolve();
    expect(started).toEqual([1]);
    controller.abort();
    await cancelled;
    pending.resolve(1);
    expect(await first).toBe(1);
    expect(await third).toBe(3);
    expect(started).toEqual([1, 3]);
  });

  it('does not let a late completion remove a newer transfer with the same key', async () => {
    const pool = new TransferPool<number>();
    const old = deferred<number>();
    const next = deferred<number>();
    const controller = new AbortController();
    const first = pool.run('same', () => old.promise, controller.signal);
    const cancelled = expect(first).rejects.toMatchObject({ name: 'AbortError' });
    await Promise.resolve();
    controller.abort();
    await cancelled;
    const second = pool.run('same', () => next.promise);
    await Promise.resolve();
    old.resolve(1);
    for (let index = 0; index < 5; index++) await Promise.resolve();
    let restarted = false;
    const third = pool.run('same', async () => { restarted = true; return 3; });
    next.resolve(2);
    expect(await second).toBe(2);
    expect(await third).toBe(2);
    expect(restarted).toBe(false);
  });
});
