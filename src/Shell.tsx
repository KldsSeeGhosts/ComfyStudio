import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { AlertCircle, Check, CircleSlash, Images, Settings, Square, WifiOff, Workflow as WorkflowIcon, X } from 'lucide-react';
import { Button, bytesLabel, IconButton, shortcut, SparkMark } from './components';
import { hasUnsavedEdits, promptText } from './workflows';
import type { Studio } from './useStudio';
import type { Page } from './types';

export const NAVIGATION: { id: Page; label: string; key: string }[] = [
  { id: 'studio', label: 'Studio', key: '1' },
  { id: 'gallery', label: 'Gallery', key: '2' },
  { id: 'workflows', label: 'Workflows', key: '3' },
  { id: 'server', label: 'Server', key: '4' },
];
const ICONS: Partial<Record<Page, (props: { size: number }) => React.ReactNode>> = {
  studio: ({ size }) => <SparkMark size={size} />,
  gallery: ({ size }) => <Images size={size} strokeWidth={1.75} />,
  workflows: ({ size }) => <WorkflowIcon size={size} strokeWidth={1.75} />,
};

const percentOf = (studio: Studio) => studio.progress.max ? Math.min(100, Math.round(studio.progress.value / studio.progress.max * 100)) : 0;
export const activeRunCount = (studio: Studio) => studio.queue.queue_running.length + studio.queue.queue_pending.length;

/** The source list: pages, this server's workflows, and the server and settings at the foot. */
export function Sidebar({ studio, onNavigate, onSettings }: { studio: Studio; onNavigate: () => void; onSettings: () => void }) {
  const workflows = studio.workflows.filter(workflow => !workflow.server || workflow.server === studio.server);
  const gpu = studio.stats?.devices?.[0];
  const used = gpu ? gpu.vram_total - gpu.vram_free : 0;
  const demo = studio.settings.demo;
  const state = demo ? 'Simulated, no GPU jobs' : studio.connection === 'connected' ? 'Connected'
    : studio.connection === 'connecting' ? 'Connecting' : studio.connection === 'denied' ? 'Access denied' : 'Not connected';
  const go = (page: Page) => { studio.setPage(page); onNavigate(); };
  const runs = activeRunCount(studio);
  return <nav className="sidebar" aria-label="Main navigation">
    <div className="sidebar-top" data-tauri-drag-region>
      <span className="sidebar-brand" data-tauri-drag-region><SparkMark size={15} />Comfy Studio</span>
    </div>
    <div className="sidebar-scroll">
      <div className="source-list">
        {NAVIGATION.filter(page => ICONS[page.id]).map(page => {
          const Icon = ICONS[page.id]!;
          return <button type="button" key={page.id} className="source-row" aria-current={studio.page === page.id ? 'page' : undefined}
            title={shortcut(`${page.label} (⌘${page.key})`)} onClick={() => go(page.id)}>
            <Icon size={16} /><span>{page.label}</span>
            {page.id === 'studio' && runs > 0 && <small className="source-badge" aria-label={`${runs} in the queue`}>{runs}</small>}
            {page.id === 'gallery' && studio.results.length > 0 && <small className="source-count">{studio.results.length}</small>}
          </button>;
        })}
      </div>
      {workflows.length > 0 && <div className="source-list">
        <h2 className="source-heading">{demo ? 'Demo workflows' : 'Workflows on this server'}</h2>
        {workflows.slice(0, 14).map(workflow => {
          const current = workflow.id === studio.activeId;
          return <button type="button" key={workflow.id} className="source-row workflow-source" aria-current={current ? 'true' : undefined}
            title={workflow.name} onClick={() => { if (!current) studio.selectWorkflow(workflow); else studio.setPage('studio'); onNavigate(); }}>
            <span className="workflow-glyph" aria-hidden="true">{workflow.name.trim().charAt(0).toUpperCase() || 'W'}</span>
            <span>{workflow.name}</span>
            {workflow.issues.length > 0 ? <AlertCircle size={13} className="source-warn" aria-label="Needs API export" />
              : current && studio.unsaved || hasUnsavedEdits(workflow) ? <i className="source-dot" aria-label="Edited, not saved" /> : null}
          </button>;
        })}
        {workflows.length > 14 && <button type="button" className="source-row source-more" onClick={() => go('workflows')}>
          <span>All {workflows.length} workflows</span></button>}
      </div>}
    </div>
    <footer className="sidebar-foot">
      <button type="button" className="server-card" aria-current={studio.page === 'server' ? 'page' : undefined}
        title={shortcut('Server (⌘4)')} onClick={() => go('server')}>
        <i className={`status-dot ${demo ? 'connecting' : studio.connection}`} />
        <span className="server-card-text"><strong>{demo ? 'Demo workspace' : studio.profile.name}</strong>
          <small>{state}</small></span>
        {gpu && studio.connection === 'connected' && !demo && <span className="server-memory" title={`GPU memory ${bytesLabel(used)} of ${bytesLabel(gpu.vram_total)}`}>
          <i style={{ width: `${gpu.vram_total ? used / gpu.vram_total * 100 : 0}%` }} /></span>}
      </button>
      <div className="sidebar-foot-row">
        {demo ? <button type="button" className="demo-exit" onClick={() => studio.setSettings(current => ({ ...current, demo: false }))}>
          <X size={12} /> Leave demo</button> : <span />}
        <IconButton title={shortcut('Settings (⌘,)')} onClick={onSettings}><Settings size={16} strokeWidth={1.75} /></IconButton>
      </div>
    </footer>
  </nav>;
}

/** Runs on the server for this app, with stop and remove. Shown in the activity popover. */
export function QueueList({ studio }: { studio: Studio }) {
  const rows = [
    ...studio.queue.queue_running.map(item => ({ item, running: true })),
    ...studio.queue.queue_pending.map(item => ({ item, running: false })),
  ];
  const percent = percentOf(studio);
  if (!rows.length && !studio.lostRuns.length) return <p className="queue-empty">Nothing in the queue.</p>;
  return <div className="queue-list">
    {rows.map(({ item, running }, index) =>
      <div className={`queue-row ${running ? 'live' : ''}`} key={item[1]} style={running ? { '--run': `${percent}%` } as CSSProperties : undefined}>
        <span className="queue-number num">{running ? `${percent}%` : index}</span>
        <p title={promptText(item[2])}>{promptText(item[2]) || 'Untitled run'}<small>{running ? 'Running' : 'Waiting'}{studio.settings.demo ? ', simulated' : ''}</small></p>
        <IconButton title={running ? 'Stop this run' : 'Remove waiting run'}
          onClick={() => void studio.cancelRun(item[1], running)}><X size={13} /></IconButton>
      </div>)}
    {studio.lostRuns.map(run => <div className="lost-run" key={run.id}><strong>Run no longer on the server</strong>
      <p>{run.workflow}. The server may have restarted.</p><div className="actions">
        <Button onClick={() => studio.recallLostRun(run)}>Recall recipe</Button>
        <Button className="ghost" onClick={() => studio.dismissLostRun(run.id)}>Dismiss</Button>
      </div></div>)}
  </div>;
}

/** The toolbar's activity view: what the server is doing now, with the queue one click away. */
export function ActivityCapsule({ studio }: { studio: Studio }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const { progress } = studio;
  const running = progress.state === 'running';
  const offline = studio.connection !== 'connected';
  const percent = percentOf(studio);
  const runs = activeRunCount(studio);
  const waiting = studio.queue.queue_pending.length;
  // Stop clears only this session's waiting runs, as Generate's Stop does.
  const mine = studio.queue.queue_pending.filter(item => studio.sessionIds.includes(item[1])).length;
  const name = studio.settings.demo ? 'the demo' : studio.profile.name;
  const text = offline ? studio.connection === 'connecting' ? `Connecting to ${name}` : studio.connection === 'denied' ? 'Access denied' : `Can’t reach ${name}`
    : running ? studio.livePreview ? 'Developing' : 'Generating'
    : progress.state === 'done' ? 'Run complete' : progress.state === 'error' ? 'Run failed'
    : progress.state === 'interrupted' ? 'Run stopped' : progress.state === 'lost' ? 'Run no longer on the server' : 'Ready';
  const detail = offline ? '' : running ? `Step ${progress.value} of ${progress.max || '…'}`
    : progress.duration ? `${progress.duration.toFixed(1)}s ${studio.settings.demo ? 'simulated' : 'on the server'}`
    : studio.settings.demo ? 'Demo, no GPU used' : '';
  const tone = offline || progress.state === 'error' ? 'fault' : running ? 'live'
    : ['interrupted', 'lost'].includes(progress.state) ? 'warn' : progress.state === 'done' ? 'ok' : 'idle';
  const current = studio.queue.queue_running[0]?.[2][progress.nodeId ?? ''] ?? studio.active?.prompt[progress.nodeId ?? ''];
  const icon = offline ? <WifiOff size={13} /> : running ? <SparkMark size={13} className="develop-spark" />
    : tone === 'ok' ? <Check size={13} /> : tone === 'fault' ? <AlertCircle size={13} /> : tone === 'warn' ? <CircleSlash size={13} /> : <i className="activity-idle" />;
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent) => { if (!ref.current?.contains(event.target as Node)) setOpen(false); };
    window.addEventListener('pointerdown', close);
    return () => window.removeEventListener('pointerdown', close);
  }, [open]);
  return <div className="activity" ref={ref} onKeyDown={event => {
    if (event.key === 'Escape' && open) { event.stopPropagation(); setOpen(false); }
  }}>
    <button type="button" className={`activity-capsule tone-${tone}`} aria-expanded={open} aria-haspopup="dialog"
      aria-label={`${text}${detail ? `, ${detail}` : ''}. ${runs} in the queue. Show activity.`} onClick={() => setOpen(value => !value)}>
      <span className="activity-icon">{icon}</span>
      <span className="activity-text"><strong>{text}</strong>{detail && <span>{detail}</span>}</span>
      {runs > 0 && <span className="activity-count num" title={`${runs} in the queue`}>{runs}</span>}
      {running && <span className="activity-progress" style={{ width: `${percent}%` }} />}
    </button>
    <span className="sr-only" role="status" aria-live="polite">{text}{detail ? `, ${detail}` : ''}</span>
    {open && <div className="activity-popover" role="dialog" aria-label="Activity">
      <header><strong>{text}</strong>{detail && <span>{detail}</span>}</header>
      {running && <div className="progress-track" role="progressbar" aria-label="Run progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
        <span style={{ width: `${percent}%` }} /></div>}
      {running && current && <p className="activity-node">{current._meta?.title ?? current.class_type} <span>#{progress.nodeId}</span></p>}
      <h3 className="activity-heading">Queue{runs > 0 && <span>{runs} run{runs === 1 ? '' : 's'}{waiting ? `, ${waiting} waiting` : ''}</span>}</h3>
      <QueueList studio={studio} />
      {running && <div className="activity-actions"><Button onClick={() => { void studio.stopRuns(); setOpen(false); }}>
        <Square size={10} fill="currentColor" /> {mine ? `Stop and clear ${mine} waiting` : 'Stop this run'}</Button></div>}
    </div>}
  </div>;
}
