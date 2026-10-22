import { createRoot } from 'react-dom/client';
import '@fontsource-variable/inter/opsz.css';
import '@fontsource-variable/source-serif-4/opsz.css';
import App from './App';
import { applyTheme } from './chrome';
import './styles/tokens.css';
import './styles/base.css';
import './styles/library.css';
import './styles/settings.css';
import './styles/dialogs.css';
import './styles/shell.css';
import './styles/studio.css';

// Set the palette before the first paint so a dark window never flashes light.
try { applyTheme(JSON.parse(localStorage.getItem('comfy-studio:settings') ?? '{}')?.theme); } catch { applyTheme(); }

createRoot(document.getElementById('root')!).render(<App />);
