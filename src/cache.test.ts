import 'fake-indexeddb/auto';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cacheAsset, clearAssetCache, readAsset, readHistory, removeAsset, trimCache, writeHistory } from './cache';
import type { History } from './types';

const mb = (bytes: number) => bytes / (1024 * 1024);

beforeAll(async () => {
  // Exercise the real upgrade path used by existing installations, not just a fresh cache.
  await new Promise<void>((resolve, reject) => {
    const request = indexedDB.open('comfy-studio', 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('assets', { keyPath: 'key' });
      request.result.createObjectStore('history');
    };
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const tx = request.result.transaction(['assets', 'history'], 'readwrite');
      tx.objectStore('assets').put({ key: 'legacy', blob: new Blob(['legacy']), touched: 1 });
      tx.objectStore('history').put({ remembered: { outputs: {} } }, 'legacy-server');
      tx.oncomplete = () => { request.result.close(); resolve(); };
      tx.onerror = () => reject(tx.error);
    };
  });
});
afterEach(() => vi.restoreAllMocks());

describe('media cache', () => {
  it('migrates existing original metadata without discarding media or offline history', async () => {
    expect((await readAsset('legacy'))?.size).toBe(6);
    expect(await readHistory('legacy-server')).toEqual({ remembered: { outputs: {} } });
    expect(await trimCache(mb(6))).toBe(6);
  });

  it('evicts the least recently read original rather than the oldest insertion', async () => {
    await clearAssetCache();
    const time = vi.spyOn(Date, 'now').mockReturnValue(1);
    await cacheAsset('first', new Blob(['aaaa']), mb(8));
    time.mockReturnValue(2);
    await cacheAsset('second', new Blob(['bbbb']), mb(8));
    time.mockReturnValue(3);
    await readAsset('first');
    time.mockReturnValue(4);
    await cacheAsset('third', new Blob(['cccc']), mb(8));
    expect(await readAsset('first')).toBeDefined();
    expect(await readAsset('second')).toBeUndefined();
    expect(await readAsset('third')).toBeDefined();
  });

  it('trims small metadata rows without materializing every cached Blob', async () => {
    await clearAssetCache();
    await cacheAsset('original', new Blob(['aaaa']), mb(8));
    const stores: string[] = [];
    const original = IDBObjectStore.prototype.getAll;
    vi.spyOn(IDBObjectStore.prototype, 'getAll').mockImplementation(function (this: IDBObjectStore, ...args) {
      stores.push(this.name);
      return original.apply(this, args);
    });
    expect(await trimCache(mb(8))).toBe(4);
    expect(stores).toEqual(['asset-metadata']);
  });

  it('retains small thumbnails before large originals so the gallery does not rebuild on every visit', async () => {
    await clearAssetCache();
    await cacheAsset('thumbnail:v1:384|a', new Blob(['aaaa']), mb(8));
    await cacheAsset('original-a', new Blob(['bbbb']), mb(8));
    await cacheAsset('original-b', new Blob(['cccc']), mb(8));
    expect(await readAsset('thumbnail:v1:384|a')).toBeDefined();
    expect(await readAsset('original-a')).toBeUndefined();
    expect(await readAsset('original-b')).toBeDefined();
  });
  it('keeps data and size metadata consistent across concurrent writes and removals', async () => {
    await clearAssetCache();
    await Promise.all(Array.from({ length: 10 }, (_, index) =>
      cacheAsset(`asset-${index}`, new Blob(['1234']), mb(12))));
    expect(await trimCache(mb(12))).toBe(12);
    const remaining = (await Promise.all(Array.from({ length: 10 }, (_, index) => readAsset(`asset-${index}`))))
      .filter(Boolean);
    expect(remaining).toHaveLength(3);
    await removeAsset('asset-9');
    expect(await trimCache(mb(12))).toBe(8);
    expect(await readAsset('asset-9')).toBeUndefined();
  });

  it('does not store media when caching is disabled or the item is over budget', async () => {
    await clearAssetCache();
    await cacheAsset('disabled', new Blob(['a']), 0);
    await cacheAsset('too-large', new Blob(['abcd']), mb(3));
    await cacheAsset('invalid-limit', new Blob(['a']), Number.NaN);
    expect(await trimCache(0)).toBe(0);
    expect(await readAsset('disabled')).toBeUndefined();
    expect(await readAsset('too-large')).toBeUndefined();
  });

  it('clears media without clearing the offline gallery metadata', async () => {
    await cacheAsset('original', new Blob(['a']), 1);
    const history = { run: { outputs: {} } } as unknown as History;
    await writeHistory('server', history);
    await clearAssetCache();
    expect(await trimCache(1)).toBe(0);
    expect(await readHistory('server')).toEqual(history);
  });
});
