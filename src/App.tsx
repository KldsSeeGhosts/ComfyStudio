import { useEffect, useRef, useState } from 'react';
import {
  ArrowDownToLine, Bookmark, Check, ChevronDown, ChevronRight, ImageIcon, Keyboard, Layers3, LayoutGrid, ListOrdered,
  Monitor, Search, Server, Settings, SlidersHorizontal, Workflow as WorkflowIcon, X,
} from 'lucide-react';
import { Button, bytesLabel, Dialog, IconButton, shortcut } from './components';
import { StudioView } from './StudioView';
import { GalleryView, GraphView, ResultDetail, WorkflowsView } from './LibraryViews';
import { ServerView, SettingsView } from './ServerViews';
import { useStudio, type Studio } from './useStudio';
import { controlsFor } from './workflows';
import { exportJson } from './client';
import { DEMO_SERVER, demoPrompt } from './demo';
import type { Page, Result, Workflow } from './types';

const NAVIGATION: { id: Page; label: string; icon: typeof ImageIcon; key: string }[] = [
  { id: 'studio', label: 'Studio', icon: SlidersHorizontal, key: '1' },
  { id: 'workflows', label: 'Workflows', icon: WorkflowIcon, key: '2' },
  { id: 'gallery', label: 'Gallery', icon: LayoutGrid, key: '3' },
  { id: 'server', label: 'Server', icon: Server, key: '4' },
  { id: 'settings', label: 'Settings', icon: Settings, key: ',' },
];
const editable = (target: EventTarget | null) =>
  target instanceof HTMLElement && (['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName) || target.isContentEditable);

function Palette({ studio, onClose, onSave, onRevealControl, initial = '' }: { studio: Studio; onClose: () => void; onSave: () => void; onRevealControl: () => void; initial?: string }) {
  const [search, setSearch] = useState(initial);
  const [index, setIndex] = useState(0);
  const commands = [
    { label: studio.settings.demo ? 'Simulate a run' : 'Generate a run', group: 'Actions', key: '⌘ ↵', run: () => void studio.generate(), disabled: studio.connection !== 'connected' },
    { label: 'Retry connection', group: 'Actions', key: '', run: () => void studio.testConnection() },
    { label: 'Save recipe', group: 'Actions', key: '⌘ S', run: onSave },
    { label: 'Load server workflows', group: 'Actions', key: '', run: () => void studio.loadServerWorkflows(), disabled: studio.connection !== 'connected' },
    { label: 'Export current API workflow', group: 'Actions', key: '', run: () => studio.active && void exportJson(studio.active.name, studio.active.prompt).catch(cause => studio.setError(String(cause))), disabled: Boolean(studio.active?.issues.length) },
    ...NAVIGATION.map(page => ({ label: `Open ${page.label}`, group: 'Navigation', key: `⌘ ${page.key}`, run: () => studio.setPage(page.id) })),
    ...studio.workflows.filter(workflow => !workflow.server || workflow.server === studio.server).map(workflow => ({
      label: workflow.name, group: 'Workflows', key: workflow.source, run: () => studio.selectWorkflow(workflow),
    })),
    ...controlsFor(studio.active?.prompt ?? {}, studio.definitions).map(control => ({
      label: `Adjust ${control.label}`, group: 'Controls', key: `#${control.nodeId}`, run: () => {
        studio.setPage('studio');
        onRevealControl();
        setTimeout(() => {
          const container = document.querySelector(`[data-control="${CSS.escape(control.id)}"]`);
          let parent = container?.parentElement;
          while (parent) {
            if (parent instanceof HTMLDetailsElement) parent.open = true;
            parent = parent.parentElement;
          }
          const element = container?.querySelector<HTMLElement>('input, textarea, select, button[id]');
          element?.scrollIntoView({ block: 'center' }); element?.focus();
        }, 100);
      },
    })),
  ];
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const matches = commands.filter(command => words.every(word => `${command.label} ${command.group}`.toLowerCase().includes(word)));
  const choose = (position: number) => {
    const command = matches[position]; if (!command || command.disabled) return;
    onClose(); command.run();
  };
  return <Dialog title="Commands and workflows" onClose={onClose}>
    <div className="palette-search"><Search size={19} /><input autoFocus aria-label="Search commands and workflows" value={search}
      placeholder="Find a workflow, control or command…" onChange={event => { setSearch(event.target.value); setIndex(0); }}
      onKeyDown={event => {
        if (event.key === 'ArrowDown') { event.preventDefault(); setIndex(value => Math.min(matches.length - 1, value + 1)); }
        if (event.key === 'ArrowUp') { event.preventDefault(); setIndex(value => Math.max(0, value - 1)); }
        if (event.key === 'Enter') { event.preventDefault(); choose(index); }
      }} /></div>
    <div className="palette-results" role="listbox" aria-label="Commands">
      {matches.map((command, position) => <button type="button" role="option" aria-selected={index === position} className={index === position ? 'selected' : ''}
        key={`${command.group}:${command.label}:${command.key}`} onMouseEnter={() => setIndex(position)} onClick={() => choose(position)} disabled={command.disabled}>
        <span><strong>{command.label}</strong><small>{command.group}</small></span><kbd>{shortcut(command.key)}</kbd><ChevronRight size={14} /></button>)}
      {!matches.length && <p>No matching commands. Try a workflow name or “steps”.</p>}
    </div><footer className="palette-footer"><span>↑ ↓ to move</span><span>↵ to select</span><span>Esc to close</span></footer>
  </Dialog>;
}

function SaveRecipe({ studio, onClose }: { studio: Studio; onClose: () => void }) {
  const [name, setName] = useState(`${studio.active?.name ?? 'Workflow'} recipe`);
  return <Dialog title="Save recipe" onClose={onClose}><form className="dialog-content" onSubmit={event => {
    event.preventDefault(); if (name.trim()) { studio.saveRecipe(name.trim()); onClose(); }
  }}><label>Recipe name<input autoFocus value={name} onChange={event => setName(event.target.value)} required /></label>
    <p>A separate snapshot of this graph and its current inputs. Saved on this device, with no changes to the server.</p>
    <div className="actions"><Button onClick={onClose}>Cancel</Button><Button type="submit" className="primary"><Check size={15} /> Save recipe</Button></div></form></Dialog>;
}

export default function App() {
  const studio = useStudio();
  const [modal, setModal] = useState<'palette' | 'workflow' | 'save' | 'shortcuts' | null>(null);
  const [graph, setGraph] = useState<Workflow | null>(null);
  const [detail, setDetail] = useState<Result | null>(null);
  const [recipeOpen, setRecipeOpen] = useState(false);
  const [shelfOpen, setShelfOpen] = useState(false);
  const previousDemo = useRef(false);
  const realWorkflow = useRef(studio.activeId === 'demo-light-studies' ? 'starter-sdxl' : studio.activeId);
  const fileRef = useRef<HTMLInputElement>(null);
  const activeRuns = studio.queue.queue_running.length + studio.queue.queue_pending.length;
  const gpu = studio.stats?.devices?.[0];
  const used = gpu ? gpu.vram_total - gpu.vram_free : 0;
  const controlCount = controlsFor(studio.active?.prompt ?? {}, studio.definitions).length;

  useEffect(() => {
    if (studio.settings.demo && !previousDemo.current) {
      if (studio.active?.server !== DEMO_SERVER) realWorkflow.current = studio.activeId;
      const demoId = 'demo-light-studies';
      if (!studio.workflows.some(workflow => workflow.id === demoId)) {
        studio.setWorkflows(items => [...items, {
          id: demoId, name: 'Light studies (demo)', source: 'starter', prompt: demoPrompt(),
          issues: [], pinned: [], updated: Date.now(), server: DEMO_SERVER,
        }]);
      }
      studio.setActiveId(demoId);
    } else if (!studio.settings.demo && previousDemo.current) studio.setActiveId(realWorkflow.current);
    previousDemo.current = studio.settings.demo;
  }, [studio.settings.demo]);

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      const modifier = event.metaKey || event.ctrlKey;
      if (modifier && event.key.toLowerCase() === 'k') { event.preventDefault(); setModal('palette'); return; }
      if (modifier && event.key.toLowerCase() === 'o') { event.preventDefault(); setModal('workflow'); return; }
      if (modal || graph || detail) return;
      if (event.key === 'Escape' && (recipeOpen || shelfOpen)) {
        event.preventDefault(); setRecipeOpen(false); setShelfOpen(false); return;
      }
      if (modifier && event.key === 'Enter') { event.preventDefault(); void studio.generate(event.shiftKey ? 4 : undefined); return; }
      if (modifier && event.key.toLowerCase() === 's') { event.preventDefault(); setModal('save'); return; }
      if (modifier && event.key.toLowerCase() === 'e') {
        event.preventDefault(); studio.setPage('studio'); setRecipeOpen(value => !value); setShelfOpen(false); return;
      }
      if (modifier && event.key.toLowerCase() === 'j') {
        event.preventDefault(); studio.setPage('studio'); setShelfOpen(value => !value); setRecipeOpen(false); return;
      }
      const nav = NAVIGATION.find(page => page.key === event.key);
      if (modifier && nav) { event.preventDefault(); studio.setPage(nav.id); return; }
      if (editable(event.target)) {
        if (event.key === 'Escape') (event.target as HTMLElement).blur();
        return;
      }
      if (event.key === '?') { event.preventDefault(); setModal('shortcuts'); }
      if (event.key.toLowerCase() === 'f' && studio.selected) studio.toggleFavorite(studio.selected.id);
      if (event.key.toLowerCase() === 'r' && studio.selected) studio.reuse(studio.selected);
      if (event.key === 'Escape' && studio.queue.queue_running[0]) void studio.cancelRun(studio.queue.queue_running[0][1], true);
      if (['ArrowLeft', 'ArrowRight'].includes(event.key) && studio.page === 'studio' && studio.selected) {
        const index = studio.results.findIndex(result => result.id === studio.selected?.id);
        const next = studio.results[index + (event.key === 'ArrowRight' ? -1 : 1)];
        if (next) studio.setSelected(next);
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [studio, modal, graph, detail, recipeOpen, shelfOpen]);

  return <div className={`app ${studio.settings.demo ? 'demo-workspace' : ''}`}>
    <nav className="rail" aria-label="Main navigation">
      <a className="monogram" href="#" title="ComfyStudio" aria-label="ComfyStudio, open Studio"
        onClick={event => { event.preventDefault(); studio.setPage('studio'); }}><span aria-hidden="true">C</span></a>
      {NAVIGATION.map(page => <button type="button" key={page.id} className={page.id === 'settings' ? 'nav-settings' : ''}
        title={shortcut(`${page.label} (⌘${page.key})`)} aria-label={page.label}
        aria-current={studio.page === page.id ? 'page' : undefined}
        onClick={() => { studio.setPage(page.id); setRecipeOpen(false); setShelfOpen(false); }}><page.icon size={19} />
        {page.id === 'studio' && activeRuns > 0 && <span className="nav-badge">{activeRuns}</span>}
        <span className="nav-label">{page.label}</span></button>)}
    </nav>
    <div className="workspace">
    {studio.settings.demo && <div className="demo-banner"><Monitor size={14} /><span><strong>Demo workspace.</strong>{' '}
      <span className="demo-long">Labeled illustrations, not generations. No server requests or GPU jobs.</span>
      <span className="demo-short">Illustrations only, no GPU jobs.</span></span>
      <button type="button" onClick={() => studio.setSettings(current => ({ ...current, demo: false }))}>
        <span className="demo-long">Return to your server</span><span className="demo-short">Exit demo</span><X size={12} /></button></div>}
    <header className="toolbar">
      {studio.page === 'studio' ? <>
        <IconButton className="inspector-toggle" title="Toggle generation controls" aria-expanded={recipeOpen} onClick={() => { setRecipeOpen(value => !value); setShelfOpen(false); }}><SlidersHorizontal size={17} /></IconButton>
        <button className="workflow-switch" type="button" onClick={() => setModal('workflow')} title={shortcut('Switch workflow (⌘O)')}>
          <span className="workflow-mark"><WorkflowIcon size={16} /></span>
          <span><strong>{studio.active?.name ?? 'Choose a workflow'}</strong><small>{Object.keys(studio.active?.prompt ?? {}).length} nodes, {controlCount} controls</small></span>
          <ChevronDown size={14} /></button>
        <span className="toolbar-divider" />
        <Button className="ghost toolbar-action" disabled={!studio.active} title="Inspect read-only graph" onClick={() => studio.active && setGraph(studio.active)}><Layers3 size={15} /><span>Graph</span></Button>
        <Button className="ghost toolbar-action" disabled={!studio.active} title={shortcut('Save recipe (⌘S)')} onClick={() => setModal('save')}><Bookmark size={15} /><span>Save recipe</span></Button>
      </> : <h1 className="page-title">{NAVIGATION.find(page => page.id === studio.page)?.label}</h1>}
      <div className="toolbar-right">
        <button type="button" className="command-trigger" aria-label="Search or run a command" onClick={() => setModal('palette')}><Search size={14} /><span>Search commands or workflows</span><kbd>{shortcut('⌘ K')}</kbd></button>
        <button type="button" className={`queue-chip ${activeRuns ? 'live' : ''}`} title="Open queue and gallery"
          aria-label={`Open queue and gallery, ${activeRuns} run${activeRuns === 1 ? '' : 's'}`} onClick={() => {
          studio.setPage('studio'); setShelfOpen(value => !value); setRecipeOpen(false);
        }}><ListOrdered size={15} /><span>Queue</span><strong>{activeRuns}</strong></button>
        <button type="button" className={`host-pill ${studio.connection}`} onClick={() => studio.setPage('server')} aria-label={`${studio.settings.demo ? 'Demo workspace' : studio.profile.name}, ${studio.connection === 'connected' ? studio.settings.demo ? 'simulated' : 'connected' : studio.connection}. Open server.`}>
          <i className={`status-dot ${studio.connection}`} /><strong>{studio.settings.demo ? 'Demo workspace' : studio.profile.name}</strong>
          {gpu && studio.connection === 'connected' && !studio.settings.demo && <span className="host-gpu"><i className="mini-memory"><i style={{ width: `${gpu.vram_total ? used / gpu.vram_total * 100 : 0}%` }} /></i>{bytesLabel(used)} / {bytesLabel(gpu.vram_total)}</span>}
        </button>
        <IconButton className="shelf-toggle" title="Toggle gallery and queue" aria-expanded={shelfOpen} onClick={() => {
          studio.setPage('studio'); setShelfOpen(value => !value); setRecipeOpen(false);
        }}><LayoutGrid size={17} /></IconButton>
        <IconButton className="shortcut-button" title="Keyboard shortcuts (?)" onClick={() => setModal('shortcuts')}><Keyboard size={17} /></IconButton>
      </div>
    </header>
    <div className="main-content">
      {studio.page === 'studio' && <StudioView studio={studio} onDetail={setDetail} recipeOpen={recipeOpen} shelfOpen={shelfOpen}
        onRecipe={() => { setRecipeOpen(value => !value); setShelfOpen(false); }}
        onShelf={() => { setShelfOpen(value => !value); setRecipeOpen(false); }} />}
      {studio.page === 'workflows' && <WorkflowsView studio={studio} onGraph={setGraph} />}
      {studio.page === 'gallery' && <GalleryView studio={studio} onDetail={setDetail} />}
      {studio.page === 'server' && <ServerView studio={studio} />}
      {studio.page === 'settings' && <SettingsView studio={studio} />}
    </div>
    </div>
    <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={event => {
      const file = event.target.files?.[0]; if (file) void studio.importFile(file); event.target.value = '';
    }} />
    {modal === 'palette' || modal === 'workflow' ? <Palette studio={studio} initial={modal === 'workflow' ? 'Workflows' : ''}
      onClose={() => setModal(null)} onSave={() => setModal('save')} onRevealControl={() => { setRecipeOpen(true); setShelfOpen(false); }} /> : null}
    {modal === 'save' && <SaveRecipe studio={studio} onClose={() => setModal(null)} />}
    {modal === 'shortcuts' && <Dialog title="Keyboard shortcuts" onClose={() => setModal(null)}><div className="dialog-content">
      <p>Use Ctrl on Linux or Windows, and ⌘ on macOS. Escape first leaves a text field; a second press stops a running job.</p>
      <div className="shortcut-grid">{[
        ['Generate', '⌘ Enter'], ['Generate four runs', '⌘ Shift Enter'], ['Commands', '⌘ K'], ['Switch workflow', '⌘ O'],
        ['Save recipe', '⌘ S'], ['Studio / Workflows / Gallery / Server', '⌘ 1–4'], ['Generation controls', '⌘ E'], ['Gallery and queue', '⌘ J'],
        ['Favorite result', 'F'], ['Recall recipe', 'R'], ['Previous / next result', '← / →'],
      ].map(([label, key]) => <div key={label}><span>{label}</span><kbd>{shortcut(key)}</kbd></div>)}</div>
      <div className="actions"><Button onClick={() => { setModal(null); fileRef.current?.click(); }}><ArrowDownToLine size={14} /> Import a workflow</Button>
        <Button className="primary" onClick={() => setModal(null)}>Got it</Button></div></div></Dialog>}
    {graph && <GraphView studio={studio} workflow={graph} onClose={() => setGraph(null)} />}
    {detail && <ResultDetail studio={studio} result={detail} onClose={() => setDetail(null)} onChange={setDetail} onGraph={setGraph} />}
    {studio.error && <section className="error-notice" role="alert"><header><strong>Something needs your attention</strong><IconButton title="Dismiss error" onClick={studio.clearError}><X size={16} /></IconButton></header>
      <p>{studio.error}</p>{Object.keys(studio.nodeErrors).length > 0 && <Button onClick={() => { if (studio.active) setGraph(studio.active); studio.clearError(); }}>Inspect graph</Button>}</section>}
    {studio.notice && <div className="toast" role="status"><Check size={16} />{studio.notice}</div>}
  </div>;
}
