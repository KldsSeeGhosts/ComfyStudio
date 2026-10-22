// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import App from './App';
import { DEFAULT_SETTINGS, EMPTY_PROGRESS } from './types';
import type { Studio } from './useStudio';

let studio: Studio;
vi.mock('./useStudio', () => ({
  useStudio: () => studio,
  usePersisted: (_key: string, initial: unknown) => useState(initial),
}));
vi.mock('./chrome', () => ({ useTheme: vi.fn(), useWindowChrome: vi.fn(), setFullscreen: vi.fn() }));
vi.mock('./StudioView', () => ({ StudioView: () => null }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('does not generate or cancel runs behind the service confirmation dialog', async () => {
  const generate = vi.fn();
  const cancelRun = vi.fn();
  studio = {
    settings: DEFAULT_SETTINGS, profile: DEFAULT_SETTINGS.profiles[0], activeId: 'test',
    active: { id: 'test', name: 'Test', prompt: {}, issues: [], pinned: [] }, workflows: [], definitions: {},
    queue: { queue_pending: [], queue_running: [[0, 'running', {}, {}, []]] }, progress: EMPTY_PROGRESS,
    page: 'studio', serviceConfirm: 'stop', service: { state: 'active' }, stats: null,
    error: null, notice: null, selected: null, generate, cancelRun, setServiceConfirm: vi.fn(),
    results: [], sessionIds: [], lostRuns: [], favorites: [], connection: 'connected',
  } as unknown as Studio;
  const container = document.createElement('div');
  document.body.append(container);
  const root = createRoot(container);
  try {
    await act(async () => root.render(<App />));
    expect(container.querySelector('dialog[open]')).not.toBeNull();
    const editing = vi.fn((_command: string) => true);
    Object.defineProperty(document, 'execCommand', { configurable: true, value: editing });
    const field = document.createElement('textarea');
    container.querySelector('dialog')!.append(field);
    for (const event of [
      { key: 'z', ctrlKey: true }, { key: 'z', ctrlKey: true, shiftKey: true },
      { key: 'y', ctrlKey: true }, { key: 'z', metaKey: true },
    ]) field.dispatchEvent(new KeyboardEvent('keydown', { ...event, bubbles: true, cancelable: true }));
    expect(editing.mock.calls.map(([command]) => command)).toEqual(['undo', 'redo', 'redo', 'undo']);
    Reflect.deleteProperty(document, 'execCommand');
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true }));
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    });
    expect(generate).not.toHaveBeenCalled();
    expect(cancelRun).not.toHaveBeenCalled();
    studio = { ...studio, serviceConfirm: null };
    await act(async () => root.render(<App />));
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true }));
    });
    expect(generate).toHaveBeenCalledTimes(1);
  } finally {
    Reflect.deleteProperty(document, 'execCommand');
    await act(async () => root.unmount());
    container.remove();
  }
});
