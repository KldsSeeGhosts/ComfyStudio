import { memo, useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import {
  AlertTriangle, ArrowDownToLine, ArrowUp, ChevronDown, ChevronRight, Columns2, Expand, Eye, EyeOff, ImageIcon, LayoutGrid, Maximize2,
  Minimize2, Play, Plus, Repeat, RotateCcw, SlidersHorizontal, Square, Star, Trash2, WifiOff, Workflow as WorkflowIcon, X,
} from 'lucide-react';
import { Button, ControlInput, IconButton, Media, shortcut, SparkMark } from './components';
import { addLora, controlsFor, loraChoices, loraTarget, promptText } from './workflows';
import { DEMO_SERVER } from './demo';
import { usePersisted, type Studio } from './useStudio';
import { serviceStatus } from './ServerViews';
import type { Control, Json, Result } from './types';

export const ResultTile = memo(function ResultTile({ result, cacheMb, favorite, onClick, selected = false }: {
  result: Result; cacheMb: number; favorite: boolean; onClick: () => void; selected?: boolean;
}) {
  return <button type="button" className={`result-tile ${selected ? 'selected' : ''}`} onClick={onClick}
    draggable onDragStart={event => event.dataTransfer.setData('application/x-comfy-result', result.id)}
    aria-label={`View ${result.title}`} aria-current={selected ? 'true' : undefined} title={result.title}>
    <Media result={result} cacheMb={cacheMb} thumbnail />
    {favorite && <span className="tile-star"><Star size={11} fill="currentColor" /></span>}
    {result.media !== 'image' ? <span className="media-tag">{result.media}</span>
      : result.asset.type === 'temp' && <span className="media-tag" title="Temporary preview, cleared when ComfyUI restarts">Temp</span>}
    <span className="tile-caption">{result.workflow}</span>
  </button>;
});

const isModel = (control: Control) => control.group === 'Sampling' && /(ckpt|unet|clip|vae|lora|model)_name/.test(control.key);
const runLabel = (studio: Studio) => studio.submitting ? 'Queuing…' : studio.settings.demo ? 'Simulate' : 'Generate';
const percentOf = (studio: Studio) => studio.progress.max ? Math.min(100, Math.round(studio.progress.value / studio.progress.max * 100)) : 0;
const fileStem = (value: Json) => String(value ?? '').split(/[\\/]/).pop()!.replace(/\.(safetensors|ckpt|pt|pth|bin|gguf)$/i, '');
const SAMPLING_ORDER = [/^sampler_name$/, /^scheduler$/, /^steps$/, /^(cfg|guidance)$/, /denoise|strength/, /seed/];
const LORA_TAG = /<lora:([^:>]+)(?::([-\d.]+))?[^>]*>/gi;
const cannotGenerate = (studio: Studio) =>
  studio.workflowReady === false || studio.connection !== 'connected' || studio.submitting || !studio.active || studio.problems.length > 0;
const AUTO_TITLE = 'Auto: queue the recipe again each time the queue empties';

/** Generate, which becomes Stop while a run is going. Stop also clears this session's waiting runs and turns Auto off. */
function RunButton({ studio, className = '' }: { studio: Studio; className?: string }) {
  const { progress } = studio;
  if (progress.state === 'running') {
    const waiting = studio.queue.queue_pending.filter(item => studio.sessionIds.includes(item[1])).length;
    return <Button className={`generate is-running ${className}`} style={{ '--run': `${percentOf(studio)}%` } as CSSProperties}
      title={waiting ? `Stop this run and clear ${waiting} waiting` : 'Stop this run'} onClick={() => void studio.stopRuns()}>
      <Square size={10} fill="currentColor" /><span>Stop</span>{waiting > 0 && <small className="num">+{waiting}</small>}</Button>;
  }
  return <Button className={`generate ${className}`} disabled={cannotGenerate(studio)} title={`${runLabel(studio)} (${shortcut('⌘ ↵')})`}
    onClick={() => void studio.generate()}><span>{runLabel(studio)}</span><ArrowUp size={15} strokeWidth={2.4} /></Button>;
}
function AutoToggle({ studio, label = false }: { studio: Studio; label?: boolean }) {
  return <button type="button" className="auto-toggle" aria-pressed={studio.auto} title={AUTO_TITLE}
    disabled={!studio.auto && cannotGenerate(studio)} onClick={() => studio.setAuto(!studio.auto)}>
    <Repeat size={14} /><span className={label ? undefined : 'sr-only'}>Auto</span></button>;
}
function LiveToggle({ studio }: { studio: Studio }) {
  const title = studio.livePreview ? 'Live preview is on: watch each image develop' : 'Live preview is off: keep the last image in view while the next one generates';
  return <IconButton className="live-toggle" title={title} aria-pressed={studio.livePreview}
    onClick={() => studio.setLivePreview(!studio.livePreview)}>{studio.livePreview ? <Eye size={15} /> : <EyeOff size={15} />}</IconButton>;
}
function RunCount({ studio }: { studio: Studio }) {
  return <label className="run-count" title="Runs per press"><span className="num">×{studio.count}</span><ChevronDown size={12} />
    <select aria-label="Number of runs" value={studio.count} onChange={event => studio.setCount(Number(event.target.value))}>
      {[1, 2, 4, 8, 16].map(value => <option key={value} value={value}>{value === 1 ? '1 run' : `${value} runs`}</option>)}</select></label>;
}

/** A LoRA loader as one row: its file, a switch that leaves it out of runs, and its strengths. */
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
      <IconButton className="lora-remove" title={`Remove ${fileStem(control.value) || 'LoRA'}`}
        onClick={() => studio.removeLora(control.nodeId)}><X size={14} /></IconButton>
    </div>
    {strengths.length > 0 && <fieldset className="lora-strengths" disabled={off}>
      {strengths.map(strength => <ControlInput key={strength.id} studio={studio} control={{
        // Loaders accept ±100, but useful strengths sit near 1, so the slider covers ±2 and the field takes the rest.
        ...strength, min: Math.max(strength.min ?? -2, -2), max: Math.min(strength.max ?? 2, 2), step: 0.05, label: strengths.length === 1 ? 'Strength' : strength.key === 'strength_clip' ? 'Text' : strength.key === 'strength_model' ? 'Model' : strength.label,
      }} />)}
    </fieldset>}
  </div>;
}

/** Adds a LoRA from the server's list. Disabled, with the reason, when the model chain is unclear. */
function AddLora({ studio }: { studio: Studio }) {
  let reason = '';
  let choices: string[] = [];
  try {
    const prompt = studio.active?.prompt ?? {};
    choices = loraChoices(studio.definitions, loraTarget(prompt, studio.definitions).type);
    if (choices.length) addLora(prompt, studio.definitions, choices[0]); // A trial run catches chains that would loop.
  }
  catch (cause) { reason = cause instanceof Error ? cause.message : String(cause); }
  if (!reason && !choices.length) reason = 'The server lists no LoRA files.';
  return <label className={`lora-add ${reason ? 'disabled' : ''}`} title={reason || 'Add a LoRA'}>
    <Plus size={14} /><span>Add LoRA</span>
    <select aria-label="Add LoRA" value="" disabled={Boolean(reason)} onChange={event => {
      if (event.target.value) studio.addLora(event.target.value);
    }}>
      <option value="" disabled>Add LoRA</option>
      {choices.map(choice => <option key={choice} value={choice}>{fileStem(choice)}</option>)}
    </select>
  </label>;
}

type SectionId = 'reference' | 'model' | 'size' | 'sampling' | 'output' | 'pinned' | 'inputs';
const CLOSED_BY_DEFAULT: SectionId[] = ['inputs', 'output'];

/** One collapsible inspector group. Native details, so revealing a control from the palette can open it. */
function Section({ id, title, summary, edited = false, open, onOpen, children }: {
  id: SectionId; title: string; summary?: ReactNode; edited?: boolean; open: boolean; onOpen: (id: SectionId, open: boolean) => void; children: ReactNode;
}) {
  return <details className="inspector-section" data-section={id} open={open} onToggle={event => {
    if (event.currentTarget.open !== open) onOpen(id, event.currentTarget.open);
  }}>
    <summary><ChevronRight size={13} className="section-chevron" /><h3>{title}</h3>
      {edited && <i className="edited-dot" aria-label="changed since the last run" title="Changed since the last run" />}
      {summary != null && <small>{summary}</small>}</summary>
    <div className="section-body">{children}</div>
  </details>;
}

/** Everything that shapes a run apart from the prompt, grouped the way people tune it. */
function Inspector({ studio, onClose }: { studio: Studio; onClose: () => void }) {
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
  const references = grouped('Reference images');
  const width = controls.find(control => control.key === 'width');
  const height = controls.find(control => control.key === 'height');
  const sectionOf = (control: Control): SectionId => control.group === 'Reference images' ? 'reference'
    : isModel(control) || loraNodes.has(control.nodeId) ? 'model' : control.group === 'Image' ? 'size' : 'sampling';
  const changes = studio.lastRecipe ? controls.filter(control => control.group !== 'Prompt' &&
    JSON.stringify(studio.lastRecipe?.[control.nodeId]?.inputs[control.key]) !== JSON.stringify(control.value)) : [];
  // A seed that moves on by itself each run is not an edit worth flagging.
  // A LoRA that ran last time and has since been removed leaves no control behind, so it is checked by node.
  const lorasRemoved = Object.entries(studio.lastRecipe ?? {}).some(([id, node]) => 'lora_name' in node.inputs && !studio.active?.prompt[id]);
  const edited = (id: SectionId) => (id === 'model' && lorasRemoved) ||
    changes.some(control => sectionOf(control) === id && (studio.seedMode === 'fixed' || !/seed/.test(control.key)));
  const canAddLora = ['LoraLoader', 'LoraLoaderModelOnly'].some(type => Object.hasOwn(studio.definitions, type));
  const [stored, setStored] = usePersisted<Partial<Record<SectionId, boolean>>>('inspector-sections', {});
  const isOpen = (id: SectionId) => stored[id] ?? !CLOSED_BY_DEFAULT.includes(id);
  const setOpen = (id: SectionId, open: boolean) => setStored(current => ({ ...current, [id]: open }));
  const activeLoras = loras.filter(control => !bypassed.has(control.nodeId)).length;
  const sampler = sampling.find(control => control.key === 'sampler_name');
  const steps = sampling.find(control => control.key === 'steps');
  const sections: SectionId[] = [
    ...references.length ? ['reference' as const] : [], ...models.length + loras.length ? ['model' as const] : [],
    ...grouped('Image').length ? ['size' as const] : [], ...sampling.length ? ['sampling' as const] : [],
    'output', ...pinned.length ? ['pinned' as const] : [], 'inputs',
  ];
  const bodyRef = useRef<HTMLDivElement>(null);
  // ⌘⌥1 to 9 opens a section and moves into its first field.
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      const index = Number(event.code.replace('Digit', '')) - 1;
      if (!(event.metaKey || event.ctrlKey) || !event.altKey || !sections[index] || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      setOpen(sections[index], true);
      setTimeout(() => {
        const section = bodyRef.current?.querySelector<HTMLElement>(`[data-section="${sections[index]}"]`);
        section?.scrollIntoView({ block: 'start', behavior: 'smooth' });
        section?.querySelector<HTMLElement>('.section-body input, .section-body select, .section-body textarea, .section-body button')?.focus({ preventScroll: true });
      }, 30);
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
  const section = { onOpen: setOpen };

  return <aside className="inspector" aria-label="Generation controls">
    <header className="inspector-head"><h2>Generation controls</h2>
      <IconButton title="Close generation controls" onClick={onClose}><X size={16} /></IconButton></header>
    <div className="inspector-body" ref={bodyRef} onPaste={event => {
      const image = references[0];
      const file = Array.from(event.clipboardData.files).find(file => file.type.startsWith('image/'));
      if (file && image) { event.preventDefault(); void studio.uploadReference(file, image.nodeId); }
    }}>
      {studio.problems.length > 0 && <button type="button" className="inspector-warning" onClick={() => studio.setPage('workflows')}>
        <AlertTriangle size={14} /><span>{studio.problems.length} thing{studio.problems.length === 1 ? '' : 's'} to review before running</span><ChevronRight size={14} /></button>}
      {references.length > 0 && <Section id="reference" title="Reference images" open={isOpen('reference')} edited={edited('reference')} {...section}>
        {references.map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
      </Section>}
      {models.length + loras.length > 0 && <Section id="model" title="Model" open={isOpen('model')} edited={edited('model')} {...section}
        summary={loras.length ? `${activeLoras} of ${loras.length} LoRA${loras.length === 1 ? '' : 's'} on` : undefined}>
        {models.map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
        {(loras.length > 0 || canAddLora) && <div className="lora-group"><h4>LoRAs</h4>
          {loras.map(control => <LoraCard key={control.id} control={control} studio={studio}
            strengths={controls.filter(item => item.nodeId === control.nodeId && item.kind === 'number')} />)}
          {canAddLora && <AddLora studio={studio} />}</div>}
      </Section>}
      {grouped('Image').length > 0 && <Section id="size" title="Size" open={isOpen('size')} edited={edited('size')} {...section}
        summary={width && height ? <span className="num">{String(width.value)} × {String(height.value)}</span> : undefined}>
        {width && height && <>
          <div className="segmented aspect-options" role="group" aria-label="Image aspect ratio">{[
            ['1:1', 1, 10, 10], ['4:3', 4 / 3, 12, 9], ['3:4', 3 / 4, 9, 12],
            ['2:3', 2 / 3, 8, 12], ['16:9', 16 / 9, 14, 8], ['9:16', 9 / 16, 8, 14],
          ].map(([label, ratio, w, h]) => <button key={label} type="button" onClick={() => aspect(Number(ratio))} title={`Aspect ${label}`}
            aria-pressed={Math.abs(Number(width.value) / Number(height.value) - Number(ratio)) < .04}>
            <i aria-hidden="true" style={{ width: Number(w), height: Number(h) }} /><span>{label}</span></button>)}</div>
          <div className="dimension-pair">
            <ControlInput control={width} studio={studio} dimension />
            <ControlInput control={height} studio={studio} dimension />
          </div>
        </>}
        {grouped('Image').filter(control => !(width && height) || control.id !== width.id && control.id !== height.id)
          .map(control => <ControlInput key={control.id} control={control} studio={studio} />)}
      </Section>}
      {sampling.length > 0 && <Section id="sampling" title="Sampling" open={isOpen('sampling')} edited={edited('sampling')} {...section}
        summary={[steps && `${String(steps.value)} steps`, sampler && String(sampler.value)].filter(Boolean).join(', ')}>
        {sampling.map(control => <div key={control.id} className="sampling-control">
          <ControlInput control={control} studio={studio} />
          {/^(seed|noise_seed)$/.test(control.key) && <div className="segmented seed-modes" role="group" aria-label="Seed behavior">
            {(['random', 'fixed', 'increment'] as const).map(mode => <button type="button" key={mode} aria-pressed={studio.seedMode === mode}
              onClick={() => studio.setSeedMode(mode)}>{mode === 'increment' ? '+1 each run' : mode === 'random' ? 'Random' : 'Fixed'}</button>)}
          </div>}
        </div>)}
      </Section>}
      <Section id="output" title="Image output" open={isOpen('output')} {...section}
        summary={studio.settings.outputMode === 'save' ? 'Save images' : studio.settings.outputMode === 'preview' ? 'Temporary' : 'Follow workflow'}>
        <div className="control row"><div className="control-label"><label htmlFor="image-output-mode">Output mode</label></div>
          <select id="image-output-mode" value={studio.settings.outputMode ?? 'workflow'}
            onChange={event => studio.setSettings(current => ({ ...current, outputMode: event.target.value as 'workflow' | 'save' | 'preview' }))}>
            <option value="workflow">Follow workflow</option>
            <option value="save">Save images</option>
            <option value="preview">Temporary previews</option>
          </select>
        </div>
      </Section>
      {pinned.length > 0 && <Section id="pinned" title="Pinned controls" open={isOpen('pinned')} {...section}>
        {pinned.map(control => <ControlInput control={control} key={control.id} studio={studio} compact pinnable />)}</Section>}
      <Section id="inputs" title="All inputs" summary={<span className="num">{controls.length}</span>} open={isOpen('inputs')} {...section}>
        {Object.entries(studio.active?.prompt ?? {}).map(([id, node]) => <details className="node-inputs" key={id}>
          <summary><ChevronRight size={12} className="section-chevron" /><span>{node._meta?.title ?? node.class_type}</span><small className="num">#{id}</small></summary>
          {controls.filter(control => control.nodeId === id).map(control => <ControlInput control={control} key={control.id} studio={studio} compact pinnable />)}
        </details>)}
      </Section>
    </div>
  </aside>;
}

/** The prompt, written like a message: it grows as you type, and Generate is its send button. */
function Composer({ studio, onInspector }: { studio: Studio; onInspector: () => void }) {
  const controls = controlsFor(studio.active?.prompt ?? {}, studio.definitions);
  const prompts = controls.filter(control => control.group === 'Prompt');
  const references = controls.filter(control => control.group === 'Reference images');
  const positive = prompts.find(control => control.label === 'Prompt') ?? prompts[0];
  const others = prompts.filter(control => control !== positive);
  const [showOthers, setShowOthers] = usePersisted('composer-negative', true);
  const promptLoras = [...String(positive?.value ?? '').matchAll(LORA_TAG)].map(match => ({ name: fileStem(match[1]), weight: match[2] }));
  const othersFilled = others.some(control => String(control.value ?? '').trim());
  return <section className={`composer ${studio.progress.state === 'running' ? 'is-running' : ''}`} aria-label="Prompt" onPaste={event => {
    const image = references[0];
    const file = Array.from(event.clipboardData.files).find(file => file.type.startsWith('image/'));
    if (file && image) { event.preventDefault(); void studio.uploadReference(file, image.nodeId); }
  }}>
    {positive ? <div className="composer-fields">
      <ControlInput control={positive} studio={studio} />
      {promptLoras.length > 0 && <div className="prompt-loras" title="LoRA tags written in the prompt">
        {promptLoras.map((lora, index) => <span key={index}>{lora.name}{lora.weight && <em className="num">{lora.weight}</em>}</span>)}</div>}
      {showOthers && others.map(control => <div key={control.id} className="composer-secondary"><ControlInput control={control} studio={studio} /></div>)}
    </div> : <p className="composer-empty">This workflow has no text prompt. Its inputs are in the generation controls.</p>}
    <div className="composer-bar">
      {others.length > 0 && <button type="button" className="composer-chip" aria-expanded={showOthers} onClick={() => setShowOthers(!showOthers)}
        title={showOthers ? 'Hide the negative prompt' : 'Show the negative prompt'}>
        <ChevronRight size={12} className="section-chevron" />{others.length === 1 ? others[0].label : 'More prompts'}
        {!showOthers && othersFilled && <i className="chip-dot" aria-label="has text" />}</button>}
      <button type="button" className="composer-chip inspector-chip" onClick={onInspector} title={shortcut('Generation controls (⌘E)')}>
        <SlidersHorizontal size={13} /><span>Controls</span></button>
      <span className="composer-spacer" />
      <AutoToggle studio={studio} />
      <RunCount studio={studio} />
      <RunButton studio={studio} />
    </div>
  </section>;
}

/** Queued runs first, then this session's results. The strip under the image. */
function Filmstrip({ studio }: { studio: Studio }) {
  const [view, setView] = usePersisted<'session' | 'all' | 'favorites'>('filmstrip-view', 'session');
  const session = studio.results.filter(result => studio.sessionIds.includes(result.promptId));
  const visibleSession = studio.settings.demo ? studio.results.slice(0, 12) : session;
  const results = view === 'all' ? studio.results : view === 'favorites'
    ? studio.results.filter(result => studio.favorites.includes(result.id)) : visibleSession;
  const percent = percentOf(studio);
  const queued = [
    ...studio.queue.queue_running.map(item => ({ item, running: true })),
    ...studio.queue.queue_pending.map(item => ({ item, running: false })),
  ];
  return <section className="filmstrip" aria-label="Queue and results">
    <div className="segmented film-views" role="group" aria-label="Results to show">{(['session', 'all', 'favorites'] as const).map(tab =>
      <button type="button" key={tab} aria-pressed={view === tab} onClick={() => setView(tab)}>
        {tab === 'session' ? 'Session' : tab === 'all' ? 'All' : 'Favorites'}</button>)}</div>
    <div className="film-scroll">
      {queued.map(({ item, running }, index) => <div key={item[1]} className={`film-queued ${running ? 'live' : ''}`}
        style={running ? { '--run': `${percent}%` } as CSSProperties : undefined} title={promptText(item[2]) || 'Untitled run'}>
        <span className="num">{running ? `${percent}%` : `${index}`}</span>
        <small>{running ? 'Running' : 'Waiting'}</small>
        <button type="button" className="film-cancel" aria-label={running ? 'Stop this run' : 'Remove waiting run'}
          onClick={() => void studio.cancelRun(item[1], running)}><X size={11} /></button>
      </div>)}
      {studio.lostRuns.map(run => <div className="film-lost" key={run.id} title={`${run.workflow}. The server may have restarted.`}>
        <strong>Run lost</strong><span><button type="button" onClick={() => studio.recallLostRun(run)}>Recall</button>
          <button type="button" onClick={() => studio.dismissLostRun(run.id)}>Dismiss</button></span></div>)}
      {results.slice(0, 48).map(result => <ResultTile key={result.id} result={result} cacheMb={studio.settings.cacheMb}
        favorite={studio.favorites.includes(result.id)} selected={result.id === studio.selected?.id} onClick={() => studio.setSelected(result)} />)}
      {!results.length && !queued.length && <p className="film-empty">{view === 'favorites' ? 'Star an image to keep it here.'
        : view === 'all' ? 'No results yet.' : 'New images from this session collect here.'}</p>}
    </div>
    <IconButton title={`Open gallery (${studio.results.length})`} onClick={() => studio.setPage('gallery')}><LayoutGrid size={15} /></IconButton>
  </section>;
}

export function StudioView({ studio, onDetail, onDelete, inspectorOpen, inspectorHidden, filmstrip, theater, onTheater, onInspector }: {
  studio: Studio; onDetail: (result: Result) => void; onDelete: (result: Result) => void; inspectorOpen: boolean; inspectorHidden: boolean;
  filmstrip: boolean; theater: boolean; onTheater: (on?: boolean) => void; onInspector: () => void;
}) {
  const [zoom, setZoom] = useState<'fit' | 'actual'>('fit');
  const [compare, setCompare] = useState(false);
  const mainRef = useRef<HTMLElement>(null);
  const selectedIndex = studio.results.findIndex(result => result.id === studio.selected?.id);
  const previous = selectedIndex >= 0 ? studio.results[selectedIndex + 1] : null;
  const running = studio.progress.state === 'running';
  // With live preview off, a run never takes over the viewer: the selected image stays up and usable.
  const developing = running && studio.livePreview;
  const lastPreview = studio.livePreview ? studio.progress.frames.at(-1)?.url : undefined;
  const hasResult = Boolean(studio.selected);
  const showActions = hasResult && !developing;
  const controls = controlsFor(studio.active?.prompt ?? {}, studio.definitions);
  const dimension = (key: string, fallback: number) => {
    const value = Number(controls.find(control => control.key === key)?.value);
    return Number.isFinite(value) && value > 0 ? value : fallback;
  };
  const canvas = { width: dimension('width', 1024), height: dimension('height', 1024) };
  const service = serviceStatus(studio);
  // Start helps only when the service is known to be down, not when the network is.
  const canStart = studio.serviceReady && studio.connection === 'offline'
    && (Boolean(studio.service.busy) || ['inactive', 'failed', 'unknown'].includes(studio.service.state));
  const recorded = studio.selected ? controlsFor(studio.selected.prompt) : [];
  const metadata = [
    studio.selected?.dimensions ? `${studio.selected.dimensions.width} × ${studio.selected.dimensions.height}` : '',
    recorded.some(control => /^(seed|noise_seed)$/.test(control.key))
      ? `seed ${recorded.find(control => /^(seed|noise_seed)$/.test(control.key))?.value}` : '',
    studio.selected?.duration != null ? `${studio.selected.duration.toFixed(1)}s ${studio.settings.demo ? 'simulated' : 'on the server'}` : '',
  ].filter(Boolean).join(', ');
  const batch = studio.results.filter(result => result.promptId === studio.selected?.promptId);
  const percent = percentOf(studio);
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

  // The inspector as an overlay keeps keyboard focus inside until it closes.
  useEffect(() => {
    const panel = inspectorOpen && matchMedia('(max-width: 1099px)').matches ? mainRef.current?.querySelector<HTMLElement>('.inspector') : null;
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
  }, [inspectorOpen]);

  // In full screen the controls fade away while the pointer rests, and come back when it moves.
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    if (!theater) return;
    let timer = setTimeout(() => setIdle(true), 2500);
    const wake = () => { setIdle(false); clearTimeout(timer); timer = setTimeout(() => setIdle(true), 2500); };
    window.addEventListener('pointermove', wake);
    return () => { clearTimeout(timer); window.removeEventListener('pointermove', wake); setIdle(false); };
  }, [theater]);

  const stepText = `Step ${studio.progress.value} of ${studio.progress.max || '…'}`;
  return <main ref={mainRef} className={`studio-view ${inspectorOpen ? 'inspector-open' : ''} ${inspectorHidden ? 'inspector-hidden' : ''} ${theater ? 'theater' : ''} ${theater && idle ? 'idle' : ''}`}>
    <section className="studio-main" aria-label="Image viewer">
      <div className="viewer-bar">
        <div className="viewer-leading">
          <div className="segmented zoom-options" role="group" aria-label="Image zoom">
            <button type="button" aria-pressed={zoom === 'fit'} onClick={() => setZoom('fit')}>Fit</button>
            <button type="button" aria-pressed={zoom === 'actual'} onClick={() => setZoom('actual')}>100%</button></div>
          {showActions && previous && <IconButton className="compare-button" title="Compare with the previous result" aria-pressed={compare}
            onClick={() => setCompare(!compare)}><Columns2 size={15} /></IconButton>}
        </div>
        <button type="button" className="viewer-title" disabled={!showActions} onClick={() => studio.selected && onDetail(studio.selected)}
          title={showActions ? 'Result details' : undefined}>{showActions && studio.selected && <>
            <strong>{studio.selected.workflow}</strong><span className="num">{metadata}</span></>}</button>
        <div className="viewer-actions">
          {showActions && <>
            <IconButton title="Reuse exact settings (R)" onClick={() => studio.selected && studio.reuse(studio.selected)}><RotateCcw size={15} /></IconButton>
            <IconButton title="Download original" onClick={() => studio.selected && void studio.download(studio.selected)}><ArrowDownToLine size={15} /></IconButton>
            <IconButton title="Favorite result (F)" aria-pressed={studio.favorites.includes(studio.selected!.id)}
              onClick={() => studio.selected && studio.toggleFavorite(studio.selected.id)}><Star size={15} fill={studio.favorites.includes(studio.selected!.id) ? 'currentColor' : 'none'} /></IconButton>
            <IconButton title="Result details" onClick={() => studio.selected && onDetail(studio.selected)}><Expand size={15} /></IconButton>
            {studio.selected && studio.canDelete(studio.selected) && <IconButton title="Delete from server" onClick={() => studio.selected && onDelete(studio.selected)}><Trash2 size={15} /></IconButton>}
            <span className="viewer-divider" />
          </>}
          <LiveToggle studio={studio} />
          <IconButton title={shortcut('Full screen image (⌘⇧F)')} onClick={() => onTheater(true)}><Maximize2 size={15} /></IconButton>
        </div>
      </div>
      <div className="stage" onDoubleClick={event => {
        if ((event.target as HTMLElement).closest('img, video') && (studio.selected || running)) onTheater();
      }}>
        {running && <span className="progress-edge" style={{ width: `${percent}%` }} />}
        {theater && <div className="theater-hud" role="toolbar" aria-label="Full screen controls">
          <span className="theater-status">{running ? <><SparkMark size={13} className="develop-spark" />{stepText}</>
            : studio.selected ? <><strong>{studio.selected.workflow}</strong>{metadata && <span>{metadata}</span>}</> : 'Waiting for a result'}</span>
          <RunButton studio={studio} />
          <AutoToggle studio={studio} /><LiveToggle studio={studio} />
          <IconButton title="Leave full screen (Esc)" onClick={() => onTheater(false)}><Minimize2 size={16} /></IconButton>
        </div>}
        <div className={`image-stage ${zoom} ${compare && previous && !developing ? 'compare' : ''}`}>
          {finishing ? <div className="image-plate developing"><img src={lastPreview} alt="Last preview while the result loads" />
            <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Finishing</span></div>
            : running && lastPreview ? <div className="image-plate developing"><img src={lastPreview} alt="Live preview from the running workflow"
            style={{ '--soften': `${soften}px` } as CSSProperties} />
            <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />{stepText}{studio.settings.demo ? ', simulated' : ''}</span></div>
            : running && !holding && !behind ? <div className="stage-message"><div className="print-frame developing" style={{ aspectRatio: `${canvas.width} / ${canvas.height}` }}>
              <div className="print-copy"><SparkMark size={28} className="develop-spark" />
                <h2>{!studio.livePreview ? 'Generating' : noPreviews ? 'This server isn’t sending previews' : 'Waiting for the first preview'}</h2>
                <p>{!studio.livePreview ? `${stepText}. Live preview is off, so the image appears when it finishes.` : noPreviews ? `${stepText} is running. To watch images develop, start ComfyUI with --preview-method auto.`
                  : `${stepText}. Your workflow is running${studio.settings.demo ? ' in the demo' : ' on the server'}.`}</p></div>
              <span className="frame-size num">{canvas.width} × {canvas.height}</span></div></div>
            : studio.selected ? <>
              {compare && previous && !holding && <div className="image-plate"><Media result={previous} cacheMb={studio.settings.cacheMb} /><span className="image-label">Previous result</span></div>}
              <div className={`image-plate ${fresh ? 'settling' : ''} ${holding ? 'developing holding' : ''}`}><Media result={studio.selected} cacheMb={studio.settings.cacheMb}
                placeholder={fresh ? lastPreview : undefined} />
                {holding ? <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Starting the next run</span>
                  : behind ? <span className="image-label develop-label"><SparkMark size={12} className="develop-spark" />Next image, step {studio.progress.value} of {studio.progress.max || '…'}</span>
                  : studio.selected.server === DEMO_SERVER && <span className="image-label">Demo illustration</span>}</div>
            </> : studio.connection !== 'connected' ? <div className="stage-message"><div className="stage-offline">
              <span className="stage-icon"><WifiOff size={22} /></span>
              <h2>{studio.connection === 'connecting' ? 'Finding your studio' :
                studio.connection === 'denied' ? 'Access needs your attention' : `Can’t reach ${studio.profile.name}`}</h2>
              <p>{studio.connection === 'connecting' ? 'Checking your ComfyUI server over the tailnet.' :
                studio.connection === 'denied' ? 'Check the server’s access policy. Automatic retries are stopped.' :
                studio.serviceReady ? 'Your workflows are still here. Start ComfyUI, or check that this device is connected to Tailscale.'
                : 'Your workflows are still here. Start ComfyUI on the server and make sure this device is connected to Tailscale.'}</p>
              <div className="connection-checks"><div><span className={`status-dot ${navigator.onLine ? 'connected' : 'offline'}`} />Device network<span>{navigator.onLine ? 'Online' : 'Offline'}</span></div>
                {studio.serviceReady && <div><span className={`status-dot ${service.tone}`} />ComfyUI service<span>{service.label}</span></div>}
                <div><span className="status-dot neutral" />ComfyUI API<span>{studio.connection === 'connecting' ? 'Checking' : studio.connection === 'denied' ? 'Access denied' : 'Unavailable'}</span></div></div>
              <div className="actions">{canStart
                ? <Button className="primary" disabled={Boolean(studio.service.busy)} onClick={() => studio.requestService('start')}><Play size={13} /> {studio.service.busy ? `${service.label}…` : 'Start ComfyUI'}</Button>
                : null}
                <Button className={canStart ? '' : 'primary'} onClick={() => void studio.testConnection()}><RotateCcw size={13} /> Retry now</Button>
                <Button onClick={() => studio.setPage('server')}>Connection settings</Button></div>
            </div></div> : <div className="stage-message"><div className="stage-ready">
              <span className="ready-canvas" style={{ width: 72 * canvas.width / Math.max(canvas.width, canvas.height), height: 72 * canvas.height / Math.max(canvas.width, canvas.height) }}><SparkMark size={20} /></span>
              <h2>Ready when you are</h2>
              <p>{studio.active?.name ?? 'No workflow'}, <span className="num">{canvas.width} × {canvas.height}</span>. Write a prompt below and press <kbd>{shortcut('⌘ ↵')}</kbd>.</p>
              <div className="actions">{studio.results.length > 0 && <Button onClick={() => studio.setSelected(studio.results[0])}><ImageIcon size={14} /> View latest result</Button>}
                <Button onClick={() => void studio.loadServerWorkflows()} disabled={studio.importing}><WorkflowIcon size={14} /> {studio.importing ? 'Loading…' : 'Open server workflows'}</Button></div>
            </div></div>}
        </div>
        {!developing && hasResult && batch.length > 1 && <div className="batch-strip" aria-label="Outputs from this run">{batch.map(result =>
          <ResultTile key={result.id} result={result} cacheMb={studio.settings.cacheMb} favorite={studio.favorites.includes(result.id)} selected={result.id === studio.selected!.id} onClick={() => studio.setSelected(result)} />)}</div>}
      </div>
      {filmstrip && <Filmstrip studio={studio} />}
      <Composer studio={studio} onInspector={onInspector} />
    </section>
    {inspectorOpen && <button type="button" tabIndex={-1} className="drawer-scrim" aria-label="Close generation controls" onClick={onInspector} />}
    <Inspector studio={studio} onClose={onInspector} />
  </main>;
}
