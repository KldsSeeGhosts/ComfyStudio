import type { History } from './types';
import { thumbnailMemory } from './thumbnailMemory';

interface CachedAsset { key: string; blob: Blob; touched: number }
interface AssetMetadata { key: string; size: number; touched: number }
let database: Promise<IDBDatabase> | undefined;

function openDb() {
  database ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('comfy-studio', 2);
    let blocked = false;
    request.onblocked = () => {
      blocked = true;
      reject(new Error('Close other Comfy Studio windows to upgrade the media cache.'));
    };
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('assets')) db.createObjectStore('assets', { keyPath: 'key' });
      if (!db.objectStoreNames.contains('history')) db.createObjectStore('history');
      if (!db.objectStoreNames.contains('asset-metadata')) {
        const metadata = db.createObjectStore('asset-metadata', { keyPath: 'key' });
        const cursor = request.transaction!.objectStore('assets').openCursor();
        cursor.onsuccess = () => {
          const row = cursor.result;
          if (!row) return;
          const asset = row.value as CachedAsset;
          metadata.put({ key: asset.key, size: asset.blob.size, touched: asset.touched } satisfies AssetMetadata);
          row.continue();
        };
      }
    };
    request.onsuccess = () => {
      // A blocked upgrade can finish later, after callers have already used the network fallback.
      if (blocked) { request.result.close(); return; }
      request.result.onversionchange = () => { request.result.close(); database = undefined; };
      resolve(request.result);
    };
    request.onerror = () => reject(request.error);
  }).catch(cause => { database = undefined; throw cause; });
  return database;
}

async function read<T>(store: string, key: string): Promise<T | undefined> {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const request = db.transaction(store).objectStore(store).get(key);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function write(store: string, value: unknown, key?: string) {
  const db = await openDb();
  return new Promise<void>((resolve, reject) => {
    const tx = db.transaction(store, 'readwrite');
    const objectStore = tx.objectStore(store);
    if (key === undefined) objectStore.put(value); else objectStore.put(value, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

export const readHistory = (server: string) => read<History>('history', server);
export const writeHistory = (server: string, history: History) => write('history', history, server);
export async function readAsset(key: string): Promise<Blob | undefined> {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(['assets', 'asset-metadata'], 'readwrite');
    const request = tx.objectStore('assets').get(key);
    let blob: Blob | undefined;
    request.onsuccess = () => {
      blob = (request.result as CachedAsset | undefined)?.blob;
      if (blob) tx.objectStore('asset-metadata').put({ key, size: blob.size, touched: Date.now() } satisfies AssetMetadata);
    };
    tx.oncomplete = () => resolve(blob);
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

export async function cacheAsset(key: string, blob: Blob, limitMb: number) {
  if (!Number.isFinite(limitMb) || limitMb <= 0 || blob.size > limitMb * 1024 * 1024) return;
  const db = await openDb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(['assets', 'asset-metadata'], 'readwrite');
    const touched = Date.now();
    tx.objectStore('assets').put({ key, blob, touched } satisfies CachedAsset);
    tx.objectStore('asset-metadata').put({ key, size: blob.size, touched } satisfies AssetMetadata);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
  await trimCache(limitMb);
}

export async function trimCache(limitMb: number): Promise<number> {
  if (!Number.isFinite(limitMb) || limitMb <= 0) thumbnailMemory.clear();
  const db = await openDb();
  return new Promise((resolve, reject) => {
    // Only small metadata rows are read, not every cached original. One transaction also
    // prevents a concurrent cache write from being deleted using an outdated size snapshot.
    const tx = db.transaction(['assets', 'asset-metadata'], 'readwrite');
    const metadata = tx.objectStore('asset-metadata');
    const request = metadata.getAll();
    let size = 0;
    request.onsuccess = () => {
      const rows = request.result as AssetMetadata[];
      size = rows.reduce((total, row) => total + row.size, 0);
      const limit = Number.isFinite(limitMb) ? Math.max(0, limitMb) * 1024 * 1024 : 0;
      // Small contact-sheet images should survive a few large viewed originals.
      for (const row of rows.sort((a, b) => Number(a.key.startsWith('thumbnail:')) - Number(b.key.startsWith('thumbnail:')) || a.touched - b.touched)) {
        if (size <= limit) break;
        metadata.delete(row.key);
        tx.objectStore('assets').delete(row.key);
        size -= row.size;
      }
    };
    tx.oncomplete = () => resolve(size);
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

export async function removeAsset(key: string) {
  thumbnailMemory.delete(key);
  const db = await openDb();
  return new Promise<void>((resolve, reject) => {
    const tx = db.transaction(['assets', 'asset-metadata'], 'readwrite');
    tx.objectStore('assets').delete(key);
    tx.objectStore('asset-metadata').delete(key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

export async function clearAssetCache() {
  thumbnailMemory.clear();
  const db = await openDb();
  return new Promise<void>((resolve, reject) => {
    const tx = db.transaction(['assets', 'asset-metadata'], 'readwrite');
    tx.objectStore('assets').clear();
    tx.objectStore('asset-metadata').clear();
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}
