import { describe, expect, it } from 'vitest';
import { ThumbnailMemory } from './thumbnailMemory';

describe('small thumbnail memory cache', () => {
  it('evicts by recency and enforces byte and entry budgets', () => {
    const memory = new ThumbnailMemory(8, 2);
    memory.put('a', new Blob(['aaaa']));
    memory.put('b', new Blob(['bbbb']));
    expect(memory.get('a')?.size).toBe(4);
    memory.put('c', new Blob(['cccc']));
    expect(memory.get('b')).toBeUndefined();
    expect(memory.get('a')).toBeDefined();
    memory.put('huge', new Blob(['too large']));
    expect(memory.get('huge')).toBeUndefined();
    memory.put('a', new Blob(['a']));
    memory.put('d', new Blob(['d']));
    expect(memory.get('c')).toBeUndefined();
    memory.delete('a');
    expect(memory.get('a')).toBeUndefined();
    memory.clear();
    expect(memory.get('d')).toBeUndefined();
  });
});
