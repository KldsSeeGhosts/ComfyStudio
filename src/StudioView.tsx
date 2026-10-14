import { useEffect, useRef, useState, type CSSProperties } from 'react';
import {
  ArrowDownToLine, Check, ChevronDown, Columns2, Expand, Eye, EyeOff, ImageIcon, Maximize2, Minimize2, Repeat, RotateCcw,
  SlidersHorizontal, Square, Star, Trash2, WifiOff, Workflow as WorkflowIcon, X,
} from 'lucide-react';
import { Button, ControlInput, IconButton, Media, shortcut, SparkMark } from './components';
import { applyOutputMode, controlsFor, outputKind, promptText } from './workflows';
import { DEMO_SERVER } from './demo';
import { usePersisted, type Studio } from './useStudio';
import type { Control, Json, OutputMode, Result } from './types';

export function ResultTile({ result, studio, onClick, selected = false }: {
  result: Result; studio: Studio; onClick: () => void; selected?: boolean;
}) {
  return <button type="button" className={`result-tile ${selected ? 'selected' : ''}`} onClick={onClick}
    draggable onDragStart={event => event.dataTransfer.setData('application/x-comfy-result', result.id)}
    aria-label={`View ${result.title}`} aria-current={selected ? 'true' : undefined} title={result.title}>
    <Media result={result} cacheMb={studio.settings.cacheMb} thumbnail />
    {studio.favorites.includes(result.id) && <span className="tile-star"><Star size={11} fill="currentColor" /></span>}
    {result.media !== 'image' ? <span className="media-tag">{result.media}</span>
      : result.asset.type === 'temp' && <span className="media-tag" title="Temporary preview, cleared when ComfyUI restarts">Temp</span>}
    <span className="tile-caption">{result.workflow}</span>
  </button>;
}

export function QueuePanel({ studio }: { studio: Studio }) {
  const rows = [
    ...studio.queue.queue_running.map(item => ({ item, running: true })),
    ...studio.queue.queue_pending.map(item => ({ item, running: false })),
  ];
  const percent = studio.progress.max ? Math.min(100, Math.round(studio.progress.value / studio.progress.max * 100)) : 0;
  return <section className="queue-section" aria-label="Run queue"><header><h2>Queue</h2>
    <span>{rows.length ? `${rows.length} run${rows.length > 1 ? 's' : ''}` : <><Check size={13} /> Clear</>}</span></header>
    {rows.length > 0 && <div className="queue-list">{rows.map(({ item, running }, index) =>
      <div className="queue-row" key={item[1]}>
        <div className={`queue-number ${running ? 'live' : ''}`}>{running ? `${percent}%` : index + 1}</div>
        <div><p title={promptText(item[2])}>{promptText(item[2]) || 'Untitled run'}</p>
          <small>{running ? 'Running' : 'Waiting'}{studio.settings.demo ? ' (simulated)' : ''}</small></div>
        <IconButton title={running ? 'Stop this run' : 'Remove pending run'}
          onClick={() => void studio.cancelRun(item[1], running)}><X size={14} /></IconButton>
      </div>)}</div>}
    {studio.lostRuns.map(run => <div className="lost-run" key={run.id}><strong>Run no longer on server</strong>
      <p>{run.workflow}. The server may have restarted.</p><div className="actions">
        <button type="button" onClick={() => studio.recallLostRun(run)}>Recall recipe</button>
        <button type="button" onClick={() => studio.dismissLostRun(run.id)}>Dismiss</button>
      </div></div>)}
  </section>;
}

const isModel = (control: Control) => control.group === 'Sampling' && /(ckpt|unet|clip|vae|lora|model)_name/.test(control.key);
const runLabel = (studio: Studio) => studio.submitting ? 'Queuing…' : studio.settings.demo ? 'Simulate run' : 'Generate';

/** Generate, which becomes Stop while a run is going. Stop also clears this session's waiting runs and turns Auto off. */
function RunButton({ studio, className = '', size = 16, detail = false }: { studio: Studio; className?: string; size?: number; detail?: boolean }) {
  const { progress } = studio;
  if (progress.state === 'running') {
    const percent = progress.max ? Math.min(100, Math.round(progress.value / progress.max * 100)) : 0;
    const waiting = studio.queue.queue_pending.filter(item => studio.sessionIds.includes(item[1])).length;
    return <Button className={`generate is-running ${className}`} style={{ '--run': `${percent}%` } as CSSProperties}
      title={waiting ? `Stop this run and clear ${waiting} waiting` : 'Stop this run'} onClick={() => void studio.stopRuns()}>
      <Square size={size - 4} fill="currentColor" />{detail ? <span className="generate-lines"><strong>Stop</strong>
        <small>{waiting ? `Also clears ${waiting} waiting` : `Step ${progress.value} of ${progress.max || '…'}`}</small></span> : 'Stop'}</Button>;
  }
  return <Button className={`generate ${className}`} disabled={cannotGenerate(studio)} title={`Generate (${shortcut('⌘ ↵')})`}
    onClick={() => void studio.generate()}><SparkMark size={size} />{detail ? <span className="generate-lines"><strong>{runLabel(studio)}</strong>
      {studio.auto && <small>Auto repeats this</small>}</span> : runLabel(studio)}</Button>;
}
const OUTPUT_MODES: { mode: OutputMode; label: string }[] = [
  { mode: 'workflow', label: 'As the workflow says' },
  { mode: 'save', label: 'Always save' },
  { mode: 'preview', label: 'Preview only' },
];
const OUTPUT_NOTES = {
  saved: 'Images are saved on your server', temporary: 'Preview only, not saved',
  mixed: 'Saves some images, previews others', unknown: 'Runs on your server',
};
type RecipeTab = 'prompt' | 'model' | 'sampling';
const RECIPE_TABS: { id: RecipeTab; label: string }[] = [
  { id: 'prompt', label: 'Prompt' }, { id: 'model', label: 'Model' }, { id: 'sampling', label: 'Sampling' },
];
const fileStem = (value: Json) => String(value ?? '').split(/[\\/]/).pop()!.replace(/\.(safetensors|ckpt|pt|pth|bin|gguf)$/i, '');
const SAMPLING_ORDER = [/^sampler_name$/, /^scheduler$/, /^steps$/, /^(cfg|guidance)$/, /denoise|strength/, /seed/];
const LORA_TAG = /<lora:([^:>]+)(?::([-\d.]+))?[^>]*>/gi;
const cannotGenerate = (studio: Studio) =>
  studio.connection !== 'connected' || studio.submitting || !studio.active || studio.problems.length > 0;
const AUTO_TITLE = 'Auto: queue the recipe again each time the queue empties';

function AutoToggle({ studio }: { studio: Studio }) {
  return <button type="button" className="auto-toggle" aria-pressed={studio.auto} title={AUTO_TITLE}
    disabled={!studio.auto && cannotGenerate(studio)} onClick={() => studio.setAuto(!studio.auto)}>
    <Repeat size={15} /><span>Auto</span></button>;
}
function LiveToggle({ studio }: { studio: Studio }) {
  const title = studio.livePreview ? 'Live preview is on: watch each image develop' : 'Live preview is off: keep the last image in view while the next one generates';
  return <IconButton className="live-toggle" title={title} aria-pressed={studio.livePreview}
    onClick={() => studio.setLivePreview(!studio.livePreview)}>{studio.livePreview ? <Eye size={15} /> : <EyeOff size={15} />}</IconButton>;
}
function RunCount({ studio, label }: { studio: Studio; label: string }) {
  return <select className="run-count" aria-label={label} title="Runs per press" value={studio.count}
    onChange={event => studio.setCount(Number(event.target.value))}>
    {[1, 2, 4, 8, 16].map(value => <option key={value} value={value}>×{value}</option>)}</select>;
}

/** A LoRA loader as one card: its file, a switch that leaves it out of runs, and its strengths. */
function LoraCard({ control, strengths, studio }: { control: Control; strengths: Control[]; studio: Studio }) {
  const off = Boolean(studio.active?.bypassed?.includes(control.nodeId));
  const known = control.options?.some(option => JSON.stringify(option) === JSON.stringify(control.value));
  return <div className={`lora-card ${off ? 'off' : ''}`} data-control={control.id}>
    <div className="lora-head">
      <select aria-label="LoRA file" title={String(control.value)} value={JSON.stringify(control.value)}
        aria-invalid={Boolean(studio.nodeErrors[control.nodeId]) && !off}
        onChange={event => studio.changeInput(control.nodeId, control.key, JSON.parse(event.target.value))}>
        {!known && <option value={JSON.stringify(control.value)}>{String(control.value || 'Choose a LoRA')}</option>}
        {control.options?.map(option => <option key={JSON.stringify(option)} value={JSON.stringify(option)}>{fileStem(option)}</option>)}
      </select>
      <button type="button" className="switch" role="switch" aria-checked={!off} aria-label={`Use ${fileStem(control.value)}`}
        title={off ? 'Off: left out of runs' : 'On'} onClick={() => studio.setBypassed(control.nodeId, !off)}><span /></button>
    </div>
    {strengths.length > 0 && <fieldset className="lora-strengths" disabled={off}>
      {strengths.map(strength => <ControlInput key={strength.id} studio={studio} control={{
        // Loaders accept ±100, but useful strengths sit near 1, so the slider covers ±2 and the field takes the rest.
        ...strength, min: Math.max(strength.min ?? -2, -2), max: Math.min(strength.max ?? 2, 2), step: 0.05, label: strengths.length === 1 ? 'Strength' : strength.key === 'strength_clip' ? 'Text' : strength.key === 'strength_model' ? 'Model' : strength.label,
      }} />)}
    </fieldset>}
  </div>;
}

function Recipe({ studio, onClose }: { studio: Studio; onClose: () => void }) {
  const controls = controlsFor(studio.active?.prompt ?? {}, studio.definitions);
  const grouped = (group: Control['group']) => controls.filter(control => control.group === group);
  const loras = controls.filter(control => control.key === 'lora_name');
  const loraNodes = new Set(loras.map(control => control.nodeId));
  const models = controls.filter(control => isModel(control) && !loraNodes.has(control.nodeId));
  const bypassed = new Set(studio.active?.bypassed ?? []);
  // Sampler settings read in the order people tune them; the seed sits last with its run behavior.
  const order = (control: Control) => { const index = SAMPLING_ORDER.findIndex(pattern => pattern.test(control.key)); return index < 0 ? SAMPLING_ORDER.length - 1.5 : index; };
  const sampling = grouped('Sampling').filter(control => !isModel(control) && !loraNodes.has(control.nodeId) && !bypassed.has(control.nodeId))
    .sort((a, b) => order(a) - order(b));
  const pinned = controls.filter(control => control.group === 'Other' && studio.active?.pinned.includes(control.id));
  const prompts = grouped('Prompt');
  const references = grouped('Reference images');
  const width = controls.find(control => control.key === 'width');
  const height = controls.find(control => control.key === 'height');
  const find = (pattern: RegExp) => sampling.find(control => pattern.test(control.key));
  const steps = find(/^steps$/);
  const sampler = find(/^sampler_name$/);
  const cfg = find(/^(cfg|guidance)$/);
  const tabOf = (control: Control): RecipeTab => control.group === 'Prompt' || control.group === 'Reference images' ? 'prompt'
    : isModel(control) || loraNodes.has(control.nodeId) ? 'model' : 'sampling';
  const changes = studio.lastRecipe ? controls.filter(control =>
    JSON.stringify(studio.lastRecipe?.[control.nodeId]?.inputs[control.key]) !== JSON.stringify(control.value)) : [];
  const [showChanges, setShowChanges] = useState(false);
  const [stored, setTab] = usePersisted<RecipeTab>('recipe-tab', 'prompt');
  const tabs = RECIPE_TABS.filter(({ id }) => id !== 'model' || models.length + loras.length > 0);
  const tab = tabs.some(({ id }) => id === stored) ? stored : 'prompt';
  const bodyRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<Partial<Record<RecipeTab, HTMLButtonElement | null>>>({});
  const outputMode = studio.settings.outputMode ?? 'workflow';
  const outputNote = OUTPUT_NOTES[outputKind(applyOutputMode(studio.active?.prompt ?? {}, outputMode, studio.active?.name))];
  const positive = prompts.find(control => control.label === 'Prompt') ?? prompts[0];
  const promptLoras = [...String(positive?.value ?? '').matchAll(LORA_TAG)].map(match => ({ name: fileStem(match[1]), weight: match[2] }));
  const activeLoras = loras.filter(control => !bypassed.has(control.nodeId)).length;

  // Opens the tab that holds a control and puts the cursor in it.
  const reveal = (control?: Control) => {
    if (!control) return;
    setTab(tabOf(control));
    requestAnimationFrame(() => bodyRef.current?.querySelector<HTMLElement>(
      `[data-control="${CSS.escape(control.id)}"] :is(input:not([type=range]), select, textarea)`)?.focus());
  };
  const choose = (id: RecipeTab) => { setTab(id); bodyRef.current?.scrollTo({ top: 0 }); };
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      const index = Number(event.code.replace('Digit', '')) - 1;
      if (!(event.metaKey || event.ctrlKey) || !event.altKey || !tabs[index] || document.querySelector('dialog[open]')) return;
      event.preventDefault(); choose(tabs[index].id);
    };
    window.addEventListener('keydown', keys);
    return () => window.removeEventListener('keydown', keys);
  });
  const aspect = (ratio: number) => {
    if (!width || !height) return;
    const area = Number(width.value) * Number(height.value);
    studio.changeInput(width.nodeId, width.key, Math.max(64, Math.round(Math.sqrt(area * ratio) / 64) * 64));
    studio.changeInput(height.nodeId, height.key, Math.max(64, Math.round(Math.sqrt(area / ratio) / 64) * 64));
  };
  const summary = [
    models[0] && { control: models[0], text: fileStem(models[0].value) + (activeLoras ? ` with ${activeLoras} LoRA${activeLoras > 1 ? 's' : ''}` : '') },
    width && height && { control: width, text: `${width.value} × ${height.value}` },
    sampler && { control: sampler, text: `${sampler.value}${steps ? `, ${steps.value} steps` : ''}` },
    !sampler && steps && { control: steps, text: `${steps.value} steps` },
    cfg && { control: cfg, text: `${cfg.key === 'cfg' ? 'CFG' : 'Guidance'} ${cfg.value}` },
  ].filter(Boolean) as { control: Control; text: string }[];

  return <aside className="recipe" aria-label="Generation controls">
    <header className="inspector-head"><h2>Generation controls</h2>
      <IconButton title="Close generation controls" onClick={onClose}><X size={17} /></IconButton></header>
    <div className="recipe-tabs" role="tablist" aria-label="Generation controls" onKeyDown={event => {
      const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
      if (!step) return;
      const next = tabs[(tabs.findIndex(({ id }) => id === tab) + step + tabs.length) % tabs.length].id;
      choose(next); tabRefs.current[next]?.focus();
    }}>{tabs.map(({ id, label }, index) => {
      // A seed that moves on by itself each run is not an edit worth flagging.
      const edited = changes.some(control => tabOf(control) === id && (studio.seedMode === 'fixed' || !/seed/.test(control.key)));
      return <button key={id} ref={element => { tabRefs.current[id] = element; }} type="button" role="tab" id={`recipe-tab-${id}`}
        aria-selected={tab === id} aria-controls="recipe-panel" tabIndex={tab === id ? 0 : -1} onClick={() => choose(id)}
        title={shortcut(`${label} (⌘⌥${index + 1})${edited ? ', changed since the last run' : ''}`)}>
        {label}{edited && <i className="tab-edited" aria-label="changed since the last run" />}</button>;
    })}</div>
    <div className={`recipe-body tab-${tab}`} id="recipe-panel" role="tabpanel" aria-labelledby={`recipe-tab-${tab}`} ref={bodyRef} onPaste={event => {
      const image = references[0];
      const file = Array.from(event.clipboardData.files).find(file => file.type.startsWith('image/'));
      if (file && image) { event.preventDefault(); void studio.uploadReference(file, image.nodeId); }
    }}>
      {tab === 'prompt' && <>
        {prompts.length > 0 ? <section className="control-group prompt-group">
          {prompts.map(control => <div key={control.id} className="prompt-slot">
            <ControlInput control={control} studio={studio} />
            {control === positive && promptLoras.length > 0 && <div className="prompt-loras" title="LoRA tags written in the prompt">
              {promptLoras.map((lora, index) => <span key={index}>{lora.name}{lora.weight && <em>{lora.weight}</em>}</span>)}</div>}
          </div>)}
        </section> : <p className="tab-empty">This workflow has no text prompt. Its inputs are under Sampling.</p>}
        {references.length > 0 && <section className="control-group"><header><h3>Reference images</h3></header>
          {references.map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
        </section>}
      </>}
      {tab === 'model' && <>
        {models.length > 0 && <section className="control-group model-group"><header><h3>Model</h3></header>
          {models.map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
        </section>}
        {loras.length > 0 && <section className="control-group lora-group"><header><h3>LoRAs</h3>
          <small>{activeLoras} of {loras.length} on</small></header>
          {loras.map(control => <LoraCard key={control.id} control={control} studio={studio}
            strengths={controls.filter(item => item.nodeId === control.nodeId && item.kind === 'number')} />)}
        </section>}
      </>}
      {tab === 'sampling' && <>
        {grouped('Image').length > 0 && <section className="control-group"><header>
          <h3>Size</h3>{width && height && <small>{String(width.value)} × {String(height.value)}</small>}</header>
          {width && height && <>
            <div className="aspect-options" role="group" aria-label="Image aspect ratio">{[
              ['1:1', 1, 10, 10], ['4:3', 4 / 3, 12, 9], ['3:4', 3 / 4, 9, 12],
              ['2:3', 2 / 3, 8, 12], ['16:9', 16 / 9, 14, 8], ['9:16', 9 / 16, 8, 14],
            ].map(([label, ratio, w, h]) => <button key={label} type="button" onClick={() => aspect(Number(ratio))}
              aria-pressed={Math.abs(Number(width.value) / Number(height.value) - Number(ratio)) < .04}>
              <i aria-hidden="true" style={{ width: Number(w), height: Number(h) }} /><span>{label}</span></button>)}</div>
            <div className="dimension-pair">
              <ControlInput control={width} studio={studio} dimension />
              <ControlInput control={height} studio={studio} dimension />
            </div>
          </>}
          {grouped('Image').filter(control => !(width && height) || control.id !== width.id && control.id !== height.id)
            .map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
        </section>}
        {sampling.length > 0 && <section className="control-group"><header><h3>Sampler</h3></header>
          {sampling.map(control => <div key={control.id}>
            <ControlInput control={control} studio={studio} />
            {/^(seed|noise_seed)$/.test(control.key) && <div className="seed-modes" role="group" aria-label="Seed behavior">
              {(['random', 'fixed', 'increment'] as const).map(mode => <button type="button" key={mode} aria-pressed={studio.seedMode === mode}
                onClick={() => studio.setSeedMode(mode)}>{mode === 'increment' ? '+1 each run' : mode === 'random' ? 'Random' : 'Fixed'}</button>)}
            </div>}
          </div>)}
        </section>}
        {pinned.length > 0 && <section className="control-group"><header><h3>Pinned controls</h3></header>
          {pinned.map(control => <ControlInput control={control} key={control.id} studio={studio} compact pinnable />)}</section>}
        <details className="control-group all-inputs"><summary><h3>All inputs by node</h3><small>{controls.length}</small><ChevronDown size={14} /></summary>
          {Object.entries(studio.active?.prompt ?? {}).map(([id, node]) => <details className="node-inputs" key={id}>
            <summary><span>{node._meta?.title ?? node.class_type}</span><small>#{id}</small></summary>
            {controls.filter(control => control.nodeId === id).map(control => <ControlInput control={control} key={control.id} studio={studio} compact pinnable />)}
          </details>)}
        </details>
      </>}
      {studio.problems.length > 0 && <button type="button" className="recipe-warning" onClick={() => studio.setPage('workflows')}>
        {studio.problems.length} thing{studio.problems.length === 1 ? '' : 's'} to review before running</button>}
    </div>
    <footer className="generate-dock">
      {summary.length > 0 && <p className="recipe-line" aria-label="Recipe summary">{summary.map(({ control, text }, index) =>
        <span key={control.id}>{index > 0 && ', '}<button type="button" title={`Edit ${control.label.toLowerCase()}`}
          onClick={() => reveal(control)}>{text}</button></span>)}</p>}
      <div className="generate-row">
        <RunButton studio={studio} size={18} detail />
        <RunCount studio={studio} label="Number of runs" /><AutoToggle studio={studio} />
      </div>
      <div className="dock-note">
        {studio.connection !== 'connected' ? <span>Recipe stays editable while offline</span>
          : studio.settings.demo ? <span>Simulated, no GPU job</span>
          : <label className="output-pick" title={outputNote}><span>Images</span>
            <select value={outputMode} onChange={event => studio.setSettings(current => ({ ...current, outputMode: event.target.value as OutputMode }))}>
              {OUTPUT_MODES.map(({ mode, label }) => <option key={mode} value={mode}>{label}</option>)}</select>
            {outputMode === 'workflow' && <span className="output-note">{outputNote.replace(/^Images are /, '')}</span>}</label>}
        {changes.length > 0 && <button type="button" onClick={() => setShowChanges(!showChanges)} aria-expanded={showChanges}>{changes.length} changed</button>}</div>
      {showChanges && <div className="changes">{changes.map(control => <p key={control.id}>
        <button type="button" onClick={() => reveal(control)}>{control.label}</button>: {String(studio.lastRecipe?.[control.nodeId]?.inputs[control.key])} → {String(control.value)}</p>)}</div>}
    </footer>
  </aside>;
}

function StatusBar({ studio }: { studio: Studio }) {
  const { progress } = studio;
  const running = progress.state === 'running';
  const offline = studio.connection !== 'connected';
  const percent = progress.max ? Math.min(100, Math.round(progress.value / progress.max * 100)) : 0;
  const current = studio.queue.queue_running[0]?.[2][progress.nodeId ?? ''] ?? studio.active?.prompt[progress.nodeId ?? ''];
  const text = offline ? studio.connection === 'connecting' ? 'Connecting' : 'Not connected' : running ? studio.livePreview ? 'Developing' : 'Generating'
    : progress.state === 'done' ? 'Run complete' : progress.state === 'error' ? 'Run failed'
    : progress.state === 'interrupted' ? 'Run stopped' : progress.state === 'lost' ? 'Run no longer on server' : 'Ready';
  const detail = running ? `Step ${progress.value} of ${progress.max || '…'}, ${percent}%` : offline ? ''
    : progress.duration ? `${progress.duration.toFixed(1)}s ${studio.settings.demo ? 'simulated' : 'on the server'}`
    : studio.livePreview ? 'Preview frames appear as the image develops' : 'Live preview is off';
  return <footer className={`status-bar state-${progress.state}`} aria-label="Generation status">
    <div className="status-summary" role="status" aria-live="polite">
      <strong><span className={`status-dot ${offline ? 'offline' : running ? 'live' : progress.state === 'error' ? 'offline' : 'connected'}`} />{text}</strong>
      <span className="status-detail">{detail}</span>
    </div>
    {running && <div className="progress-track" role="progressbar" aria-label="Run progress" aria-valuemin={0} aria-valuemax={100}
      aria-valuenow={percent}><span style={{ width: `${percent}%` }} /></div>}
    <span className="status-node">{current && running ? `${current._meta?.title ?? current.class_type} #${progress.nodeId}` :
      studio.settings.demo ? 'Demo, no GPU used' : ''}</span>
    {running && <Button className="stop-button" onClick={() => {
      const id = studio.queue.queue_running[0]?.[1] ?? progress.promptId;
      if (id) void studio.cancelRun(id, true);
    }}><Square size={10} fill="currentColor" /> Stop <kbd>Esc</kbd></Button>}
  </footer>;
}

export function StudioView({ studio, onDetail, onDelete, recipeOpen, shelfOpen, recipeHidden, shelfHidden, theater, onTheater, onRecipe, onShelf }: {
  studio: Studio; onDetail: (result: Result) => void; onDelete: (result: Result) => void; recipeOpen: boolean; shelfOpen: boolean;
  recipeHidden: boolean; shelfHidden: boolean; theater: boolean; onTheater: (on?: boolean) => void;
  onRecipe: () => void; onShelf: () => void;
}) {
  const [zoom, setZoom] = useState<'fit' | 'actual'>('fit');
  const [compare, setCompare] = useState(false);
  const [view, setView] = useState<'session' | 'all' | 'favorites'>('session');
  const mainRef = useRef<HTMLElement>(null);
  const selectedIndex = studio.results.findIndex(result => result.id === studio.selected?.id);
  const previous = selectedIndex >= 0 ? studio.results[selectedIndex + 1] : null;
  const running = studio.progress.state === 'running';
  // With live preview off, a run never takes over the viewer: the selected image stays up and usable.
  const developing = running && studio.livePreview;
  const lastPreview = studio.livePreview ? studio.progress.frames.at(-1)?.url : undefined;
  const session = studio.results.filter(result => studio.sessionIds.includes(result.promptId));
  const visibleSession = studio.settings.demo ? studio.results.slice(0, 12) : session;
  const visibleResults = view === 'all' ? studio.results : view === 'favorites'
    ? studio.results.filter(result => studio.favorites.includes(result.id)) : visibleSession;
  const hasResult = Boolean(studio.selected);
  const showActions = hasResult && !developing;
  const controls = controlsFor(studio.active?.prompt ?? {}, studio.definitions);
  const dimension = (key: string, fallback: number) => {
    const value = Number(controls.find(control => control.key === key)?.value);
    return Number.isFinite(value) && value > 0 ? value : fallback;
  };
  const canvas = { width: dimension('width', 1024), height: dimension('height', 1024) };
  const recorded = studio.selected ? controlsFor(studio.selected.prompt) : [];
  const metadata = [
    recorded.some(control => control.key === 'width') && recorded.some(control => control.key === 'height')
      ? `${recorded.find(control => control.key === 'width')?.value} × ${recorded.find(control => control.key === 'height')?.value}` : '',
    recorded.some(control => /^(seed|noise_seed)$/.test(control.key))
      ? `seed ${recorded.find(control => /^(seed|noise_seed)$/.test(control.key))?.value}` : '',
    studio.selected?.duration != null ? `${studio.selected.duration.toFixed(1)}s ${studio.settings.demo ? 'simulated' : 'on the server'}` : '',
  ].filter(Boolean).join(', ');
  const batch = studio.results.filter(result => result.promptId === studio.selected?.promptId);
  const percent = studio.progress.max ? Math.min(100, Math.round(studio.progress.value / studio.progress.max * 100)) : 0;
  // Early previews are noisy guesses, so they start soft and sharpen as the sampler converges.
  const soften = Math.round((1 - percent / 100) ** 1.6 * 80) / 10;
  const noPreviews = developing && !lastPreview && studio.progress.value >= 2 && !studio.settings.demo;
  // Between runs the previous image stays up, softened, until the new run sends its first preview.
  const holding = developing && !lastPreview && !noPreviews && studio.selected?.media === 'image';
  const finishing = studio.finishing && Boolean(lastPreview);
  const behind = running && !studio.livePreview && Boolean(studio.selected);
  const settled = useRef(new Set<string>());
  const fresh = Boolean(!running && studio.progress.state === 'done' && studio.selected
    && studio.selected.promptId === studio.progress.promptId && !settled.current.has(studio.selected.id));
  useEffect(() => {
    if (!fresh || !studio.selected) return;
    const id = studio.selected.id;
    const timer = setTimeout(() => settled.current.add(id), 1200);
    return () => clearTimeout(timer);
  }, [fresh, studio.selected?.id]);

  useEffect(() => {
    const selector = recipeOpen && matchMedia('(max-width: 899px)').matches ? '.recipe'
      : shelfOpen && matchMedia('(max-width: 1199px)').matches ? '.shelf' : null;
    const panel = selector ? mainRef.current?.querySelector<HTMLElement>(selector) : null;
    if (!panel) return;
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const focusable = () => Array.from(panel.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex="0"]'))
      .filter(element => element.getClientRects().length > 0);
    focusable()[0]?.focus();
    const trap = (event: KeyboardEvent) => {
      if (event.key !== 'Tab' || document.querySelector('dialog[open]')) return;
      const items = focusable();
      if (!items.length) return;
      if (event.shiftKey && (document.activeElement === items[0] || !panel.contains(document.activeElement))) {
        event.preventDefault(); items.at(-1)?.focus();
      } else if (!event.shiftKey && (document.activeElement === items.at(-1) || !panel.contains(document.activeElement))) {
        event.preventDefault(); items[0].focus();
      }
    };
    window.addEventListener('keydown', trap);
    return () => { window.removeEventListener('keydown', trap); if (previousFocus?.isConnected) previousFocus.focus(); };
  }, [recipeOpen, shelfOpen]);

  // In full screen the controls fade away while the pointer rests, and come back when it moves.
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    if (!theater) return;
    let timer = setTimeout(() => setIdle(true), 2500);
    const wake = () => { setIdle(false); clearTimeout(timer); timer = setTimeout(() => setIdle(true), 2500); };
    window.addEventListener('pointermove', wake);
    return () => { clearTimeout(timer); window.removeEventListener('pointermove', wake); setIdle(false); };
  }, [theater]);

  return <main ref={mainRef} className={`studio-view ${recipeOpen ? 'recipe-open' : ''} ${shelfOpen ? 'shelf-open' : ''} ${recipeHidden ? 'recipe-hidden' : ''} ${shelfHidden ? 'shelf-hidden' : ''} ${theater ? 'theater' : ''} ${theater && idle ? 'idle' : ''}`}>
    {(recipeOpen || shelfOpen) && <button type="button" tabIndex={-1} className="drawer-scrim"
      aria-label="Close side panel" onClick={recipeOpen ? onRecipe : onShelf} />}
    <Recipe studio={studio} onClose={onRecipe} />
    <section className="stage-col" aria-label="Image viewer">
      <div className="stagebar">
        <div className="zoom-options" role="group" aria-label="Image zoom">
          <button type="button" aria-pressed={zoom === 'fit'} onClick={() => setZoom('fit')}>Fit</button>
          <button type="button" aria-pressed={zoom === 'actual'} onClick={() => setZoom('actual')}>100%</button></div>
        {showActions && previous && <Button className="ghost compare-button" aria-pressed={compare}
          onClick={() => setCompare(!compare)}><Columns2 size={14} /> Compare</Button>}
        <button type="button" className="stage-title" disabled={!showActions} onClick={() => studio.selected && onDetail(studio.selected)}
          title={metadata || 'Result details'}>{showActions && studio.selected && <>
            <strong>{studio.selected.workflow}</strong><span>{metadata}</span></>}</button>
        {showActions && <div className="stage-actions">
          <IconButton title="Reuse exact settings (R)" disabled={!hasResult || developing} onClick={() => studio.selected && studio.reuse(studio.selected)}><RotateCcw size={15} /></IconButton>
          <IconButton title="Download original" disabled={!hasResult || developing} onClick={() => studio.selected && void studio.download(studio.selected)}><ArrowDownToLine size={15} /></IconButton>
          <IconButton title="Favorite result (F)" disabled={!hasResult || developing} aria-pressed={hasResult && studio.favorites.includes(studio.selected!.id)}
            onClick={() => studio.selected && studio.toggleFavorite(studio.selected.id)}><Star size={15} fill={hasResult && studio.favorites.includes(studio.selected!.id) ? 'currentColor' : 'none'} /></IconButton>
          <IconButton title="Open result details" disabled={!hasResult || developing} onClick={() => studio.selected && onDetail(studio.selected)}><Expand size={15} /></IconButton>
          {studio.selected && studio.canDelete(studio.selected) && <IconButton title="Delete from server" disabled={developing}
            onClick={() => studio.selected && onDelete(studio.selected)}><Trash2 size={15} /></IconButton>}
        </div>}
        {recipeHidden && <div className="stage-run">
          <RunButton studio={studio} size={14} />
          <AutoToggle studio={studio} /></div>}
        <LiveToggle studio={studio} />
        <IconButton className="theater-button" title={shortcut('Full screen image (⌘⇧F)')} onClick={() => onTheater(true)}><Maximize2 size={15} /></IconButton>
        <div className="surround-picker" role="group" aria-label="Stage surround color">{(['grey', 'dark', 'light'] as const).map(surround =>
          <button type="button" key={surround} className={`surround-${surround}`}
            title={`${surround} image surround`} aria-label={`${surround} image surround`} aria-pressed={studio.settings.surround === surround}
            onClick={() => studio.setSettings(current => ({ ...current, surround }))} />)}</div>
      </div>
      <div className={`stage surround-${studio.settings.surround}`} onDoubleClick={event => {
        if ((event.target as HTMLElement).closest('img, video') && (studio.selected || running)) onTheater();
      }}>
        {running && <span className="progress-edge" style={{ width: `${percent}%` }} />}
        {theater && <div className="theater-hud" role="toolbar" aria-label="Full screen controls">
          <span className="theater-status">{running ? <><SparkMark size={13} className="develop-spark" />Step {studio.progress.value} of {studio.progress.max || '…'}</>
            : studio.selected ? <><strong>{studio.selected.workflow}</strong>{metadata && <span>{metadata}</span>}</> : 'Waiting for a result'}</span>
          <RunButton studio={studio} className="theater-generate" size={15} />
          <AutoToggle studio={studio} /><LiveToggle studio={studio} />
          <IconButton className="theater-exit" title="Leave full screen (Esc)" onClick={() => onTheater(false)}><Minimize2 size={16} /></IconButton>
        </div>}
        <div className={`image-stage ${zoom} ${compare && previous && !developing ? 'compare' : ''}`}>
          {finishing ? <div className="image-plate developing"><img src={lastPreview} alt="Last preview while the result loads" />
            <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Finishing</span></div>
            : running && lastPreview ? <div className="image-plate developing"><img src={lastPreview} alt="Live preview from the running workflow"
            style={{ '--soften': `${soften}px` } as CSSProperties} />
            <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Step {studio.progress.value} of {studio.progress.max || '…'}{studio.settings.demo ? ', simulated' : ''}</span></div>
            : running && !holding && !behind ? <div className="stage-empty"><div className="print-frame developing" style={{ aspectRatio: `${canvas.width} / ${canvas.height}` }}>
              <div className="print-copy"><SparkMark size={30} className="develop-spark" />
                <h2>{!studio.livePreview ? 'Generating' : noPreviews ? 'This server isn’t sending previews' : 'Waiting for the first preview'}</h2>
                <p>{!studio.livePreview ? `Step ${studio.progress.value} of ${studio.progress.max || '…'}. Live preview is off, so the image appears when it finishes.` : noPreviews ? `Step ${studio.progress.value} of ${studio.progress.max || '…'} is running. To watch images develop, start ComfyUI with --preview-method auto.`
                  : `Step ${studio.progress.value} of ${studio.progress.max || '…'}. Your workflow is running${studio.settings.demo ? ' in the demo' : ' on the server'}.`}</p></div>
              <span className="frame-size">{canvas.width} × {canvas.height}</span></div></div>
            : studio.selected ? <>
              {compare && previous && !holding && <div className="image-plate"><Media result={previous} cacheMb={studio.settings.cacheMb} /><span className="image-label">Previous result</span></div>}
              <div className={`image-plate ${fresh ? 'settling' : ''} ${holding ? 'developing holding' : ''}`}><Media result={studio.selected} cacheMb={studio.settings.cacheMb}
                placeholder={fresh ? lastPreview : undefined} />
                {holding ? <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Starting the next run</span>
                  : behind ? <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Next image, step {studio.progress.value} of {studio.progress.max || '…'}</span>
                  : studio.selected.server === DEMO_SERVER && <span className="image-label">Demo illustration</span>}</div>
            </> : studio.connection !== 'connected' ? <div className="stage-offline">
              <WifiOff size={26} /><h2>{studio.connection === 'connecting' ? 'Finding your studio' :
                studio.connection === 'denied' ? 'Access needs your attention' : `Can’t reach ${studio.profile.name}`}</h2>
              <p>{studio.connection === 'connecting' ? 'Checking your ComfyUI server over the tailnet.' :
                studio.connection === 'denied' ? 'Check the server’s access policy. Automatic retries are stopped.' :
                'Your workflows are still here. Start ComfyUI on the desktop and make sure this device is connected to Tailscale.'}</p>
              <div className="connection-checks"><div><span className={`status-dot ${navigator.onLine ? 'connected' : 'offline'}`} />Device network<span>{navigator.onLine ? 'Online' : 'Offline'}</span></div>
                <div><span className="status-dot neutral" />ComfyUI API<span>{studio.connection === 'connecting' ? 'Checking' : studio.connection === 'denied' ? 'Access denied' : 'Unavailable'}</span></div></div>
              <div className="actions"><Button className="primary" onClick={() => void studio.testConnection()}><RotateCcw size={14} /> Retry now</Button>
                <Button onClick={() => studio.setPage('server')}>Connection settings</Button></div>
            </div> : <div className="stage-empty"><div className="stage-ready">
              <span className="ready-canvas" style={{ width: 84 * canvas.width / Math.max(canvas.width, canvas.height), height: 84 * canvas.height / Math.max(canvas.width, canvas.height) }}><SparkMark size={22} /></span>
              <h2>Ready to generate</h2>
              <p>{studio.active?.name ?? 'No workflow'}, {canvas.width} × {canvas.height}. Press <kbd>{shortcut('⌘ ↵')}</kbd> to start.</p>
              <div className="ready-actions">{studio.results.length > 0 && <button type="button" onClick={() => studio.setSelected(studio.results[0])}><ImageIcon size={14} /> View latest result</button>}
                <button type="button" onClick={() => void studio.loadServerWorkflows()} disabled={studio.importing}><WorkflowIcon size={14} /> {studio.importing ? 'Loading…' : 'Open server workflows'}</button></div>
            </div></div>}
        </div>
        {!developing && hasResult && batch.length > 1 && <div className="batch-strip" aria-label="Outputs from this run">{batch.map(result =>
          <ResultTile key={result.id} result={result} studio={studio} selected={result.id === studio.selected!.id} onClick={() => studio.setSelected(result)} />)}</div>}
      </div>
      <StatusBar studio={studio} />
      <div className="mobile-generate-bar"><Button onClick={onRecipe}><SlidersHorizontal size={16} /> Edit</Button>
        <RunButton studio={studio} />
        <RunCount studio={studio} label="Mobile run count" /><AutoToggle studio={studio} />
      </div>
    </section>
    <aside className="shelf" aria-label="Gallery and queue">
      <header className="shelf-mobile-head"><h2>Gallery and queue</h2><IconButton title="Close gallery and queue" onClick={onShelf}><X size={17} /></IconButton></header>
      <QueuePanel studio={studio} />
      <div className="gallery-panel-tabs" role="group" aria-label="Gallery view">{(['session', 'all', 'favorites'] as const).map(tab =>
        <button type="button" key={tab} aria-pressed={view === tab} onClick={() => setView(tab)}>
          {tab === 'session' ? `Session ${visibleSession.length}` : tab === 'all' ? 'All' : 'Favorites'}</button>)}</div>
      <section className="session-section" aria-label={`${view} results`}>
        {visibleResults.length ? <div className="session-grid">{visibleResults.slice(0, 24).map(result =>
          <ResultTile key={result.id} result={result} studio={studio} selected={result.id === studio.selected?.id} onClick={() => studio.setSelected(result)} />)}</div>
          : <div className="session-empty"><ImageIcon size={23} /><p>{view === 'favorites' ? 'Your favorites collect here.' :
            view === 'all' ? 'No results yet.' : 'New results collect here.'}</p>
            <small>{view === 'favorites' ? 'Star an image to save it to this view.' : 'Older runs are in the Gallery.'}</small></div>}
      </section>
      <footer className="gallery-panel-footer"><Button className="ghost gallery-link" onClick={() => studio.setPage('gallery')}><span>Open gallery</span><span>{studio.results.length}</span></Button></footer>
    </aside>
  </main>;
}
