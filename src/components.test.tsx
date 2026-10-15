// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Media } from './components';
import { getAsset, getThumbnail } from './client';
import { validateImagePreview } from './thumbnails';
import type { Result } from './types';

vi.mock('./client', () => ({ getAsset: vi.fn(), getThumbnail: vi.fn() }));
vi.mock('./thumbnails', () => ({ validateImagePreview: vi.fn() }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const result: Result = {
  id: 'same-id', promptId: 'run-1', nodeId: '1', asset: { filename: 'a.png', subfolder: '', type: 'output' },
  prompt: {}, title: 'Test image', workflow: 'Test', created: 1, duration: null, media: 'image',
  server: 'http://first.invalid', byStudio: true,
};
let root: Root;
let container: HTMLDivElement;
let counter = 0;

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(validateImagePreview).mockResolvedValue(undefined);
  counter = 0;
  vi.stubGlobal('IntersectionObserver', undefined);
  vi.spyOn(URL, 'createObjectURL').mockImplementation(() => `blob:test-${++counter}`);
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('media loading', () => {
  it('does not fetch offscreen thumbnails until they approach the viewport', async () => {
    let intersect: IntersectionObserverCallback = () => undefined;
    const disconnect = vi.fn();
    vi.stubGlobal('IntersectionObserver', class {
      constructor(callback: IntersectionObserverCallback) { intersect = callback; }
      observe = vi.fn();
      disconnect = disconnect;
    });
    vi.mocked(getThumbnail).mockResolvedValue(new Blob(['thumbnail']));
    await act(async () => root.render(<Media result={result} cacheMb={256} thumbnail />));
    expect(getThumbnail).not.toHaveBeenCalled();
    await act(async () => intersect([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver));
    expect(getThumbnail).toHaveBeenCalledTimes(1);
    expect(getAsset).not.toHaveBeenCalled();
    expect(container.querySelector('img')?.src).toBe('blob:test-1');
    expect(disconnect).toHaveBeenCalled();
  });

  it('loads thumbnails when IntersectionObserver is unavailable', async () => {
    vi.mocked(getThumbnail).mockResolvedValue(new Blob(['thumbnail']));
    await act(async () => root.render(<Media result={result} cacheMb={256} thumbnail />));
    expect(getThumbnail).toHaveBeenCalledTimes(1);
    expect(getAsset).not.toHaveBeenCalled();
  });

  it('does not display the previous server image while a matching id loads elsewhere', async () => {
    vi.mocked(getAsset).mockResolvedValueOnce(new Blob(['first']));
    await act(async () => root.render(<Media result={result} cacheMb={256} />));
    expect(container.querySelector('img')).not.toBeNull();
    let resolve!: (blob: Blob) => void;
    vi.mocked(getAsset).mockReturnValueOnce(new Promise(done => { resolve = done; }));
    await act(async () => root.render(<Media result={{ ...result, server: 'http://second.invalid' }} cacheMb={256} />));
    expect(container.querySelector('img')).toBeNull();
    await act(async () => resolve(new Blob(['second'])));
    expect(container.querySelector('img')?.src).toBe('blob:test-2');
  });

  it('reloads a changed asset even when its result id is unchanged', async () => {
    vi.mocked(getAsset).mockResolvedValue(new Blob(['image']));
    await act(async () => root.render(<Media result={result} cacheMb={256} />));
    await act(async () => root.render(<Media result={{ ...result, asset: { ...result.asset, filename: 'b.png' } }} cacheMb={256} />));
    expect(getAsset).toHaveBeenCalledTimes(2);
    expect(vi.mocked(getAsset).mock.calls[1][1].filename).toBe('b.png');
  });

  it('aborts the old view subscription when the result changes and on unmount', async () => {
    vi.mocked(getAsset).mockReturnValue(new Promise(() => undefined));
    await act(async () => root.render(<Media result={result} cacheMb={256} />));
    const first = vi.mocked(getAsset).mock.calls[0][3];
    await act(async () => root.render(<Media result={{ ...result, id: 'new', asset: { ...result.asset, filename: 'b.png' } }} cacheMb={256} />));
    const second = vi.mocked(getAsset).mock.calls[1][3];
    expect(first?.aborted).toBe(true);
    expect(second?.aborted).toBe(false);
    await act(async () => root.render(null));
    expect(second?.aborted).toBe(true);
  });

  it.each(['video', 'audio'] as const)('does not download %s files to fill gallery tiles', async media => {
    await act(async () => root.render(<Media result={{ ...result, media }} cacheMb={256} thumbnail />));
    expect(getAsset).not.toHaveBeenCalled();
    expect(getThumbnail).not.toHaveBeenCalled();
    expect(container.querySelector('video, audio')).toBeNull();
    expect(container.textContent).toContain(media === 'video' ? 'Video' : 'Audio');
  });

  it('keeps oversized-original guidance visible rather than replacing it with a generic cache error', async () => {
    vi.mocked(getAsset).mockRejectedValue(new Error('This original is too large to display. Use Download original.'));
    await act(async () => root.render(<Media result={result} cacheMb={256} />));
    expect(container.textContent).toContain('Use Download original');
  });

  it('checks full-resolution image pixels before handing an original to the renderer', async () => {
    vi.mocked(getAsset).mockResolvedValue(new Blob(['image']));
    vi.mocked(validateImagePreview).mockRejectedValue(new Error('This image is too large to display (64 megapixels maximum). Use Download original.'));
    await act(async () => root.render(<Media result={result} cacheMb={256} />));
    expect(validateImagePreview).toHaveBeenCalledWith(expect.any(Blob), false);
    expect(container.querySelector('img')).toBeNull();
    expect(URL.createObjectURL).not.toHaveBeenCalled();
    expect(container.textContent).toContain('64 megapixels');
  });
});
