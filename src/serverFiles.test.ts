import { beforeEach, describe, expect, it, vi } from 'vitest';
import { request } from './client';
import { FileConflictError, readServerFileAtRevision, serverFileRevision, workflowFromRecipe } from './serverFiles';
import type { Json } from './types';

vi.mock('./client', async importOriginal => ({
  ...await importOriginal<typeof import('./client')>(),
  request: vi.fn(),
}));
beforeEach(() => vi.mocked(request).mockReset());

describe('conservative server-file revision checks', () => {
  const original: Json = { nodes: [{ id: 1, type: 'Test', pos: [10, 20] }], links: [] };
  const path = 'workflows/test.json';

  it('accepts identical contents even if JSON property order changed', async () => {
    const current: Json = { links: [], nodes: [{ pos: [10, 20], type: 'Test', id: 1 }] };
    vi.mocked(request).mockResolvedValue(current);
    expect(await readServerFileAtRevision('http://server', path, serverFileRevision(original))).toBe(current);
    expect(request).toHaveBeenCalledExactlyOnceWith('http://server', '/userdata/workflows%2Ftest.json');
  });

  it('rejects an externally changed layout rather than checking only prompt values', async () => {
    vi.mocked(request).mockResolvedValue({ nodes: [{ id: 1, type: 'Test', pos: [30, 40] }], links: [] });
    await expect(readServerFileAtRevision('http://server', path, serverFileRevision(original))).rejects.toBeInstanceOf(FileConflictError);
    expect(request).toHaveBeenCalledTimes(1);
  });

  it('requires a verifiable loaded version and fails before requesting an unknown one', async () => {
    await expect(readServerFileAtRevision('http://server', path, undefined)).rejects.toThrow(/save a new copy/i);
    await expect(readServerFileAtRevision('http://server', path, '6f9609d9')).rejects.toBeInstanceOf(FileConflictError);
    expect(request).not.toHaveBeenCalled();
  });

  it('reports deletion as a conflict but propagates access denial unchanged', async () => {
    vi.mocked(request).mockRejectedValueOnce(new Error('{"status":404}'));
    await expect(readServerFileAtRevision('http://server', path, serverFileRevision(original))).rejects.toBeInstanceOf(FileConflictError);
    const denied = new Error('Authentication denied.');
    vi.mocked(request).mockRejectedValueOnce(denied);
    await expect(readServerFileAtRevision('http://server', path, serverFileRevision(original))).rejects.toBe(denied);
  });

  it('records the whole recipe revision, including metadata outside its prompt', () => {
    const raw: Json = { format: 'comfy-studio-recipe', version: 1, name: 'Test', saved: '2026-10-16T00:00:00Z',
      prompt: { 1: { class_type: 'Test', inputs: {} } }, pinned: [], basedOn: 'workflows/test.json' };
    expect(workflowFromRecipe(raw, 'comfy-studio/recipes/test.json', 'http://server')?.serverRevision).toBe(serverFileRevision(raw));
    expect(serverFileRevision({ ...raw, name: 'Different metadata' })).not.toBe(serverFileRevision(raw));
  });
});
