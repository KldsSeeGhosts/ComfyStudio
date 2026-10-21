import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDownToLine, Bookmark, Check, ChevronDown, ChevronRight, ImageIcon, Layers3, LayoutGrid, ListOrdered,
  Monitor, Moon, PanelLeftClose, PanelLeftOpen, PanelRightClose, PanelRightOpen, Search, Server, Settings, SlidersHorizontal, Sun, Trash2,
  Workflow as WorkflowIcon, X,
} from 'lucide-react';
import { BrandMark, Button, bytesLabel, Dialog, IconButton, shortcut, useMediaQuery } from './components';
import { StudioView } from './StudioView';
import { GalleryView, GraphView, ResultDetail, WorkflowsView } from './LibraryViews';
import { ServerView, SettingsView } from './ServerViews';
import { usePersisted, useStudio, type Studio } from './useStudio';
import { setFullscreen, useTheme, useWindowChrome } from './chrome';
import { controlsFor, errorMessage, patchEditorGraph } from './workflows';
import { baseName, FileExistsError, readServerFile, RECIPE_DIR, serverFileRevision, WORKFLOW_DIR } from './serverFiles';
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

function Palette({ studio, onClose, onSave, onShortcuts, onRevealControl, onTheater, initial = '' }: { studio: Studio; onClose: () => void; onSave: () => void; onShortcuts: () => void; onRevealControl: () => void; onTheater: () => void; initial?: string }) {
  const [search, setSearch] = useState(initial);
  const [index, setIndex] = useState(0);
  const commands = [
    { label: studio.settings.demo ? 'Simulate a run' : 'Generate a run', group: 'Actions', key: '⌘ ↵', run: () => void studio.generate(), disabled: studio.connection !== 'connected' },
    { label: studio.auto ? 'Turn off Auto' : 'Turn on Auto', group: 'Actions', key: '', run: () => studio.setAuto(!studio.auto), disabled: !studio.auto && studio.connection !== 'connected' },
    { label: 'Full screen image', group: 'Actions', key: '⌘ ⇧ F', run: onTheater },
    { label: 'Retry connection', group: 'Actions', key: '', run: () => void studio.testConnection() },
    ...studio.serviceReady ? [
      { label: 'Start ComfyUI', group: 'Server', key: '', run: () => studio.requestService('start'), disabled: Boolean(studio.service.busy) || studio.service.state === 'active' },
      { label: 'Restart ComfyUI', group: 'Server', key: '', run: () => studio.requestService('restart'), disabled: Boolean(studio.service.busy) },
      { label: 'Stop ComfyUI', group: 'Server', key: '', run: () => studio.requestService('stop'), disabled: Boolean(studio.service.busy) || studio.service.state === 'inactive' },
    ] : [],
    { label: 'Save workflow or recipe', group: 'Actions', key: '⌘ S', run: onSave },
    { label: 'Keyboard shortcuts', group: 'Actions', key: '?', run: onShortcuts },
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

type SaveMode = 'update' | 'update-recipe' | 'copy' | 'recipe' | 'device';

function SaveDialog({ studio, onClose }: { studio: Studio; onClose: () => void }) {
  const workflow = studio.active;
  const online = studio.connection === 'connected' && !studio.settings.demo;
  const file = workflow?.serverFile;
  const inWorkflows = workflow?.server === studio.server && Boolean(file?.startsWith(`${WORKFLOW_DIR}/`));
  const inRecipes = workflow?.server === studio.server && Boolean(file?.startsWith(`${RECIPE_DIR}/`));
  const writeBack = useMemo(() => workflow?.original && !workflow.issues.length
    ? patchEditorGraph(workflow.original, workflow.prompt, studio.definitions) : null, [workflow, studio.definitions]);
  const canWriteBack = Boolean(writeBack?.verified);
  const host = studio.profile.name;
  const options: { id: SaveMode; title: string; note: string }[] = [
    ...(online && inWorkflows && canWriteBack ? [{ id: 'update' as const, title: `Update ${baseName(file!)} on ${host}`,
      note: 'Replaces the ComfyUI workflow file with your edits. The current file is copied to a backup first.' }] : []),
    ...(online && inRecipes ? [{ id: 'update-recipe' as const, title: `Update recipe ${workflow!.name}`,
      note: 'Replaces this recipe on the server.' }] : []),
    ...(online && canWriteBack ? [{ id: 'copy' as const, title: 'Save as a new ComfyUI workflow',
      note: 'Appears in ComfyUI’s workflow list with its original layout.' }] : []),
    ...(online ? [{ id: 'recipe' as const, title: 'Save as a recipe on the server',
      note: 'Keeps these settings and pinned controls on every device. ComfyUI does not list recipes.' }] : []),
    { id: 'device', title: 'Keep on this device only', note: 'A separate snapshot. The server is not changed.' },
  ];
  const [mode, setMode] = useState<SaveMode>(options[0].id);
  const [name, setName] = useState(`${workflow?.name ?? 'Workflow'}${inWorkflows ? ' copy' : ' recipe'}`);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [changed, setChanged] = useState(false);
  const needsName = mode === 'copy' || mode === 'recipe' || mode === 'device';
  const hint = !online ? 'Connect to your server to save there.'
    : workflow?.original && workflow.issues.length ? 'This graph needs API export before it can be saved as a ComfyUI workflow.'
    : workflow?.original && !canWriteBack ? 'This workflow’s editor file can’t be updated without risking its layout, so it can only be saved as a recipe.' : null;
  useEffect(() => {
    setChanged(false);
    if (!['update', 'update-recipe'].includes(mode) || !file || !workflow) return;
    let live = true;
    void readServerFile(studio.server, file).then(current => {
      const expected = workflow.serverRevision ?? (workflow.original ? serverFileRevision(workflow.original) : undefined);
      if (live) setChanged(!expected || serverFileRevision(current) !== expected);
    }).catch(() => undefined);
    return () => { live = false; };
  }, [mode, file, studio.server, workflow?.serverRevision, workflow?.original]);
  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (needsName && !name.trim()) return;
    if (mode === 'device') { studio.saveRecipe(name.trim()); onClose(); return; }
    setBusy(true); setProblem(null);
    try { await studio.saveToServer(mode, name); onClose(); }
    catch (cause) {
      setProblem(cause instanceof FileExistsError ? `A file named ${baseName(cause.path)} is already on the server. Choose another name.` : errorMessage(cause));
    } finally { setBusy(false); }
  };
  return <Dialog title="Save" onClose={onClose}><form className="dialog-content" onSubmit={event => void submit(event)}>
    <fieldset className="save-options"><legend className="sr-only">Where to save</legend>
      {options.map(option => <label key={option.id} className={`save-option ${mode === option.id ? 'selected' : ''}`}>
        <input type="radio" name="save-target" checked={mode === option.id} onChange={() => { setMode(option.id); setProblem(null); }} />
        <span><strong>{option.title}</strong><small>{option.note}</small></span></label>)}
    </fieldset>
    {needsName && <label>Name<input autoFocus value={name} onChange={event => { setName(event.target.value); setProblem(null); }} required /></label>}
    {['update', 'update-recipe'].includes(mode) && changed && <p className="inline-notice warning">The server version changed or could not be verified. Save a new copy to keep your edits, or reload the server version before updating.</p>}
    {hint && <p className="form-help">{hint}</p>}
    {problem && <p className="field-error" role="alert">{problem}</p>}
    <div className="actions"><Button onClick={onClose}>Cancel</Button>
      <Button type="submit" className="primary" disabled={busy || changed && ['update', 'update-recipe'].includes(mode)}><Check size={15} /> {busy ? 'Saving…' : mode === 'update' || mode === 'update-recipe' ? 'Update on server' : 'Save'}</Button></div>
  </form></Dialog>;
}

function DeleteDialog({ studio, result, onClose, onDeleted }: { studio: Studio; result: Result; onClose: () => void; onDeleted: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const others = studio.results.filter(item => item.promptId === result.promptId && item.id !== result.id).length;
  const where = result.server === DEMO_SERVER ? 'the demo' : `the ${result.asset.type === 'temp' ? 'temp' : 'output'} folder on ${studio.profile.name}`;
  const submit = async () => {
    setBusy(true); setProblem(null);
    try { await studio.deleteResult(result); onDeleted(); }
    catch (cause) { setProblem(errorMessage(cause)); }
    finally { setBusy(false); }
  };
  return <Dialog title="Delete this image?" onClose={onClose}><div className="dialog-content">
    <p><strong>{result.asset.filename}</strong> will be permanently deleted from {where}. This can’t be undone.</p>
    {others > 0 && <p className="form-help">The other {others === 1 ? 'image' : `${others} images`} from this run {others === 1 ? 'stays' : 'stay'}.</p>}
    {problem && <p className="field-error" role="alert">{problem}</p>}
    <div className="actions"><Button onClick={onClose}>Keep it</Button>
      <Button className="danger" disabled={busy} onClick={() => void submit()}><Trash2 size={14} /> {busy ? 'Deleting…' : 'Delete'}</Button></div>
  </div></Dialog>;
}

export default function App() {
  const studio = useStudio();
  useWindowChrome();
  const [modal, setModal] = useState<'palette' | 'workflow' | 'save' | 'shortcuts' | null>(null);
  const [graph, setGraph] = useState<Workflow | null>(null);
  const [detail, setDetail] = useState<Result | null>(null);
  const [deleting, setDeleting] = useState<Result | null>(null);
  const [recipeOpen, setRecipeOpen] = useState(false);
  const [shelfOpen, setShelfOpen] = useState(false);
  // Wide windows dock both panels and remember which are hidden. Narrower ones show them as drawers instead.
  const [panels, setPanels] = usePersisted('panels', { recipe: true, shelf: true });
  const recipeDrawer = useMediaQuery('(max-width: 899px)');
  const theme = studio.settings.theme ?? 'system';
  useTheme(theme);
  const systemDark = useMediaQuery('(prefers-color-scheme: dark)');
  const dark = theme === 'dark' || theme === 'system' && systemDark;
  const shelfDrawer = useMediaQuery('(max-width: 1199px)');
  const recipeVisible = recipeDrawer ? recipeOpen : panels.recipe;
  const shelfVisible = shelfDrawer ? shelfOpen : panels.shelf;
  const toggleRecipe = () => {
    if (recipeDrawer) { setRecipeOpen(value => !value); setShelfOpen(false); }
    else setPanels(current => ({ ...current, recipe: !current.recipe }));
  };
  const toggleShelf = () => {
    if (shelfDrawer) { setShelfOpen(value => !value); setRecipeOpen(false); }
    else setPanels(current => ({ ...current, shelf: !current.shelf }));
  };
  const revealRecipe = () => {
    if (recipeDrawer) { setRecipeOpen(true); setShelfOpen(false); }
    else setPanels(current => ({ ...current, recipe: true }));
  };
  // Full screen shows only the image, and follows each new result as it finishes.
  const [theater, setTheater] = useState(false);
  const enteredFullscreen = useRef(false);
  const toggleTheater = (on = !theater) => {
    setTheater(on);
    if (on) { studio.setPage('studio'); void setFullscreen(true).then(changed => { enteredFullscreen.current = changed; }); }
    else if (enteredFullscreen.current) { enteredFullscreen.current = false; void setFullscreen(false); }
  };
  useEffect(() => {
    // Leaving browser full screen with its own Escape also leaves the full screen view.
    const sync = () => { if (!document.fullscreenElement && enteredFullscreen.current) { enteredFullscreen.current = false; setTheater(false); } };
    document.addEventListener('fullscreenchange', sync);
    return () => document.removeEventListener('fullscreenchange', sync);
  }, []);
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
      const key = event.key.toLowerCase();
      if (editable(event.target) && (event.ctrlKey || event.metaKey) && !event.altKey &&
          (key === 'z' || key === 'y')) {
        event.preventDefault();
        document.execCommand(key === 'y' || event.shiftKey ? 'redo' : 'undo');
        return;
      }
      // Confirmation dialogs must not trigger generation or cancellation behind the modal.
      if (document.querySelector('dialog[open]')) return;
      const modifier = event.metaKey || event.ctrlKey;
      if (modifier && event.key.toLowerCase() === 'k') { event.preventDefault(); setModal('palette'); return; }
      if (modifier && event.key.toLowerCase() === 'o') { event.preventDefault(); setModal('workflow'); return; }
      if (modal || graph || detail || deleting) return;
      if (modifier && event.shiftKey && event.key.toLowerCase() === 'f') { event.preventDefault(); toggleTheater(); return; }
      if (event.key === 'Escape' && theater) { event.preventDefault(); toggleTheater(false); return; }
      if (event.key === 'Escape' && (recipeOpen || shelfOpen)) {
        event.preventDefault(); setRecipeOpen(false); setShelfOpen(false); return;
      }
      if (modifier && event.key === 'Enter') { event.preventDefault(); void studio.generate(event.shiftKey ? 4 : undefined); return; }
      if (modifier && event.key.toLowerCase() === 's') { event.preventDefault(); setModal('save'); return; }
      if (modifier && event.key.toLowerCase() === 'e') {
        event.preventDefault(); studio.setPage('studio'); toggleRecipe(); return;
      }
      if (modifier && event.key.toLowerCase() === 'j') {
        event.preventDefault(); studio.setPage('studio'); toggleShelf(); return;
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
  }, [studio, modal, graph, detail, deleting, recipeOpen, shelfOpen, theater, recipeDrawer, shelfDrawer]);

  return <div className={`app ${studio.settings.demo ? 'demo-workspace' : ''}`}>
    <nav className="rail" aria-label="Main navigation">
      <div className="titlebar" data-tauri-drag-region />
      <a className="monogram" href="#" title="ComfyStudio" aria-label="ComfyStudio, open Studio"
        onClick={event => { event.preventDefault(); studio.setPage('studio'); }}><BrandMark size={34} /></a>
      {NAVIGATION.map(page => <button type="button" key={page.id} className={page.id === 'settings' ? 'nav-settings' : ''}
        title={shortcut(`${page.label} (⌘${page.key})`)} aria-label={page.label}
        aria-current={studio.page === page.id ? 'page' : undefined}
        onClick={() => { studio.setPage(page.id); setRecipeOpen(false); setShelfOpen(false); }}><page.icon size={19} />
        {page.id === 'studio' && activeRuns > 0 && <span className="nav-badge">{activeRuns}</span>}
        <span className="nav-label">{page.label}</span></button>)}
    </nav>
    <div className="workspace">
    {studio.settings.demo && <div className="demo-banner" data-tauri-drag-region><Monitor size={14} /><span><strong>Demo workspace.</strong>{' '}
      <span className="demo-long">Labeled illustrations, not generations. No server requests or GPU jobs.</span>
      <span className="demo-short">Illustrations only, no GPU jobs.</span></span>
      <button type="button" onClick={() => studio.setSettings(current => ({ ...current, demo: false }))}>
        <span className="demo-long">Return to your server</span><span className="demo-short">Exit demo</span><X size={12} /></button></div>}
    <header className="toolbar" data-tauri-drag-region>
      {studio.page === 'studio' ? <>
        <IconButton className="inspector-toggle" title={shortcut(`${recipeVisible ? 'Hide' : 'Show'} generation controls (⌘E)`)} aria-expanded={recipeVisible}
          onClick={toggleRecipe}>{recipeVisible ? <PanelLeftClose size={17} /> : <PanelLeftOpen size={17} />}</IconButton>
        <button className="workflow-switch" type="button" onClick={() => setModal('workflow')} title={shortcut('Switch workflow (⌘O)')}>
          <span className="workflow-mark"><WorkflowIcon size={16} /></span>
          <span><strong>{studio.active?.name ?? 'Choose a workflow'}</strong><small>{Object.keys(studio.active?.prompt ?? {}).length} nodes, {controlCount} controls{studio.unsaved ? ', edited' : ''}</small></span>
          <ChevronDown size={14} /></button>
        <span className="toolbar-divider" />
        <IconButton className="toolbar-action" disabled={!studio.active} title="Inspect graph (read-only)" onClick={() => studio.active && setGraph(studio.active)}><Layers3 size={16} /></IconButton>
        <IconButton className={`toolbar-action ${studio.unsaved ? 'dirty' : ''}`} disabled={!studio.active}
          title={shortcut(studio.unsaved ? 'Save, unsaved changes (⌘S)' : 'Save (⌘S)')} onClick={() => setModal('save')}><Bookmark size={16} /></IconButton>
      </> : <h1 className="page-title" data-tauri-drag-region>{NAVIGATION.find(page => page.id === studio.page)?.label}</h1>}
      <div className="toolbar-right">
        <button type="button" className="command-trigger" aria-label="Search or run a command" onClick={() => setModal('palette')}><Search size={14} /><span>Search commands or workflows</span><kbd>{shortcut('⌘ K')}</kbd></button>
        <button type="button" className={`queue-chip ${activeRuns ? 'live' : ''} ${studio.page === 'studio' && !shelfVisible ? 'shown' : ''}`} title="Open queue and gallery"
          aria-label={`Open queue and gallery, ${activeRuns} run${activeRuns === 1 ? '' : 's'}`} onClick={() => {
          if (studio.page !== 'studio') { studio.setPage('studio'); if (shelfVisible) return; }
          toggleShelf();
        }}><ListOrdered size={15} /><span>Queue</span><strong>{activeRuns}</strong></button>
        <IconButton className="theme-toggle" title={dark ? 'Use light mode' : 'Use dark mode'}
          onClick={() => studio.setSettings(current => ({ ...current, theme: dark ? 'light' : 'dark' }))}>{dark ? <Sun size={16} /> : <Moon size={16} />}</IconButton>
        <button type="button" className={`host-pill ${studio.connection}`} onClick={() => studio.setPage('server')} aria-label={`${studio.settings.demo ? 'Demo workspace' : studio.profile.name}, ${studio.connection === 'connected' ? studio.settings.demo ? 'simulated' : 'connected' : studio.connection}. Open server.`}>
          <i className={`status-dot ${studio.connection}`} /><strong>{studio.settings.demo ? 'Demo workspace' : studio.profile.name}</strong>
          {gpu && studio.connection === 'connected' && !studio.settings.demo && <span className="host-gpu"><i className="mini-memory"><i style={{ width: `${gpu.vram_total ? used / gpu.vram_total * 100 : 0}%` }} /></i>{bytesLabel(used)} / {bytesLabel(gpu.vram_total)}</span>}
        </button>
        {studio.page === 'studio' && <IconButton className="shelf-toggle" title={shortcut(`${shelfVisible ? 'Hide' : 'Show'} gallery and queue (⌘J)`)}
          aria-expanded={shelfVisible} onClick={toggleShelf}>{shelfVisible ? <PanelRightClose size={17} /> : <PanelRightOpen size={17} />}</IconButton>}
      </div>
    </header>
    <div className="main-content">
      {studio.page === 'studio' && <StudioView studio={studio} onDetail={setDetail} onDelete={setDeleting} recipeOpen={recipeOpen} shelfOpen={shelfOpen}
        recipeHidden={!recipeDrawer && !panels.recipe} shelfHidden={!shelfDrawer && !panels.shelf}
        theater={theater} onTheater={toggleTheater} onRecipe={toggleRecipe} onShelf={toggleShelf} />}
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
      onClose={() => setModal(null)} onSave={() => setModal('save')} onShortcuts={() => setModal('shortcuts')} onRevealControl={revealRecipe} onTheater={() => toggleTheater(true)} /> : null}
    {modal === 'save' && <SaveDialog studio={studio} onClose={() => setModal(null)} />}
    {modal === 'shortcuts' && <Dialog title="Keyboard shortcuts" onClose={() => setModal(null)}><div className="dialog-content">
      <p>Use Ctrl on Linux or Windows, and ⌘ on macOS. Escape first leaves a text field; a second press stops a running job.</p>
      <div className="shortcut-grid">{[
        ['Generate', '⌘ Enter'], ['Generate four runs', '⌘ Shift Enter'], ['Commands', '⌘ K'], ['Switch workflow', '⌘ O'],
        ['Save workflow or recipe', '⌘ S'], ['Studio / Workflows / Gallery / Server', '⌘ 1–4'], ['Generation controls', '⌘ E'], ['Gallery and queue', '⌘ J'],
        ['Full screen image', '⌘ Shift F'],
        ['Favorite result', 'F'], ['Recall recipe', 'R'], ['Previous / next result', '← / →'],
      ].map(([label, key]) => <div key={label}><span>{label}</span><kbd>{shortcut(key)}</kbd></div>)}</div>
      <div className="actions"><Button onClick={() => { setModal(null); fileRef.current?.click(); }}><ArrowDownToLine size={14} /> Import a workflow</Button>
        <Button className="primary" onClick={() => setModal(null)}>Got it</Button></div></div></Dialog>}
    {graph && <GraphView studio={studio} workflow={graph} onClose={() => setGraph(null)} />}
    {detail && <ResultDetail studio={studio} result={detail} onClose={() => setDetail(null)} onChange={setDetail} onGraph={setGraph} onDelete={setDeleting} />}
    {deleting && <DeleteDialog studio={studio} result={deleting} onClose={() => setDeleting(null)} onDeleted={() => {
      if (detail?.id === deleting.id) setDetail(null);
      setDeleting(null);
    }} />}
    {studio.serviceConfirm && <Dialog title={studio.serviceConfirm === 'stop' ? 'Stop ComfyUI?' : 'Restart ComfyUI?'} onClose={() => studio.setServiceConfirm(null)}>
      <div className="dialog-content"><p>{activeRuns} run{activeRuns === 1 ? ' is' : 's are'} in the queue on {studio.profile.name}. {studio.serviceConfirm === 'stop' ? 'Stopping' : 'Restarting'} ComfyUI cancels {activeRuns === 1 ? 'it' : 'them'}.</p>
        <div className="actions"><Button onClick={() => studio.setServiceConfirm(null)}>Keep running</Button>
          <Button className="primary" onClick={() => { const action = studio.serviceConfirm!; studio.setServiceConfirm(null); void studio.controlService(action); }}>
            {studio.serviceConfirm === 'stop' ? 'Stop ComfyUI' : 'Restart ComfyUI'}</Button></div></div></Dialog>}
    {(studio.error || studio.workflowStorageWarning) && <section className="error-notice" role="alert"><header><strong>Something needs your attention</strong>
      {studio.error && <IconButton title="Dismiss error" onClick={studio.clearError}><X size={16} /></IconButton>}</header>
      {studio.workflowStorageWarning && <p>{studio.workflowStorageWarning}</p>}
      {studio.error && <p>{studio.error}</p>}{Object.keys(studio.nodeErrors).length > 0 && <Button onClick={() => { if (studio.active) setGraph(studio.active); studio.clearError(); }}>Inspect graph</Button>}</section>}
    {studio.notice && <div className="toast" role="status"><Check size={16} />{studio.notice}</div>}
  </div>;
}
