import { useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type CSSProperties, type ReactNode } from 'react';
import { AlertCircle, ImageIcon, LoaderCircle, Pin, Upload, Video, X } from 'lucide-react';
import type { Control, Json, Result } from './types';
import { getAsset, getThumbnail } from './client';
import { validateImagePreview } from './thumbnails';
import { DEMO_SERVER } from './demo';
import { humanize } from './workflows';
import { PromptField } from './PromptField';
import type { Studio } from './useStudio';

export const modKey = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl';
export const shortcut = (text: string) => text.replace(/⌘/g, modKey);

const SPARK = 'M60 22C64 48 72 56 98 62 72 68 64 76 60 102 56 76 48 68 22 62 48 56 56 48 60 22Z';
const SPARK_SMALL = 'M98 20C99.5 29 102 31.5 111 33 102 34.5 99.5 37 98 46 96.5 37 94 34.5 85 33 94 31.5 96.5 29 98 20Z';
/** The app icon's spark, drawn in the current text color. */
export function SparkMark({ size = 18, className = '' }: { size?: number; className?: string }) {
  return <svg className={className} width={size} height={size} viewBox="14 14 104 104" aria-hidden="true" focusable="false">
    <path d={SPARK} fill="currentColor" /><path d={SPARK_SMALL} fill="currentColor" /></svg>;
}
/** The full app icon: clay spark on an ink tile. */
export function BrandMark({ size = 34 }: { size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 128 128" aria-hidden="true" focusable="false">
    <rect width="128" height="128" rx="28" fill="#2a2420" /><path d={SPARK} fill="#c8643c" /><path d={SPARK_SMALL} fill="#f4ede1" /></svg>;
}

export function Button({ children, className = '', ...props }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button type="button" className={`button ${className}`} {...props}>{children}</button>;
}
export function IconButton({ children, title, className = '', ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { title: string }) {
  return <button type="button" className={`icon-button ${className}`} title={title} aria-label={title} {...props}>{children}</button>;
}
export function Dialog({ title, children, onClose, wide = false, className = '' }: {
  title: string; children: ReactNode; onClose: () => void; wide?: boolean; className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const previous = useRef<HTMLElement | null>(null);
  useEffect(() => {
    previous.current = document.activeElement as HTMLElement;
    ref.current?.showModal();
    // showModal moves focus to the first control, so a field meant to start focused asks again afterwards.
    ref.current?.querySelector<HTMLElement>('[data-autofocus]')?.focus();
    return () => { ref.current?.close(); previous.current?.focus(); };
  }, []);
  return <dialog ref={ref} className={`dialog ${wide ? 'wide' : ''} ${className}`} onCancel={event => { event.preventDefault(); onClose(); }}
    onClick={event => { if (event.target === ref.current) onClose(); }} aria-label={title}>
    <header><h2>{title}</h2><IconButton title={`Close ${title}`} onClick={onClose}><X size={18} /></IconButton></header>
    {children}
  </dialog>;
}
export function EmptyState({ icon, title, children, action }: { icon: ReactNode; title: string; children: ReactNode; action?: ReactNode }) {
  return <div className="empty-state"><div className="empty-icon">{icon}</div><h2>{title}</h2><p>{children}</p>{action && <div className="actions">{action}</div>}</div>;
}
export function useMediaQuery(query: string) {
  const [matches, setMatches] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const list = matchMedia(query);
    const sync = () => setMatches(list.matches);
    sync(); list.addEventListener('change', sync);
    return () => list.removeEventListener('change', sync);
  }, [query]);
  return matches;
}
export function useAsset(result: Result | null, cacheMb: number, enabled = true, thumbnail = false) {
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const current = useRef<string | null>(null);
  const currentServer = useRef<string | null>(null);
  const show = (next: string | null) => {
    // The old image is released a moment later, after the new one has replaced it on screen.
    const old = current.current;
    if (old) setTimeout(() => URL.revokeObjectURL(old), 1000);
    current.current = next; setUrl(next);
  };
  useEffect(() => {
    setError(null);
    if (!result || !enabled) { show(null); return; }
    if (currentServer.current !== result.server) show(null);
    let disposed = false;
    const controller = new AbortController();
    // The previous image stays up while the next one loads, so switching results never flashes a spinner.
    const load = thumbnail ? getThumbnail : getAsset;
    void load(result.server, result.asset, cacheMb, controller.signal).then(async blob => {
      if (!thumbnail && result.media === 'image') await validateImagePreview(blob, result.server === DEMO_SERVER);
      if (!disposed) {
        currentServer.current = result.server;
        show(URL.createObjectURL(blob));
      }
    }).catch(cause => {
      if (!disposed) {
        show(null);
        setError(cause instanceof Error ? cause.message : 'Original unavailable. Start the server to load this file.');
      }
    });
    return () => { disposed = true; controller.abort(); };
  }, [result?.id, result?.server, result?.media, result?.asset.filename, result?.asset.subfolder, result?.asset.type, result?.asset.revision, cacheMb, enabled, thumbnail]);
  useEffect(() => () => { if (current.current) URL.revokeObjectURL(current.current); }, []);
  return { url: result && enabled && currentServer.current === result.server ? url : null, error };
}
export function Media({ result, cacheMb, thumbnail = false, placeholder }: {
  result: Result; cacheMb: number; thumbnail?: boolean; placeholder?: string;
}) {
  const placeholderRef = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(!thumbnail);
  const enabled = !thumbnail || visible;
  const mediaThumbnail = thumbnail && result.media !== 'image';
  const { url, error } = useAsset(result, cacheMb, enabled && !mediaThumbnail, thumbnail);
  useEffect(() => {
    if (enabled || mediaThumbnail) return;
    if (typeof IntersectionObserver === 'undefined' || !placeholderRef.current) { setVisible(true); return; }
    const observer = new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) { setVisible(true); observer.disconnect(); }
    }, { rootMargin: '200px' });
    observer.observe(placeholderRef.current);
    return () => observer.disconnect();
  }, [enabled, mediaThumbnail]);
  // Downloading a video or audio file just to fill a tile can consume gigabytes.
  if (mediaThumbnail) return <div className="media-placeholder"><Video size={22} /><span>{result.media === 'video' ? 'Video' : 'Audio'}</span></div>;
  // Lazy <img> loading cannot defer the fetch that creates its Blob URL.
  if (!enabled) return <div ref={placeholderRef} className="media-placeholder thumbnail-placeholder"><ImageIcon size={22} /><span>Preview loads when visible</span></div>;
  // A fresh result shows its last preview frame while the original downloads, instead of a spinner.
  if (!url && !error && placeholder) return <img src={placeholder} alt={result.title} draggable={false} />;
  if (error) return <div className="media-placeholder" title={error}><AlertCircle size={24} /><span>{thumbnail ? 'Open original' : error}</span></div>;
  if (!url) return <div className={`media-placeholder ${thumbnail ? 'thumbnail-placeholder' : ''}`}>
    {thumbnail ? <ImageIcon size={22} /> : <LoaderCircle className="spin" size={22} />}<span>{thumbnail ? 'Loading preview' : 'Loading original'}</span></div>;
  if (result.media === 'video') return <video src={url} controls={!thumbnail} muted loop playsInline preload="metadata" aria-label={result.title} />;
  if (result.media === 'audio') return thumbnail ? <div className="media-placeholder"><Video /><span>Audio</span></div> : <audio controls src={url} />;
  return <img src={url} alt={result.title} className={thumbnail ? 'thumbnail-image' : undefined}
    decoding="async" loading="eager" draggable={false} />;
}

const NONE = '__none__';

export function ControlInput({ control, studio, compact = false, pinnable = false, dimension = false }: {
  control: Control; studio: Studio; compact?: boolean; pinnable?: boolean; dimension?: boolean;
}) {
  const uniqueId = useId();
  const id = `control-${control.id}-${uniqueId}`;
  const error = studio.nodeErrors[control.nodeId];
  const update = (value: Json) => studio.changeInput(control.nodeId, control.key, value);
  // A LoRA can be set to None, which leaves its loader node out of runs.
  const optional = control.key === 'lora_name';
  const none = optional && Boolean(studio.active?.bypassed?.includes(control.nodeId));
  const fileRef = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);
  const [jsonDraft, setJsonDraft] = useState(JSON.stringify(control.value));
  const [jsonError, setJsonError] = useState(false);
  useEffect(() => { setJsonDraft(JSON.stringify(control.value)); setJsonError(false); }, [control.value]);
  const upload = async (file?: File) => {
    if (!file) return;
    setUploading(true);
    await studio.uploadReference(file, control.nodeId);
    setUploading(false);
  };
  let input: ReactNode;
  let ranged = false;
  if (control.kind === 'image') input = <div className="image-input" onDragOver={event => event.preventDefault()}
    onDrop={event => {
      event.preventDefault();
      const resultId = event.dataTransfer.getData('application/x-comfy-result');
      const result = studio.results.find(item => item.id === resultId);
      if (result) void studio.referenceFromResult(result);
      else void upload(event.dataTransfer.files[0]);
    }}>
    <input ref={fileRef} type="file" accept="image/*" hidden onChange={event => { void upload(event.target.files?.[0]); event.target.value = ''; }} />
    <button type="button" id={id} onClick={() => fileRef.current?.click()} disabled={uploading || studio.connection !== 'connected' || studio.settings.demo}>
      <span className="image-input-icon">{uploading ? <LoaderCircle className="spin" size={20} /> : control.value ? <ImageIcon size={20} /> : <Upload size={20} />}</span>
      <span className="image-input-name">{uploading ? 'Uploading…' : control.value ? String(control.value) : 'Drop an image or choose a file'}</span>
      <small>Original is uploaded to your ComfyUI server</small>
    </button>
  </div>;
  else if (control.kind === 'select') input = <select id={id} value={none ? NONE : JSON.stringify(control.value)}
    onChange={event => {
      if (optional) studio.setBypassed(control.nodeId, event.target.value === NONE);
      if (event.target.value !== NONE) update(JSON.parse(event.target.value));
    }} aria-invalid={Boolean(error) && !none}>
    {optional && <option value={NONE}>None</option>}
    {!control.options?.some(option => JSON.stringify(option) === JSON.stringify(control.value)) &&
      <option value={JSON.stringify(control.value)}>{String(control.value || 'Choose a model')}</option>}
    {control.options?.map(option => <option key={JSON.stringify(option)} value={JSON.stringify(option)}>{String(option)}</option>)}
  </select>;
  else if (control.kind === 'boolean') input = <button type="button" id={id} className="switch"
    role="switch" aria-checked={Boolean(control.value)} onClick={() => update(!control.value)}><span /><small>{control.value ? 'On' : 'Off'}</small></button>;
  else if (control.kind === 'number') {
    const range = !dimension && control.max != null && control.min != null && control.max <= 8192 && !/seed/.test(control.key);
    ranged = range;
    const fill = range && control.max! > control.min! ? Math.min(100, Math.max(0, (Number(control.value) - control.min!) / (control.max! - control.min!) * 100)) : 0;
    input = <div className={`number-field ${range ? 'with-range' : ''}`}>
      {dimension && <span className="dimension-prefix" aria-hidden="true">{control.key === 'width' ? 'W' : 'H'}</span>}
      {range && <input className="range" type="range" min={control.min} max={control.max} style={{ '--fill': `${fill}%` } as CSSProperties}
        step={control.step ?? (control.key === 'cfg' || control.key === 'denoise' ? 0.05 : 1)}
        value={Number(control.value)} aria-label={`${control.label} slider`}
        onChange={event => update(Number(event.target.value))} />}
      <input type="number" id={id} value={Number(control.value)}
        step={control.step ?? (Number.isInteger(control.value) ? 1 : 0.1)}
        aria-invalid={Boolean(error)} onChange={event => {
          if (event.target.value !== '' && Number.isFinite(event.target.valueAsNumber)) update(event.target.valueAsNumber);
        }} />
    </div>;
  } else if (control.kind === 'json') input = <textarea id={id} className="code-input" value={jsonDraft}
    aria-invalid={jsonError} onChange={event => setJsonDraft(event.target.value)}
    onBlur={() => {
      try { update(JSON.parse(jsonDraft)); setJsonError(false); }
      catch { setJsonError(true); }
    }} />;
  else if (control.group === 'Prompt') input = <PromptField id={id} className={`prompt-input ${control.label === 'Negative prompt' ? 'negative' : ''}`}
    value={String(control.value ?? '')} placeholder={control.label === 'Negative prompt' ? 'What should be left out?' : 'Describe what you want to make…'}
    onChange={update} invalid={Boolean(error)} tags={studio.tags.tags} style={studio.settings.tagStyle ?? 'spaces'} />;
  else input = <input id={id} type="text" value={String(control.value ?? '')} onChange={event => update(event.target.value)}
    aria-invalid={Boolean(error)} />;
  return <div className={`control ${compact ? 'compact' : ''} ${dimension ? 'dimension-control' : ''} ${ranged ? 'ranged' : ''} ${control.group === 'Prompt' || control.kind === 'image' || control.kind === 'json' ? 'stacked' : 'row'} ${control.group === 'Prompt' ? 'prompt-control' : ''} ${control.label === 'Prompt' ? 'positive-prompt' : ''}`} data-control={control.id}>
    <div className="control-label"><label htmlFor={id}>{control.label}</label>
      {pinnable && <IconButton title={studio.active?.pinned.includes(control.id) ? 'Unpin from recipe' : 'Pin to recipe'}
        className={studio.active?.pinned.includes(control.id) ? 'pinned' : ''} onClick={() => studio.togglePin(control.id)}><Pin size={12} /></IconButton>}
    </div>
    {input}
    {error && <small className="field-error">This node has a validation error. Review its inputs.</small>}
    {jsonError && <small className="field-error">Enter valid JSON.</small>}
    {compact && <small className="control-source">{control.nodeTitle} #{control.nodeId}</small>}
  </div>;
}
export function bytesLabel(value: number) {
  return value >= 2 ** 30 ? `${(value / 2 ** 30).toFixed(1)} GB` : `${(value / 2 ** 20).toFixed(0)} MB`;
}
const dateFormatter = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
export function dateLabel(value: number) {
  if (!value) return 'Date unavailable';
  return dateFormatter.format(value);
}
export const pageTitle = (page: string) => humanize(page);
