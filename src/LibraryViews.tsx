import { memo, useDeferredValue, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import {
  ArrowDownToLine, ArrowLeft, ArrowRight, Check, Copy, FileJson, ImageIcon, Layers3, Pin,
  Plus, RotateCcw, Search, Star, Trash2, Upload, Video, Workflow as WorkflowIcon, ZoomIn, ZoomOut,
} from 'lucide-react';
import { Button, ControlInput, dateLabel, Dialog, EmptyState, IconButton, Media } from './components';
import { controlsFor, graphLayout, hasUnsavedEdits, isLink, promptText, workflowProblems } from './workflows';
import { exportJson } from './client';
import { DEMO_SERVER } from './demo';
import type { Studio } from './useStudio';
import type { Result, Workflow } from './types';
import { ResultTile } from './StudioView';
import { useGalleryWindow } from './galleryWindow';

export function GraphView({ studio, workflow, onClose }: { studio: Studio; workflow: Workflow; onClose: () => void }) {
  const [json, setJson] = useState(false);
  const [zoom, setZoom] = useState(.8);
  const [selected, setSelected] = useState<string | null>(null);
  const nodes = graphLayout(workflow.prompt);
  const positions = new Map(nodes.map(node => [node.id, node]));
  const width = Math.max(640, ...nodes.map(node => node.x + 240));
  const height = Math.max(420, ...nodes.map(node => node.y + 112));
  const controls = controlsFor(workflow.prompt, studio.definitions);
  const active = workflow.id === studio.active?.id;
  return <Dialog title={`${workflow.name} graph`} onClose={onClose} wide>
    <div className="graph-toolbar"><span><Layers3 size={15} /> Read-only, {nodes.length} nodes</span>
      <div className="actions"><Button aria-pressed={!json} onClick={() => setJson(false)}>Graph</Button><Button aria-pressed={json} onClick={() => setJson(true)}>JSON</Button>
        <IconButton title="Zoom out" onClick={() => setZoom(value => Math.max(.3, value - .1))}><ZoomOut size={16} /></IconButton>
        <span>{Math.round(zoom * 100)}%</span><IconButton title="Zoom in" onClick={() => setZoom(value => Math.min(1.5, value + .1))}><ZoomIn size={16} /></IconButton>
        <Button onClick={() => void exportJson(workflow.name, workflow.issues.length && workflow.original ? workflow.original : workflow.prompt).catch(cause => studio.setError(String(cause)))}><ArrowDownToLine size={14} /> Export</Button></div>
    </div>
    {workflow.issues.length > 0 && <div className="inline-notice warning">The execution graph is incomplete. The JSON view retains the original editor workflow.</div>}
    <div className="graph-body">{json ? <pre className="json-view">{JSON.stringify(workflow.issues.length && workflow.original ? workflow.original : workflow.prompt, null, 2)}</pre>
      : <><div className="graph-scroll"><div className="graph-canvas" style={{ width: width * zoom, height: height * zoom }}>
        <div className="graph-scale" style={{ width, height, transform: `scale(${zoom})` }}>
          <svg width={width} height={height} className="graph-links" aria-hidden="true">
            {nodes.flatMap(node => Object.entries(node.node.inputs).flatMap(([key, value]) => {
              if (!isLink(value, workflow.prompt)) return [];
              const source = positions.get(value[0]);
              if (!source) return [];
              return <path key={`${node.id}:${key}`} d={`M${source.x + 220},${source.y + 50} C${source.x + 255},${source.y + 50} ${node.x - 40},${node.y + 50} ${node.x},${node.y + 50}`} />;
            }))}
          </svg>
          {nodes.map(({ id, x, y, node }) => <button type="button" className={`graph-node ${selected === id ? 'selected' : ''} ${studio.progress.state === 'running' && studio.progress.nodeId === id ? 'executing' : ''}`}
            key={id} style={{ left: x, top: y }} onClick={() => setSelected(id)}>
            <header><WorkflowIcon size={14} /><span>#{id}</span><small>{controls.filter(control => control.nodeId === id).length} controls</small></header>
            <strong>{node._meta?.title ?? studio.definitions[node.class_type]?.display_name ?? node.class_type}</strong>
            <small>{node.class_type}</small>
            <div className="node-pins">{controls.filter(control => control.nodeId === id && workflow.pinned.includes(control.id)).map(control => <span key={control.id}><Pin size={10} />{control.label}</span>)}</div>
          </button>)}
        </div>
      </div></div>
      {selected && <aside className="graph-inspector"><h3>{workflow.prompt[selected]._meta?.title ?? workflow.prompt[selected].class_type}</h3><p>Node #{selected}</p>
        {active ? controls.filter(control => control.nodeId === selected).map(control => <ControlInput key={control.id} control={control} studio={studio} compact pinnable />)
          : <p>Open this workflow in Studio to edit or pin its controls.</p>}
      </aside>}</>}
    </div>
  </Dialog>;
}

export function WorkflowsView({ studio, onGraph }: { studio: Studio; onGraph: (workflow: Workflow) => void }) {
  const [search, setSearch] = useState('');
  const [selectedId, setSelectedId] = useState(studio.activeId);
  const fileRef = useRef<HTMLInputElement>(null);
  const rows = studio.workflows.filter(workflow => (!workflow.server || workflow.server === studio.server) &&
    workflow.name.toLowerCase().includes(search.toLowerCase()));
  const selected = rows.find(workflow => workflow.id === selectedId) ?? rows[0];
  const problems = selected ? workflowProblems(selected, studio.definitions) : [];
  const controls = selected ? controlsFor(selected.prompt, studio.definitions) : [];
  const video = selected && Object.values(selected.prompt).some(node => /video/i.test(node.class_type));
  return <main className="library-page" onDragOver={event => event.preventDefault()} onDrop={event => {
    event.preventDefault(); const file = event.dataTransfer.files[0]; if (file?.name.endsWith('.json')) void studio.importFile(file);
  }}>
    <header className="page-actions"><p className="count-line">{rows.length} workflow{rows.length === 1 ? '' : 's'} on this device</p>
      <div className="actions"><Button disabled={studio.connection !== 'connected' || studio.importing} onClick={() => void studio.loadServerWorkflows()}>
        <RotateCcw size={15} />{studio.importing ? 'Loading…' : 'Load from server'}</Button>
        <Button className="primary" onClick={() => fileRef.current?.click()}><Plus size={15} /> Import workflow</Button></div>
      <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={event => {
        const file = event.target.files?.[0]; if (file) void studio.importFile(file); event.target.value = '';
      }} />
    </header>
    <div className="workflow-library"><aside className="workflow-list"><label className="search-input"><Search size={15} /><input aria-label="Search workflows" placeholder="Find a workflow" value={search} onChange={event => setSearch(event.target.value)} /></label>
      <div className="workflow-rows">{rows.map(workflow => <button type="button" className={`workflow-row ${selected?.id === workflow.id ? 'selected' : ''}`}
        key={workflow.id} onClick={() => setSelectedId(workflow.id)}><span className="workflow-mark"><WorkflowIcon size={21} /></span>
        <span><strong>{workflow.name}</strong><small><span>{workflow.serverFile ? hasUnsavedEdits(workflow) ? 'edited' : 'on server' : workflow.source}</span><span>{Object.keys(workflow.prompt).length} nodes</span></small></span>
        {workflow.issues.length > 0 ? <span className="review-chip">Needs API export</span> : <Check size={14} />}</button>)}</div>
      <div className="import-hint"><Upload size={19} /><p>Drop a JSON workflow anywhere here.</p><small>API format runs directly. Editor format is checked before conversion.</small></div>
    </aside>
    {selected ? <section className="workflow-detail"><div className="workflow-detail-heading"><div className="large-workflow-mark"><WorkflowIcon size={35} /></div>
      <div><h2>{selected.name}</h2><p>{selected.server === DEMO_SERVER ? 'A demo workflow with simulated results and no GPU jobs.' :
        selected.serverFile?.startsWith('comfy-studio/') ? `A recipe saved on your server${hasUnsavedEdits(selected) ? ', with edits not saved yet' : ''}` : selected.source === 'server' ? `A local copy of your server workflow${hasUnsavedEdits(selected) ? ', with edits not saved yet' : ''}` : selected.source === 'starter' ? 'A starter graph. Choose a checkpoint before running.' : 'Saved on this device'}</p>
        <div className="chips"><span>{video ? <Video size={12} /> : <ImageIcon size={12} />}{video ? 'Video' : 'Image'}</span><span>{Object.keys(selected.prompt).length} nodes</span><span>{controls.length} controls</span></div></div>
    </div>
    <div className="actions">{selected.issues.length > 0 && <Button className="primary" onClick={() => fileRef.current?.click()}><Upload size={15} /> Import API export</Button>}
      <Button className={selected.issues.length ? '' : 'primary'} onClick={() => studio.selectWorkflow(selected)}><SlidersIcon />{selected.issues.length ? 'Inspect in Studio' : 'Open in Studio'}</Button>
      <Button onClick={() => onGraph(selected)}><Layers3 size={15} /> Inspect graph</Button>
      <IconButton title="Export workflow JSON" onClick={() => void exportJson(selected.name, selected.original && selected.issues.length ? selected.original : selected.prompt).catch(cause => studio.setError(String(cause)))}><ArrowDownToLine size={16} /></IconButton>
      <IconButton title="Remove local workflow copy" onClick={() => studio.removeWorkflow(selected.id)}><Trash2 size={16} /></IconButton></div>
    {problems.length > 0 ? <div className="conversion-notes"><h3>{selected.issues.length ? 'Can’t run yet: this editor graph needs API export' : 'Check missing nodes or models before running'}</h3>{problems.map(problem => <p key={problem}>{problem}</p>)}
      {selected.issues.length > 0 && <div className="export-instructions"><strong>Use the original graph without guessing</strong><p>In ComfyUI, enable developer options in Settings, then export this workflow as API format. Import that JSON here. Custom subgraphs are flattened by ComfyUI’s own exporter.</p></div>}
    </div> : <div className="inline-notice success"><Check size={15} />{studio.connection === 'connected' ? 'Graph converted. Its required node types are available on this server.' : 'Graph imported. Connect to check its nodes and models.'}</div>}
    <section className="controls-overview"><header><h3>Recipe controls</h3><p>Prompts, references, image size and sampling are grouped automatically.</p></header>
      {(['Prompt', 'Reference images', 'Image', 'Sampling', 'Other'] as const).map(group => {
        const entries = controls.filter(control => control.group === group);
        if (!entries.length) return null;
        return <div className="control-map-group" key={group}><h4>{group}</h4>{entries.map(control => <div key={control.id} className="control-map-row">
          <span>{control.label}</span><small>{control.nodeTitle} #{control.nodeId}</small><span className="type-label">{control.kind}</span>
          <IconButton title={selected.pinned.includes(control.id) ? 'Unpin control' : 'Pin control'} className={selected.pinned.includes(control.id) ? 'pinned' : ''}
            onClick={() => studio.setWorkflows(items => items.map(workflow => workflow.id === selected.id ? {
              ...workflow, pinned: workflow.pinned.includes(control.id) ? workflow.pinned.filter(id => id !== control.id) : [...workflow.pinned, control.id],
            } : workflow))}><Pin size={13} /></IconButton>
        </div>)}</div>;
      })}
    </section></section> : <EmptyState icon={<FileJson size={36} />} title="Bring your first workflow" action={<Button className="primary" onClick={() => fileRef.current?.click()}>Import JSON</Button>}>
      Load saved workflows from the server or import a ComfyUI JSON file.</EmptyState>}
    </div>
  </main>;
}
function SlidersIcon() {
  return <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6"><path d="M4 6h16M4 12h16M4 18h16M8 3v6M16 9v6M10 15v6" /></svg>;
}

const GalleryCard = memo(function GalleryCard({ result, cacheMb, favorite, onDetail, onFavorite, index, columns, total }: {
  result: Result; cacheMb: number; favorite: boolean; onDetail: (result: Result) => void;
  onFavorite: (id: string) => void; index: number; columns: number; total: number;
}) {
  return <article className="gallery-card" data-gallery-index={index} role="listitem" aria-posinset={index + 1} aria-setsize={total}
    style={{ gridRow: Math.floor(index / columns) + 1, gridColumn: index % columns + 1 }}>
    <ResultTile result={result} cacheMb={cacheMb} favorite={favorite} onClick={() => onDetail(result)} />
    <div className="gallery-caption"><div><p className="caption-prompt" title={result.title}>{result.title}</p>
      <small><span>{result.workflow}</span><span>{dateLabel(result.created)}</span></small></div>
      <IconButton title={favorite ? 'Unfavorite result' : 'Favorite result'} aria-pressed={favorite}
        onClick={() => onFavorite(result.id)}><Star size={14} fill={favorite ? 'currentColor' : 'none'} /></IconButton></div>
  </article>;
});

export function GalleryView({ studio, onDetail }: { studio: Studio; onDetail: (result: Result) => void }) {
  const [search, setSearch] = useState('');
  const [favoriteOnly, setFavoriteOnly] = useState(false);
  const [workflow, setWorkflow] = useState('');
  const [media, setMedia] = useState('');
  const [date, setDate] = useState('all');
  const [size, setSize] = useState(220);
  const [focused, setFocused] = useState<string | null>(null);
  const [focusTarget, setFocusTarget] = useState<number | null>(null);
  const query = useDeferredValue(search.trim().toLowerCase());
  const favorites = useMemo(() => new Set(studio.favorites), [studio.favorites]);
  const searchable = useMemo(() => studio.results.map(result => ({
    result, text: `${result.title} ${result.asset.filename} ${result.workflow}`.toLowerCase(),
  })), [studio.results]);
  const workflowNames = useMemo(() => [...new Set(studio.results.map(result => result.workflow))], [studio.results]);
  const results = useMemo(() => {
    const after = date === 'all' ? 0 : Date.now() - (date === 'day' ? 1 : 7) * 86400000;
    return searchable.filter(({ result, text }) => (!favoriteOnly || favorites.has(result.id)) &&
      (!workflow || result.workflow === workflow) && (!media || result.media === media) &&
      (!after || result.created >= after) && text.includes(query)).map(({ result }) => result);
  }, [searchable, favorites, favoriteOnly, workflow, media, date, query]);
  const { pageRef, gridRef, columns, rows, rowHeight, start, end } = useGalleryWindow(results.length, size,
    JSON.stringify([query, favoriteOnly, workflow, media, date, studio.server]));
  const indices = Array.from({ length: Math.max(0, Math.min(end, results.length) - start) }, (_, index) => start + index);
  // A keyboard user's focused card stays mounted even if they scroll away from it.
  const focusedIndex = focused ? results.findIndex(result => result.id === focused) : -1;
  const pinned = focusTarget ?? focusedIndex;
  if (pinned >= 0 && pinned < results.length && !indices.includes(pinned)) indices.push(pinned);
  indices.sort((a, b) => a - b);
  useLayoutEffect(() => {
    if (focusTarget === null) return;
    const tile = gridRef.current?.querySelector<HTMLButtonElement>(`[data-gallery-index="${focusTarget}"] .result-tile`);
    tile?.focus({ preventScroll: true });
    tile?.scrollIntoView({ block: 'nearest' });
    setFocusTarget(null);
  }, [focusTarget, gridRef]);
  return <main className="gallery-page" ref={pageRef}>
    <div className="gallery-filters"><label className="search-input"><Search size={15} /><input aria-label="Search gallery" placeholder="Search prompts, workflows or filenames" value={search} onChange={event => setSearch(event.target.value)} /></label>
      <Button aria-pressed={favoriteOnly} onClick={() => setFavoriteOnly(!favoriteOnly)}><Star size={14} fill={favoriteOnly ? 'currentColor' : 'none'} /> Favorites</Button>
      <select aria-label="Filter by workflow" value={workflow} onChange={event => setWorkflow(event.target.value)}><option value="">All workflows</option>
        {workflowNames.map(name => <option value={name} key={name}>{name}</option>)}</select>
      <select aria-label="Filter by media" value={media} onChange={event => setMedia(event.target.value)}><option value="">All media</option><option value="image">Images</option><option value="video">Video</option><option value="audio">Audio</option></select>
      <select aria-label="Filter by date" value={date} onChange={event => setDate(event.target.value)}><option value="all">All time</option><option value="day">Past day</option><option value="week">Past week</option></select>
      <label className="tile-size"><ImageIcon size={14} /><input type="range" min={160} max={360} step={20} aria-label="Gallery tile size" value={size} onChange={event => setSize(Number(event.target.value))} /></label>
      <Button disabled={studio.connection !== 'connected'} onClick={() => void studio.refresh()}><RotateCcw size={15} /> Import server history</Button>
    </div>
    <p className="count-line gallery-count">{results.length} {studio.settings.demo ? 'demo illustration' : 'result'}{results.length === 1 ? '' : 's'}
      {results.length !== studio.results.length ? ` of ${studio.results.length}` : ''}</p>
    {results.length ? <div className="gallery-grid" ref={gridRef} role="list" aria-label={`${results.length} gallery results`}
      style={{ '--columns': columns, '--row-height': `${rowHeight}px`, '--rows': rows } as CSSProperties}
      onFocusCapture={event => {
        const card = (event.target as HTMLElement).closest<HTMLElement>('[data-gallery-index]');
        if (card) setFocused(results[Number(card.dataset.galleryIndex)]?.id ?? null);
      }}
      onBlurCapture={event => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setFocused(null); }}
      onKeyDown={event => {
        if (!(event.target as HTMLElement).classList.contains('result-tile')) return;
        const index = Number((event.target as HTMLElement).closest<HTMLElement>('[data-gallery-index]')?.dataset.galleryIndex);
        const target = ({ ArrowLeft: index - 1, ArrowRight: index + 1, ArrowUp: index - columns, ArrowDown: index + columns,
          Home: 0, End: results.length - 1 } as Record<string, number>)[event.key];
        if (target === undefined || event.altKey || event.metaKey || event.ctrlKey) return;
        event.preventDefault(); setFocusTarget(Math.max(0, Math.min(results.length - 1, target)));
      }}>
      {indices.map(index => <GalleryCard key={`${results[index].server}|${results[index].id}`} result={results[index]}
        index={index} columns={columns} total={results.length} cacheMb={studio.settings.cacheMb} favorite={favorites.has(results[index].id)}
        onDetail={onDetail} onFavorite={studio.toggleFavorite} />)}
    </div>
      : <EmptyState icon={<ImageIcon size={38} />} title={studio.results.length ? 'No results match these filters' : 'Your own contact sheet'}
        action={!studio.results.length ? <Button className="primary" onClick={() => studio.setPage('studio')}>Go to Studio</Button> : <Button onClick={() => { setSearch(''); setFavoriteOnly(false); setWorkflow(''); setMedia(''); setDate('all'); }}>Clear filters</Button>}>
        {studio.results.length ? 'Try a different prompt, workflow or date.' : 'Generate your first image or import existing server history. Originals you view are cached for offline access.'}</EmptyState>}
  </main>;
}

export function ResultDetail({ studio, result, onClose, onChange, onGraph, onDelete }: {
  studio: Studio; result: Result; onClose: () => void; onChange: (result: Result) => void; onGraph: (workflow: Workflow) => void;
  onDelete: (result: Result) => void;
}) {
  const index = studio.results.findIndex(item => item.id === result.id);
  const controls = controlsFor(result.prompt, studio.definitions);
  const seeds = controls.filter(control => /seed/.test(control.key));
  const copyPrompt = async () => {
    try { await navigator.clipboard.writeText(promptText(result.prompt)); studio.notify('Prompt copied.'); }
    catch { studio.setError('Clipboard access is unavailable. Select the prompt text to copy it.'); }
  };
  return <Dialog title="Result details" onClose={onClose} wide><div className="result-detail">
    <section className="detail-stage surround-grey"><Media result={result} cacheMb={studio.settings.cacheMb} />
      <div className="detail-navigation"><IconButton title="Previous result" disabled={index <= 0} onClick={() => onChange(studio.results[index - 1])}><ArrowLeft size={17} /></IconButton>
        <span>{index + 1} of {studio.results.length}</span><IconButton title="Next result" disabled={index >= studio.results.length - 1} onClick={() => onChange(studio.results[index + 1])}><ArrowRight size={17} /></IconButton></div>
    </section>
    <aside className="result-metadata"><header><h2>{result.workflow}</h2><small><span>{dateLabel(result.created)}</span>{result.duration != null && <span>{result.duration.toFixed(1)}s{result.server === DEMO_SERVER ? ' simulated' : ' on the server'}</span>}</small></header>
      <div className="detail-prompt"><header><h3>Prompt</h3><IconButton title="Copy prompt" onClick={() => void copyPrompt()}><Copy size={14} /></IconButton></header><p>{promptText(result.prompt) || 'No text prompt in this workflow.'}</p></div>
      <div className="metadata-facts"><div><span>Seed</span><strong>{seeds.map(control => String(control.value)).join(', ') || 'Not recorded'}</strong></div>
        {result.dimensions && <div><span>Output size</span><strong>{result.dimensions.width} × {result.dimensions.height}</strong></div>}
        <div><span>Output</span><strong>{result.asset.filename}</strong></div>
        <div><span>Storage</span><strong>{result.asset.type === 'temp' ? 'Temporary preview' : result.asset.type === 'output' ? 'Saved in output folder' : result.asset.type}</strong></div>
        <div><span>Server</span><strong>{result.server}</strong></div></div>
      <div className="result-actions"><Button className="primary" onClick={() => { studio.reuse(result); onClose(); }}><RotateCcw size={15} /> Reuse exact settings</Button>
        <Button onClick={() => { studio.reuse(result, true); onClose(); }}>Reuse with a new seed</Button>
        <Button onClick={() => { void studio.referenceFromResult(result); onClose(); }}><ImageIcon size={14} /> Use as reference</Button>
        <div className="actions"><Button onClick={() => void studio.download(result)}><ArrowDownToLine size={14} /> Download</Button>
          <Button aria-pressed={studio.favorites.includes(result.id)} onClick={() => studio.toggleFavorite(result.id)}><Star size={14} fill={studio.favorites.includes(result.id) ? 'currentColor' : 'none'} /> Favorite</Button></div>
        <Button onClick={() => { onClose(); onGraph({ id: `result-${result.id}`, name: result.workflow, source: 'result', prompt: result.prompt, issues: [], pinned: [], updated: result.created }); }}><Layers3 size={14} /> Inspect recorded graph</Button>
        {studio.canDelete(result) && <Button className="danger" onClick={() => onDelete(result)}><Trash2 size={14} /> Delete from server</Button>}
      </div>
      <details className="recorded-inputs"><summary>All recorded inputs <span>{controls.length}</span></summary>{controls.map(control => <div key={control.id}><span>{control.label}<small>#{control.nodeId}</small></span><p>{String(control.value)}</p></div>)}</details>
      <button type="button" className="remove-result" onClick={() => { studio.hideResult(result.id); onClose(); }}><Trash2 size={13} /> Remove from this device’s gallery</button>
      <small className="local-note">{studio.canDelete(result) ? 'Remove hides this image on this device only. Delete removes the file from the server.'
        : result.byStudio && studio.helper === 'missing' ? 'To delete files from here, install the Comfy Studio helper on the server. See Settings, Image outputs.'
        : 'Never deletes the original on your server.'}</small>
    </aside>
  </div></Dialog>;
}
