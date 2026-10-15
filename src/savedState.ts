import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex } from '@noble/hashes/utils.js';

/** Matches the maximum JSON request size accepted by the native and development bridges. */
export const MAX_WORKFLOW_BYTES = 8 * 1024 * 1024;
const MAX_JSON_DEPTH = 128;
const MAX_JSON_VALUES = 250_000;
const SIGNATURE_PREFIX = 'sha256:v1:';

type Work = { value: unknown; depth: number } | { text: string } | { close: object; text: string };

/**
 * Canonical JSON, built iteratively so hostile nesting cannot overflow the JS stack. The limits
 * also bound sorting, temporary allocations and saved-state comparisons before a workflow runs.
 */
export function canonicalJson(value: unknown): string {
  const parts: string[] = [];
  const pending: Work[] = [{ value, depth: 0 }];
  const active = new Set<object>();
  const encoder = new TextEncoder();
  let bytes = 0;
  let values = 1;
  const append = (text: string) => {
    if (text.length > MAX_WORKFLOW_BYTES - bytes) throw new Error('This workflow is too large (8 MiB maximum).');
    bytes += encoder.encode(text).length;
    if (bytes > MAX_WORKFLOW_BYTES) throw new Error('This workflow is too large (8 MiB maximum).');
    parts.push(text);
  };
  while (pending.length) {
    const work = pending.pop()!;
    if ('text' in work) {
      append(work.text);
      if ('close' in work) active.delete(work.close);
      continue;
    }
    const { value: item, depth } = work;
    if (item === null || typeof item === 'string' || typeof item === 'boolean' ||
        (typeof item === 'number' && Number.isFinite(item))) {
      append(JSON.stringify(item));
      continue;
    }
    if (!item || typeof item !== 'object' ||
        (!Array.isArray(item) && ![Object.prototype, null].includes(Object.getPrototypeOf(item)))) {
      throw new Error('Workflow data must contain only JSON values.');
    }
    if (depth > MAX_JSON_DEPTH) throw new Error('This workflow is nested too deeply (128 levels maximum).');
    if (active.has(item)) throw new Error('Workflow data must not contain circular references.');
    const array = Array.isArray(item);
    const objectKeys = array ? [] : Object.keys(item);
    values += array ? item.length : objectKeys.length;
    if (values > MAX_JSON_VALUES) throw new Error('This workflow contains too many values (250,000 maximum).');
    const keys = array ? Array.from({ length: item.length }, (_, index) => String(index)) : objectKeys.sort();
    active.add(item);
    append(array ? '[' : '{');
    pending.push({ close: item, text: array ? ']' : '}' });
    for (let index = keys.length - 1; index >= 0; index--) {
      const key = keys[index];
      pending.push({ value: (item as Record<string, unknown>)[key], depth: depth + 1 });
      if (!array) pending.push({ text: `${JSON.stringify(key)}:` });
      if (index > 0) pending.push({ text: ',' });
    }
  }
  return parts.join('');
}

/** A compact SHA-256 revision of bounded, canonical JSON, implemented by the audited hash library. */
export const savedStateSignature = (value: unknown): string =>
  SIGNATURE_PREFIX + bytesToHex(sha256(new TextEncoder().encode(canonicalJson(value))));
export const isSavedStateSignature = (value: unknown): value is string =>
  typeof value === 'string' && /^sha256:v1:[0-9a-f]{64}$/.test(value);
