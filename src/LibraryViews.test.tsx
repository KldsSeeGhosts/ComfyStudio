// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { GalleryView } from './LibraryViews';
import { Media } from './components';
import type { Studio } from './useStudio';
import type { Result } from './types';

vi.mock('./components', async original => ({
  ...await original<typeof import('./components')>(),
  Media: vi.fn(({ result }: { result: Result }) => <img alt={result.title} />),
}));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root, container: HTMLDivElement;
const results: Result[] = Array.from({ length: 10000 }, (_, index) => ({
  id: `result-${index}`, promptId: `run-${index}`, nodeId: '1',
  asset: { filename: `${index}.png`, subfolder: '', type: 'output' },
  prompt: {}, title: `Synthetic ${index}`, workflow: 'Test', created: 1, duration: null, media: 'image',
  server: 'http://synthetic.invalid', byStudio: true,
}));
const onDetail = vi.fn(), onFavorite = vi.fn();
const studio = { results, favorites: [], settings: { cacheMb: 256 }, server: 'http://synthetic.invalid',
  connection: 'connected', toggleFavorite: onFavorite } as unknown as Studio;

beforeEach(() => {
  vi.clearAllMocks(); vi.useFakeTimers();
  vi.stubGlobal('matchMedia', () => ({ matches: false }));
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => setTimeout(() => callback(0), 1));
  vi.stubGlobal('cancelAnimationFrame', clearTimeout);
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1200);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(720);
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    return new DOMRect(0, this.classList.contains('gallery-grid') ? 140 - (this.parentElement?.scrollTop ?? 0) : 0, 1200, 720);
  });
  vi.spyOn(HTMLElement.prototype, 'scrollIntoView').mockImplementation(() => undefined);
  container = document.createElement('div'); document.body.append(container);
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers();
});
const render = (next = studio) => act(async () => root.render(<GalleryView studio={next} onDetail={onDetail} />));
const scroll = async (top: number) => {
  const page = container.querySelector('main')!;
  await act(async () => { page.scrollTop = top; page.dispatchEvent(new Event('scroll')); await vi.advanceTimersByTimeAsync(2); });
};

describe('windowed gallery', () => {
  it('mounts only nearby rows and advances through all results without Load more', async () => {
    await render();
    expect(container.querySelector('[role="list"]')?.getAttribute('aria-label')).toBe('10000 gallery results');
    expect(container.querySelectorAll('.gallery-card').length).toBeLessThan(25);
    expect(container.textContent).not.toContain('Load more');
    await scroll(5000);
    expect(Number(container.querySelector<HTMLElement>('.gallery-card')?.dataset.galleryIndex)).toBeGreaterThan(40);
    expect(container.querySelectorAll('.gallery-card').length).toBeLessThan(30);
  });

  it('does not rerender tiles on unrelated updates, and only updates the favorite that changed', async () => {
    await render();
    const initial = vi.mocked(Media).mock.calls.length;
    await render({ ...studio, notice: 'Unrelated progress update' });
    expect(Media).toHaveBeenCalledTimes(initial);
    await render({ ...studio, favorites: ['result-0'] });
    expect(Media).toHaveBeenCalledTimes(initial + 1);
  });

  it('retains focused cards while scrolling and can navigate directly to the last result', async () => {
    await render();
    const first = container.querySelector<HTMLButtonElement>('.result-tile')!;
    await act(async () => first.focus());
    await scroll(5000);
    expect(document.activeElement).toBe(first);
    expect(container.contains(first)).toBe(true);
    await act(async () => first.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true })));
    expect(document.activeElement?.getAttribute('aria-label')).toBe('View Synthetic 9999');
    expect(container.querySelectorAll('.gallery-card').length).toBeLessThan(30);
  });

  it('resets scrolling when filters change and keeps result actions wired to the correct record', async () => {
    await render();
    await scroll(5000);
    const input = container.querySelector<HTMLInputElement>('input[aria-label="Search gallery"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'Synthetic 9999');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(container.querySelector('main')?.scrollTop).toBe(0);
    expect(container.querySelectorAll('.gallery-card')).toHaveLength(1);
    await act(async () => container.querySelector<HTMLButtonElement>('.result-tile')!.click());
    expect(onDetail).toHaveBeenCalledWith(results[9999]);
  });
});
