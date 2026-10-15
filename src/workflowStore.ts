import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from 'react';
import type { Workflow } from './types';
import { validatePrompt } from './workflows';

const LEGACY_KEY = 'comfy-studio:workflows';
const LEGACY_WARNING = 'Older workflow data could not be loaded. Its recovery copy was kept in local storage. Export important workflows before clearing storage.';

function validWorkflows(value: unknown): value is Workflow[] {
  return Array.isArray(value) && value.every(item => {
    if (!item || typeof item.id !== 'string' || typeof item.name !== 'string' ||
        !['server', 'imported', 'preset', 'result', 'starter'].includes(item.source) ||
        !Number.isFinite(item.updated) ||
        !Array.isArray(item.issues) || !item.issues.every((issue: unknown) => typeof issue === 'string') ||
        !Array.isArray(item.pinned) || !item.pinned.every((pin: unknown) => typeof pin === 'string') ||
        ['server', 'serverFile', 'syncedHash', 'serverRevision'].some(key => item[key] !== undefined && typeof item[key] !== 'string') ||
        (item.bypassed !== undefined && (!Array.isArray(item.bypassed) ||
          !item.bypassed.every((id: unknown) => typeof id === 'string')))) return false;
    // Incomplete editor imports intentionally retain an empty execution graph and issues.
    try { if (Object.keys(item.prompt ?? {}).length || !item.issues.length) validatePrompt(item.prompt); }
    catch { return false; }
    return item.prompt && typeof item.prompt === 'object' && !Array.isArray(item.prompt);
  });
}

function legacyWorkflows(fallback: Workflow[]) {
  try {
    const raw = localStorage.getItem(LEGACY_KEY);
    if (raw === null) return { items: fallback, valid: true };
    const value: unknown = JSON.parse(raw);
    return validWorkflows(value) ? { items: value, valid: true } : { items: fallback, valid: false };
  } catch { return { items: fallback, valid: false }; }
}

/** A separate database keeps durable workflows independent of evictable media. */
async function openStore(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('comfy-studio-workflows', 1);
    let blocked = false;
    request.onblocked = () => { blocked = true; reject(new Error('Close older Comfy Studio windows to load local workflows.')); };
    request.onupgradeneeded = () => {
      request.result.createObjectStore('workflows', { keyPath: 'id' });
      request.result.createObjectStore('metadata');
    };
    request.onsuccess = () => {
      if (blocked) { request.result.close(); return; }
      request.result.onversionchange = () => request.result.close();
      resolve(request.result);
    };
    request.onerror = () => reject(request.error);
  });
}

export async function readStoredWorkflows(): Promise<Workflow[] | undefined> {
  const db = await openStore();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(['workflows', 'metadata']);
      const rows = tx.objectStore('workflows').getAll();
      const initialized = tx.objectStore('metadata').get('initialized');
      const order = tx.objectStore('metadata').get('order');
      tx.oncomplete = () => {
        if (!initialized.result) { resolve(undefined); return; }
        if (!validWorkflows(rows.result)) { reject(new Error('Local workflow storage contains invalid data.')); return; }
        const positions = new Map((Array.isArray(order.result) ? order.result : []).map((id, index) => [id, index]));
        resolve((rows.result as Workflow[]).sort((a, b) => (positions.get(a.id) ?? Infinity) - (positions.get(b.id) ?? Infinity)));
      };
      tx.onerror = tx.onabort = () => reject(tx.error);
    });
  } finally { db.close(); }
}

export async function writeStoredWorkflows(items: Workflow[], previous: ReadonlyMap<string, Workflow>) {
  const db = await openStore();
  try {
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(['workflows', 'metadata'], 'readwrite');
      const store = tx.objectStore('workflows');
      const ids = new Set(items.map(item => item.id));
      for (const id of previous.keys()) if (!ids.has(id)) store.delete(id);
      for (const item of items) if (previous.get(item.id) !== item) store.put(item);
      tx.objectStore('metadata').put(true, 'initialized');
      tx.objectStore('metadata').put(items.map(item => item.id), 'order');
      tx.oncomplete = () => resolve();
      tx.onerror = tx.onabort = () => reject(tx.error);
    });
  } finally { db.close(); }
}

/** Keep edits/removals made during hydration instead of replacing them with older disk state. */
export function mergeStoredWorkflows(saved: Workflow[], initial: Workflow[], current: Workflow[]) {
  const merged = new Map(saved.map(item => [item.id, item]));
  const initialById = new Map(initial.map(item => [item.id, item]));
  const currentById = new Map(current.map(item => [item.id, item]));
  for (const item of initial) if (!currentById.has(item.id)) merged.delete(item.id);
  for (const item of current) if (initialById.get(item.id) !== item) merged.set(item.id, item);
  return [...merged.values()];
}

export function useWorkflowStore(fallback: Workflow[]) {
  const [legacy] = useState(() => legacyWorkflows(fallback));
  const [items, update] = useState(legacy.items);
  const initial = useRef(items);
  const [ready, setReady] = useState(false);
  const [warning, setWarning] = useState<string | null>(legacy.valid ? null : LEGACY_WARNING);
  const persisted = useRef(new Map<string, Workflow>());
  const pending = useRef(Promise.resolve());
  const available = useRef(true);
  useEffect(() => {
    let live = true;
    void readStoredWorkflows().then(saved => {
      if (!live) return;
      if (saved) {
        persisted.current = new Map(saved.map(item => [item.id, item]));
        update(value => mergeStoredWorkflows(saved, initial.current, value));
      }
      setReady(true);
    }).catch(() => {
      if (!live) return;
      available.current = false;
      setWarning('Local workflow storage is unavailable. Edits stay in memory; export important workflows before closing.');
      setReady(true);
    });
    return () => { live = false; };
  }, []);
  useEffect(() => {
    if (!ready || !available.current) return;
    const snapshot = items;
    pending.current = pending.current.then(async () => {
      try {
        await writeStoredWorkflows(snapshot, persisted.current);
        persisted.current = new Map(snapshot.map(item => [item.id, item]));
        // Never remove the recoverable legacy copy until the durable migration committed.
        if (legacy.valid) {
          try { localStorage.removeItem(LEGACY_KEY); } catch { /* The durable copy is already safe. */ }
        }
        setWarning(legacy.valid ? null : LEGACY_WARNING);
      } catch {
        setWarning('Workflow changes could not be saved on this device. Export important workflows before closing.');
      }
    });
  }, [items, ready]);
  const setItems: Dispatch<SetStateAction<Workflow[]>> = update;
  return [items, setItems, warning, ready] as const;
}
