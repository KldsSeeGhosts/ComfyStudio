import { createRoot } from 'react-dom/client';
import '@fontsource-variable/mona-sans/standard.css';
import '@fontsource-variable/newsreader/opsz.css';
import '@fontsource/jetbrains-mono/400.css';
import App from './App';
import { applyTheme } from './chrome';
import './styles.css';

// Set the palette before the first paint so a dark window never flashes light.
try { applyTheme(JSON.parse(localStorage.getItem('comfy-studio:settings') ?? '{}')?.theme); } catch { applyTheme(); }

createRoot(document.getElementById('root')!).render(<App />);
