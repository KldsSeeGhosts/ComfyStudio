import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDownToLine, Bookmark, Check, ChevronDown, ChevronRight, Layers3,
  Moon, PanelLeft, PanelRight, Search, Sun, Trash2, X,
} from 'lucide-react';
import { Button, Dialog, IconButton, shortcut, useMediaQuery } from './components';
import { StudioView } from './StudioView';
import { GalleryView, WorkflowsView } from './LibraryViews';
import { GraphView, ResultDetail } from './DetailViews';
import { ServerView, SettingsView } from './ServerViews';
import { ActivityCapsule, activeRunCount, NAVIGATION, Sidebar } from './Shell';
import { usePersisted, useStudio, type Studio } from './useStudio';
import { setFullscreen, useTheme, useWindowChrome } from './chrome';
import { controlsFor, errorMessage, patchEditorGraph } from './workflows';
import { baseName, FileExistsError, readServerFile, RECIPE_DIR, serverFileRevision, WORKFLOW_DIR } from './serverFiles';
import { exportJson } from './client';
import { DEMO_SERVER, demoPrompt } from './demo';
import type { Result, Workflow } from './types';

const editable = (target: EventTarget | null) =>
  target instanceof HTMLElement && (['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName) || target.isContentEditable);

function Palette({ studio, onClose, onSave, onShortcuts, onSettings, onRevealControl, onTheater, initial = '' }: { studio: Studio; onClose: () => void; onSave: () => void; onShortcuts: () => void; onSettings: () => void; onRevealControl: () => void; onTheater: () => void; initial?: string }) {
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
    { label: 'Open Settings', group: 'Navigation', key: '⌘ ,', run: onSettings },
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
    <div className="palette-search"><Search size={19} /><input autoFocus data-autofocus aria-label="Search commands and workflows" value={search}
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
    {needsName && <label>Name<input autoFocus data-autofocus value={name} onChange={event => { setName(event.target.value); setProblem(null); }} required /></label>}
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
  const [settingsOpen, setSettingsOpen] = useState(false);
  // Wide windows dock the sidebar and inspector and remember which are hidden. Narrower ones show them as overlays instead.
  const [layout, setLayout] = usePersisted('layout', { sidebar: true, inspector: true, filmstrip: true });
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const sidebarDrawer = useMediaQuery('(max-width: 859px)');
  const inspectorDrawer = useMediaQuery('(max-width: 1099px)');
  const theme = studio.settings.theme ?? 'system';
  useTheme(theme);
  const systemDark = useMediaQuery('(prefers-color-scheme: dark)');
  const dark = theme === 'dark' || theme === 'system' && systemDark;
  const sidebarVisible = sidebarDrawer ? sidebarOpen : layout.sidebar;
  const inspectorVisible = inspectorDrawer ? inspectorOpen : layout.inspector;
  const toggleSidebar = () => {
    if (sidebarDrawer) { setSidebarOpen(value => !value); setInspectorOpen(false); }
    else setLayout(current => ({ ...current, sidebar: !current.sidebar }));
  };
  const toggleInspector = () => {
    if (inspectorDrawer) { setInspectorOpen(value => !value); setSidebarOpen(false); }
    else setLayout(current => ({ ...current, inspector: !current.inspector }));
  };
  const revealInspector = () => {
    if (inspectorDrawer) { setInspectorOpen(true); setSidebarOpen(false); }
    else setLayout(current => ({ ...current, inspector: true }));
  };
  const toggleFilmstrip = () => setLayout(current => ({ ...current, filmstrip: !current.filmstrip }));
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
  const activeRuns = activeRunCount(studio);
  const controlCount = controlsFor(studio.active?.prompt ?? {}, studio.definitions).length;
  const closeOverlays = () => { setSidebarOpen(false); setInspectorOpen(false); };
  const openSettings = () => { closeOverlays(); setSettingsOpen(true); };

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
      if (modifier && event.key === ',') { event.preventDefault(); openSettings(); return; }
      if (modal || graph || detail || deleting || settingsOpen) return;
      if (modifier && event.shiftKey && event.key.toLowerCase() === 'f') { event.preventDefault(); toggleTheater(); return; }
      if (event.key === 'Escape' && theater) { event.preventDefault(); toggleTheater(false); return; }
      if (event.key === 'Escape' && (sidebarOpen || inspectorOpen)) { event.preventDefault(); closeOverlays(); return; }
      if (modifier && event.key === 'Enter') { event.preventDefault(); void studio.generate(event.shiftKey ? 4 : undefined); return; }
      if (modifier && event.key.toLowerCase() === 's' && event.altKey) { event.preventDefault(); toggleSidebar(); return; }
      if (modifier && event.key.toLowerCase() === 's') { event.preventDefault(); setModal('save'); return; }
      if (modifier && event.key.toLowerCase() === 'e') { event.preventDefault(); studio.setPage('studio'); toggleInspector(); return; }
      if (modifier && event.key.toLowerCase() === 'j') { event.preventDefault(); studio.setPage('studio'); toggleFilmstrip(); return; }
      const nav = NAVIGATION.find(page => page.key === event.key);
      if (modifier && !event.altKey && nav) { event.preventDefault(); studio.setPage(nav.id); closeOverlays(); return; }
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
  }, [studio, modal, graph, detail, deleting, settingsOpen, sidebarOpen, inspectorOpen, theater, sidebarDrawer, inspectorDrawer]);

  const pageLabel = NAVIGATION.find(page => page.id === studio.page)?.label;
  return <div className={`app ${studio.settings.demo ? 'demo-workspace' : ''} ${sidebarVisible ? '' : 'sidebar-hidden'} ${sidebarOpen ? 'sidebar-open' : ''}`}>
    <Sidebar studio={studio} onNavigate={() => setSidebarOpen(false)} onSettings={openSettings} />
    {sidebarOpen && <button type="button" tabIndex={-1} className="sidebar-scrim" aria-label="Close sidebar" onClick={() => setSidebarOpen(false)} />}
    <div className="workspace">
    <header className="toolbar" data-tauri-drag-region>
      <div className="toolbar-leading" data-tauri-drag-region>
        <IconButton className="sidebar-toggle" title={shortcut(`${sidebarVisible ? 'Hide' : 'Show'} sidebar (⌘⌥S)`)} aria-expanded={sidebarVisible}
          onClick={toggleSidebar}><PanelLeft size={17} strokeWidth={1.75} /></IconButton>
        {studio.page === 'studio' ? <button className="window-title workflow-switch" type="button" onClick={() => setModal('workflow')} title={shortcut('Switch workflow (⌘O)')}>
          <span className="window-title-line"><strong>{studio.active?.name ?? 'Choose a workflow'}</strong><ChevronDown size={13} /></span>
          <small>{Object.keys(studio.active?.prompt ?? {}).length} nodes, {controlCount} controls{studio.unsaved ? ', edited' : ''}</small></button>
          : <h1 className="window-title" data-tauri-drag-region>{pageLabel}</h1>}
      </div>
      <ActivityCapsule studio={studio} />
      <div className="toolbar-trailing" data-tauri-drag-region>
        {studio.page === 'studio' && <>
          <IconButton className="toolbar-action" disabled={!studio.active} title="Inspect graph (read-only)" onClick={() => studio.active && setGraph(studio.active)}><Layers3 size={16} strokeWidth={1.75} /></IconButton>
          <IconButton className={`toolbar-action ${studio.unsaved ? 'dirty' : ''}`} disabled={!studio.active}
            title={shortcut(studio.unsaved ? 'Save, unsaved changes (⌘S)' : 'Save (⌘S)')} onClick={() => setModal('save')}><Bookmark size={16} strokeWidth={1.75} /></IconButton>
        </>}
        <button type="button" className="command-trigger" aria-label="Search or run a command" onClick={() => setModal('palette')}>
          <Search size={13} /><span>Search</span><kbd>{shortcut('⌘ K')}</kbd></button>
        <IconButton className="theme-toggle" title={dark ? 'Use light appearance' : 'Use dark appearance'}
          onClick={() => studio.setSettings(current => ({ ...current, theme: dark ? 'light' : 'dark' }))}>{dark ? <Sun size={16} strokeWidth={1.75} /> : <Moon size={16} strokeWidth={1.75} />}</IconButton>
        {studio.page === 'studio' && <IconButton className="inspector-toggle" title={shortcut(`${inspectorVisible ? 'Hide' : 'Show'} generation controls (⌘E)`)}
          aria-expanded={inspectorVisible} onClick={toggleInspector}><PanelRight size={17} strokeWidth={1.75} /></IconButton>}
      </div>
    </header>
    <div className="main-content">
      {studio.page === 'studio' && <StudioView studio={studio} onDetail={setDetail} onDelete={setDeleting}
        inspectorOpen={inspectorDrawer && inspectorOpen} inspectorHidden={!inspectorDrawer && !layout.inspector} filmstrip={layout.filmstrip}
        theater={theater} onTheater={toggleTheater} onInspector={toggleInspector} />}
      {studio.page === 'workflows' && <WorkflowsView studio={studio} onGraph={setGraph} />}
      {studio.page === 'gallery' && <GalleryView studio={studio} onDetail={setDetail} />}
      {studio.page === 'server' && <ServerView studio={studio} />}
    </div>
    </div>
    <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={event => {
      const file = event.target.files?.[0]; if (file) void studio.importFile(file); event.target.value = '';
    }} />
    {modal === 'palette' || modal === 'workflow' ? <Palette studio={studio} initial={modal === 'workflow' ? 'Workflows' : ''}
      onClose={() => setModal(null)} onSave={() => setModal('save')} onShortcuts={() => setModal('shortcuts')} onSettings={openSettings} onRevealControl={revealInspector} onTheater={() => toggleTheater(true)} /> : null}
    {settingsOpen && <Dialog title="Settings" className="settings-dialog" onClose={() => setSettingsOpen(false)}><SettingsView studio={studio} onNavigate={() => setSettingsOpen(false)} /></Dialog>}
    {modal === 'save' && <SaveDialog studio={studio} onClose={() => setModal(null)} />}
    {modal === 'shortcuts' && <Dialog title="Keyboard shortcuts" onClose={() => setModal(null)}><div className="dialog-content">
      <p>Use Ctrl on Linux or Windows, and ⌘ on macOS. Escape first leaves a text field; a second press stops a running job.</p>
      <div className="shortcut-grid">{[
        ['Generate', '⌘ Enter'], ['Generate four runs', '⌘ Shift Enter'], ['Commands', '⌘ K'], ['Switch workflow', '⌘ O'],
        ['Save workflow or recipe', '⌘ S'], ['Studio / Gallery / Workflows / Server', '⌘ 1–4'], ['Settings', '⌘ ,'],
        ['Generation controls', '⌘ E'], ['Jump to a control group', '⌘ Alt 1–7'], ['Results strip', '⌘ J'], ['Sidebar', '⌘ Alt S'],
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
