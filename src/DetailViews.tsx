import { useState } from 'react';
import {
  ArrowDownToLine, ArrowLeft, ArrowRight, Copy, ImageIcon, Layers3, Pin,
  RotateCcw, Star, Trash2, Workflow as WorkflowIcon, ZoomIn, ZoomOut,
} from 'lucide-react';
import { Button, ControlInput, dateLabel, Dialog, IconButton, Media } from './components';
import { controlsFor, graphLayout, isLink, promptText } from './workflows';
import { exportJson } from './client';
import { DEMO_SERVER } from './demo';
import type { Studio } from './useStudio';
import type { Result, Workflow } from './types';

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
  return <Dialog title={`${workflow.name} graph`} onClose={onClose} wide className="graph-dialog">
    <div className="graph-toolbar"><span className="graph-status"><Layers3 size={15} /> Read-only, {nodes.length} nodes</span>
      <div className="graph-tools">
        <div className="segmented" role="group" aria-label="Graph view"><button type="button" aria-pressed={!json} onClick={() => setJson(false)}>Graph</button><button type="button" aria-pressed={json} onClick={() => setJson(true)}>JSON</button></div>
        <div className="graph-zoom" role="group" aria-label="Graph zoom">
        <IconButton title="Zoom out" onClick={() => setZoom(value => Math.max(.3, value - .1))}><ZoomOut size={16} /></IconButton>
        <span className="num">{Math.round(zoom * 100)}%</span><IconButton title="Zoom in" onClick={() => setZoom(value => Math.min(1.5, value + .1))}><ZoomIn size={16} /></IconButton></div>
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
          {nodes.map(({ id, x, y, node }) => {
            const nodeControls = controls.filter(control => control.nodeId === id);
            return <button type="button" aria-pressed={selected === id} className={`graph-node ${selected === id ? 'selected' : ''} ${studio.progress.state === 'running' && studio.progress.nodeId === id ? 'executing' : ''}`}
            key={id} style={{ left: x, top: y }} onClick={() => setSelected(id)}>
            <header><WorkflowIcon size={14} /><span>#{id}</span><small>{nodeControls.length} control{nodeControls.length === 1 ? '' : 's'}</small></header>
            <strong>{node._meta?.title ?? studio.definitions[node.class_type]?.display_name ?? node.class_type}</strong>
            <small>{node.class_type}</small>
            <div className="node-pins">{nodeControls.filter(control => workflow.pinned.includes(control.id)).map(control => <span key={control.id}><Pin size={10} />{control.label}</span>)}</div>
          </button>;
          })}
        </div>
      </div></div>
      {selected && <aside className="graph-inspector" aria-label="Node inspector"><header><WorkflowIcon size={16} /><span>Node inspector</span></header>
        <h3>{workflow.prompt[selected]._meta?.title ?? workflow.prompt[selected].class_type}</h3><p>Node #{selected}, {workflow.prompt[selected].class_type}</p>
        {active ? controls.filter(control => control.nodeId === selected).map(control => <ControlInput key={control.id} control={control} studio={studio} compact pinnable />)
          : <p>Open this workflow in Studio to edit or pin its controls.</p>}
      </aside>}</>}
    </div>
  </Dialog>;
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
  return <Dialog title="Result details" onClose={onClose} wide className="result-dialog"><div className="result-detail">
    <section className="detail-stage" aria-label="Result image"><Media result={result} cacheMb={studio.settings.cacheMb} />
      <div className="detail-navigation"><IconButton title="Previous result" disabled={index <= 0} onClick={() => onChange(studio.results[index - 1])}><ArrowLeft size={17} /></IconButton>
        <span className="num">{index + 1} of {studio.results.length}</span><IconButton title="Next result" disabled={index >= studio.results.length - 1} onClick={() => onChange(studio.results[index + 1])}><ArrowRight size={17} /></IconButton></div>
    </section>
    <aside className="result-metadata" aria-label="Result metadata"><header><h2>{result.workflow}</h2><small><span>{dateLabel(result.created)}</span>{result.duration != null && <span>, {result.duration.toFixed(1)}s{result.server === DEMO_SERVER ? ' simulated' : ' on the server'}</span>}</small></header>
      <div className="detail-prompt"><header><h3>Prompt</h3><IconButton title="Copy prompt" onClick={() => void copyPrompt()}><Copy size={14} /></IconButton></header><p>{promptText(result.prompt) || 'No text prompt in this workflow.'}</p></div>
      <dl className="metadata-facts"><div><dt>Seed</dt><dd className="num">{seeds.map(control => String(control.value)).join(', ') || 'Not recorded'}</dd></div>
        {result.dimensions && <div><dt>Output size</dt><dd className="num">{result.dimensions.width} × {result.dimensions.height}</dd></div>}
        <div><dt>Output</dt><dd>{result.asset.filename}</dd></div>
        <div><dt>Storage</dt><dd>{result.asset.type === 'temp' ? 'Temporary preview' : result.asset.type === 'output' ? 'Saved in output folder' : result.asset.type}</dd></div>
        <div><dt>Server</dt><dd>{result.server}</dd></div></dl>
      <div className="result-actions"><Button className="primary" onClick={() => { studio.reuse(result); onClose(); }}><RotateCcw size={15} /> Reuse exact settings</Button>
        <Button onClick={() => { studio.reuse(result, true); onClose(); }}>Reuse with a new seed</Button>
        <Button onClick={() => { void studio.referenceFromResult(result); onClose(); }}><ImageIcon size={14} /> Use as reference</Button>
        <div className="actions"><Button onClick={() => void studio.download(result)}><ArrowDownToLine size={14} /> Download</Button>
          <Button aria-pressed={studio.favorites.includes(result.id)} onClick={() => studio.toggleFavorite(result.id)}><Star size={14} fill={studio.favorites.includes(result.id) ? 'currentColor' : 'none'} /> Favorite</Button></div>
        <Button onClick={() => { onClose(); onGraph({ id: `result-${result.id}`, name: result.workflow, source: 'result', prompt: result.prompt, issues: [], pinned: [], updated: result.created }); }}><Layers3 size={14} /> Inspect recorded graph</Button>
        {studio.canDelete(result) && <Button className="danger" onClick={() => onDelete(result)}><Trash2 size={14} /> Delete from server</Button>}
      </div>
      <details className="recorded-inputs"><summary>All recorded inputs <span>{controls.length}</span></summary>{controls.map(control => <div key={control.id}><span>{control.label}<small>#{control.nodeId}</small></span><p>{String(control.value)}</p></div>)}</details>
      <button type="button" className="remove-result" onClick={() => { studio.hideResult(result.id); onClose(); }}><Trash2 size={13} /> Remove from this device</button>
      <small className="local-note">{studio.canDelete(result) ? 'Remove hides this image on this device only. Delete removes the file from the server.'
        : result.byStudio && studio.helper === 'missing' ? 'To delete files from here, install the Comfy Studio helper on the server. See Settings, Image outputs.'
        : 'Never deletes the original on your server.'}</small>
    </aside>
  </div></Dialog>;
}
