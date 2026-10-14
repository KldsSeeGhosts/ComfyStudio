import type { History } from './types';

interface CachedAsset { key: string; blob: Blob; touched: number }
let database: Promise<IDBDatabase> | undefined;

function openDb() {
  database ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('comfy-studio', 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('assets', { keyPath: 'key' });
      request.result.createObjectStore('history');
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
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
export const readAsset = async (key: string) => (await read<CachedAsset>('assets', key))?.blob;

export async function cacheAsset(key: string, blob: Blob, limitMb: number) {
  if (blob.size > limitMb * 1024 * 1024) return;
  await write('assets', { key, blob, touched: Date.now() });
  await trimCache(limitMb);
}

export async function trimCache(limitMb: number): Promise<number> {
  const db = await openDb();
  const rows = await new Promise<CachedAsset[]>((resolve, reject) => {
    const request = db.transaction('assets').objectStore('assets').getAll();
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  let size = rows.reduce((total, row) => total + row.blob.size, 0);
  const limit = limitMb * 1024 * 1024;
  const expired: string[] = [];
  for (const row of rows.sort((a, b) => a.touched - b.touched)) {
    if (size <= limit) break;
    expired.push(row.key); size -= row.blob.size;
  }
  if (expired.length) {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction('assets', 'readwrite');
      expired.forEach(key => tx.objectStore('assets').delete(key));
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  }
  return size;
}

export async function removeAsset(key: string) {
  const db = await openDb();
  return new Promise<void>((resolve, reject) => {
    const tx = db.transaction('assets', 'readwrite');
    tx.objectStore('assets').delete(key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function clearAssetCache() {
  const db = await openDb();
  return new Promise<void>((resolve, reject) => {
    const tx = db.transaction('assets', 'readwrite');
    tx.objectStore('assets').clear();
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}
