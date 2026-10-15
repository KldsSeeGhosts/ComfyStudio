import 'fake-indexeddb/auto';
import { expect, it } from 'vitest';

it('falls back instead of hanging downloads behind an older window blocking the cache upgrade', async () => {
  const oldWindow = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('comfy-studio', 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('assets', { keyPath: 'key' });
      request.result.createObjectStore('history');
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  const { readAsset, cacheAsset } = await import('./cache');
  await expect(readAsset('original')).rejects.toThrow('Close other Comfy Studio windows');
  oldWindow.close();
  await cacheAsset('original', new Blob(['image']), 1);
  expect((await readAsset('original'))?.size).toBe(5);
});
