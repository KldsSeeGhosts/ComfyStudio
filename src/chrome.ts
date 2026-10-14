import { useEffect } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { native } from './client';

/** The macOS window has no title bar of its own, so the interface draws one and leaves room for the traffic lights. */
const overlayChrome = native && /Mac/.test(navigator.platform);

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
