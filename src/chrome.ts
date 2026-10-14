import { useEffect } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { native } from './client';
import type { Theme } from './types';

/** Sets the light or dark palette on the page, and the window's own appearance to match so menus and pickers agree. */
export function applyTheme(theme: Theme = 'system') {
  const dark = theme === 'dark' || theme === 'system' && matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  if (native) void getCurrentWindow().setTheme(theme === 'system' ? null : theme).catch(() => undefined);
}

export function useTheme(theme: Theme = 'system') {
  useEffect(() => {
    applyTheme(theme);
    if (theme !== 'system') return;
    const media = matchMedia('(prefers-color-scheme: dark)');
    const follow = () => applyTheme('system');
    media.addEventListener('change', follow);
    return () => media.removeEventListener('change', follow);
  }, [theme]);
}

/** The macOS window has no title bar of its own, so the interface draws one and leaves room for the traffic lights. */
const overlayChrome = native && /Mac/.test(navigator.platform);

/** Puts the window (or, in a browser, the page) into full screen. Resolves to whether it changed anything. */
export async function setFullscreen(on: boolean) {
  try {
    if (native) {
      const appWindow = getCurrentWindow();
      if (await appWindow.isFullscreen() === on) return false;
      await appWindow.setFullscreen(on);
      return true;
    }
    if (Boolean(document.fullscreenElement) === on) return false;
    if (on) await document.documentElement.requestFullscreen(); else await document.exitFullscreen();
    return true;
  } catch { return false; }
}

export function useWindowChrome() {
  useEffect(() => {
    if (!overlayChrome) return;
    const root = document.documentElement;
    const appWindow = getCurrentWindow();
    // The traffic lights hide in full screen, so the room reserved for them goes too.
    const sync = () => void appWindow.isFullscreen().then(full => { root.dataset.fullscreen = String(full); }).catch(() => undefined);
    root.dataset.chrome = 'overlay';
    sync();
    const unlisten = appWindow.onResized(sync);
    return () => { void unlisten.then(stop => stop()); delete root.dataset.chrome; delete root.dataset.fullscreen; };
  }, []);
}
