import { useEffect, useId, useState } from 'react';
import { Check, Database, FolderOpen, HardDrive, Monitor, Network, Palette, Play, Plus, Power, RotateCcw, Search, Server, ShieldCheck, SlidersHorizontal, Square, Trash2 } from 'lucide-react';
import { Button, bytesLabel, Dialog, IconButton, shortcut, useMediaQuery } from './components';
import { request } from './client';
import { clearAssetCache, trimCache } from './cache';
import type { Studio } from './useStudio';
import type { OutputMode, PreviewMethod, ServiceState } from './types';

export function ServerView({ studio }: { studio: Studio }) {
  const [name, setName] = useState(studio.profile.name);
  const [url, setUrl] = useState(studio.profile.url);
  const [folders, setFolders] = useState<string[]>([]);
  const [folder, setFolder] = useState('checkpoints');
  const [models, setModels] = useState<string[]>([]);
  const [search, setSearch] = useState('');
  const [modelError, setModelError] = useState('');
  const [loading, setLoading] = useState(false);
  useEffect(() => { setName(studio.profile.name); setUrl(studio.profile.url); }, [studio.profile]);
  useEffect(() => {
    if (studio.connection !== 'connected') return;
    if (studio.settings.demo) { setFolders(['checkpoints', 'loras']); setModels(['demo-model.safetensors']); return; }
    let disposed = false;
    void request<string[]>(studio.server, '/models').then(values => {
      if (!disposed) { setFolders(values); setFolder(current => values.includes(current) ? current : values[0] ?? 'checkpoints'); }
    }).catch(cause => { if (!disposed) setModelError(String(cause)); });
    return () => { disposed = true; };
  }, [studio.server, studio.connection, studio.settings.demo]);
  useEffect(() => {
    if (studio.connection !== 'connected' || studio.settings.demo) return;
    let disposed = false;
    setLoading(true); setModelError(''); setModels([]);
    void request<string[]>(studio.server, `/models/${folder}`).then(values => { if (!disposed) setModels(values); })
      .catch(cause => { if (!disposed) setModelError(String(cause)); })
      .finally(() => { if (!disposed) setLoading(false); });
    return () => { disposed = true; };
  }, [folder, studio.server, studio.connection, studio.settings.demo]);
  const device = studio.stats?.devices?.[0];
  const used = device ? device.vram_total - device.vram_free : 0;
  const visibleModels = models.filter(model => model.toLowerCase().includes(search.toLowerCase()));
  const connectionLabel = studio.settings.demo ? 'Demo workspace' : studio.connection === 'connected' ? 'Connected'
    : studio.connection === 'connecting' ? 'Connecting' : studio.connection === 'denied' ? 'Access denied' : 'Offline';
  return <main className="server-page">
    <div className="server-layout">
    <header className="server-page-header">
      <div><h1>{studio.settings.demo ? 'Demo server' : studio.profile.name}</h1>
        <p><span className={`status-dot ${studio.connection}`} />{connectionLabel}
          {studio.settings.demo && <span className="server-demo-note">Simulated hardware, no server is contacted</span>}</p></div>
      <Button onClick={() => void studio.testConnection()}><RotateCcw size={14} /> Test connection</Button>
    </header>
    <section className="server-section"><header><Network size={16} /><h2>Connection</h2></header>
      <form className="settings-group" onSubmit={event => { event.preventDefault(); studio.saveProfile(name, url); if (url.replace(/\/$/, '') === studio.profile.url) void studio.testConnection(); }}>
        <label className="settings-row settings-field-row"><span>Connection name</span><input value={name} onChange={event => setName(event.target.value)} placeholder="My server" required /></label>
        <label className="settings-row settings-field-row"><span>ComfyUI server URL</span><input type="url" value={url} onChange={event => setUrl(event.target.value)} placeholder="http://127.0.0.1:8188" required /></label>
        <div className="settings-row settings-row-note"><div className="settings-note">
          <p>Enter your ComfyUI address, usually on port 8188. Tailscale hostnames and HTTPS reverse-proxy paths are supported. No server is contacted until an address is saved.</p>
          <p>Use a trusted private network or an authenticated HTTPS proxy. ComfyUI and the optional file helper do not add multi-user isolation.</p>
        </div></div>
        <div className="settings-row settings-row-actions"><Button type="submit" className="primary"><Check size={14} /> Save and connect</Button></div>
        <div className="settings-row server-check"><span>Device network</span><span><i className={`status-dot ${navigator.onLine ? 'connected' : 'offline'}`} />{navigator.onLine ? 'Online' : 'Offline'}</span></div>
        <div className="settings-row server-check"><span>Server port</span><span><i className={`status-dot ${studio.portOpen === true ? 'connected' : studio.portOpen === false ? 'offline' : 'neutral'}`} />{studio.portOpen === null ? 'Not tested' : studio.portOpen ? 'Reachable' : 'Unreachable'}</span></div>
        <div className="settings-row server-check"><span>ComfyUI API</span><span><i className={`status-dot ${studio.connection}`} />{studio.connection === 'connected' ? 'Responding' : studio.connection === 'denied' ? 'Access denied' : 'Unavailable'}</span></div>
        <div className="settings-row settings-row-note server-privacy"><ShieldCheck size={16} /><p className="settings-note">No cloud account or model uploads. Your connection stays on the tailnet when you use a tailnet-only server.</p></div>
      </form>
    </section>
    {!studio.settings.demo && <ServicePanel studio={studio} />}
    <section className="server-section server-hardware"><header><HardDrive size={16} /><h2>Hardware</h2></header>
      {device ? <dl className="settings-group">
        <div className="settings-row server-device"><dt>Device</dt><dd><strong>{device.name}</strong><small>{studio.settings.demo ? 'Simulated, no actual GPU is used' : studio.connection === 'connected' ? 'Reported by ComfyUI' : 'Last reported before disconnect'}</small></dd></div>
        <div className="settings-row server-memory-usage"><dt>GPU memory</dt><dd className="num">{bytesLabel(used)} <span>/ {bytesLabel(device.vram_total)}</span></dd>
          <div className="server-memory-bar" role="meter" aria-label="GPU memory used" aria-valuemin={0} aria-valuemax={device.vram_total} aria-valuenow={used} aria-valuetext={`${bytesLabel(used)} of ${bytesLabel(device.vram_total)}`}>
            <span style={{ width: `${device.vram_total ? used / device.vram_total * 100 : 0}%` }} /></div></div>
        <div className="settings-row"><dt>System memory</dt><dd className="num">{bytesLabel(studio.stats?.system?.ram_total ?? 0)}</dd></div>
        <div className="settings-row"><dt>ComfyUI</dt><dd>{studio.stats?.system?.comfyui_version ?? 'Version not reported'}</dd></div>
        <div className="settings-row"><dt>Python</dt><dd>{studio.stats?.system?.python_version?.split(' ')[0] ?? 'Not reported'}</dd></div>
        <div className="settings-row"><dt>Node types</dt><dd className="num">{Object.keys(studio.definitions).length}</dd></div>
      </dl> : <div className="settings-group"><div className="server-hardware-empty"><Server size={24} /><div><h3>Waiting for the server</h3><p>Connect to see the GPU, memory and installed node types.</p><small>Nothing is installed by this client.</small></div></div></div>}
      <div className="server-tools"><Button disabled={studio.connection !== 'connected'} onClick={() => void studio.loadServerWorkflows()}><FolderOpen size={15} /> Load saved workflows</Button>
        <Button disabled={studio.connection !== 'connected'} onClick={() => void studio.refresh()}><Database size={15} /> Import server history</Button></div>
    </section>
    <section className="server-section server-models"><header><FolderOpen size={16} /><h2>Models</h2><span className="num">{models.length} {models.length === 1 ? 'file' : 'files'}</span></header>
      <div className="settings-group"><div className="settings-row server-model-filters"><select aria-label="Model folder" value={folder} onChange={event => setFolder(event.target.value)}>
        {(folders.length ? folders : ['checkpoints']).map(value => <option key={value} value={value}>{value.replace(/_/g, ' ')}</option>)}</select>
        <label className="search-input"><Search size={15} /><input aria-label="Search models" placeholder="Find a model" value={search} onChange={event => setSearch(event.target.value)} /></label></div>
      {modelError && <div className="settings-row settings-row-note"><p className="settings-warning" role="status">{modelError}</p></div>}
      <div className="server-model-list">{visibleModels.map(model => <div className="settings-row server-model-row" key={model}><span className="server-model-extension">{model.split('.').pop()}</span><strong>{model}</strong><span>Server file</span></div>)}
        {!visibleModels.length && <p className="server-model-empty">{loading ? 'Reading server model folders…' : studio.connection !== 'connected' ? 'Connect to browse your models.' : models.length ? 'No models match your search.' : 'No models in this folder.'}</p>}</div>
      </div>
      <p className="settings-note server-section-note">These files stay on the desktop. Comfy Studio does not download, install or modify models.</p>
    </section></div>
  </main>;
}

const SERVICE_LABELS: Record<ServiceState, string> = {
  unset: 'Not set up', unknown: 'Checking', active: 'Running', inactive: 'Stopped', activating: 'Starting',
  deactivating: 'Stopping', failed: 'Failed', error: 'Unreachable',
};
const BUSY_LABELS = { start: 'Starting', stop: 'Stopping', restart: 'Restarting', status: 'Checking' };

/** The dot class and label for the server's ComfyUI service. */
export function serviceStatus(studio: Studio) {
  const { state, busy } = studio.service;
  const tone = busy || state === 'activating' || state === 'deactivating' ? 'live'
    : state === 'active' ? 'connected' : state === 'failed' || state === 'error' ? 'offline' : 'neutral';
  return { tone, label: busy ? BUSY_LABELS[busy] : SERVICE_LABELS[state] };
}

function ServicePanel({ studio }: { studio: Studio }) {
  const [ssh, setSsh] = useState(studio.profile.ssh ?? '');
  const [unit, setUnit] = useState(studio.profile.service ?? 'comfyui.service');
  useEffect(() => { setSsh(studio.profile.ssh ?? ''); setUnit(studio.profile.service ?? 'comfyui.service'); }, [studio.profile]);
  const { state, busy, message } = studio.service;
  const status = serviceStatus(studio);
  const changed = ssh.trim() !== (studio.profile.ssh ?? '') || unit.trim() !== (studio.profile.service ?? '');
  return <section className="server-section server-service"><header><Power size={16} /><h2>ComfyUI service</h2>
    <span className="server-service-status"><i className={`status-dot ${status.tone}`} />{status.label}</span></header>
    <form className="settings-group" onSubmit={event => { event.preventDefault(); studio.saveService(ssh, unit); }}>
    {studio.serviceReady && <div className="settings-row service-actions">
      {state !== 'active' && <Button className="primary" disabled={Boolean(busy)} onClick={() => studio.requestService('start')}><Play size={14} /> Start</Button>}
      <Button disabled={Boolean(busy)} onClick={() => studio.requestService('restart')}><RotateCcw size={14} /> Restart</Button>
      {state !== 'inactive' && <Button disabled={Boolean(busy)} onClick={() => studio.requestService('stop')}><Square size={13} /> Stop</Button>}
      {state === 'error' && <Button disabled={Boolean(busy)} onClick={studio.checkService}>Check again</Button>}
    </div>}
    {message && <div className="settings-row settings-row-note"><p className="settings-warning" role="status">{message}</p></div>}
      <label className="settings-row settings-field-row"><span>SSH host</span><input value={ssh} onChange={event => setSsh(event.target.value)} placeholder="myserver or me@myserver"
        autoCapitalize="off" autoCorrect="off" spellCheck={false} /></label>
      <label className="settings-row settings-field-row"><span>Service</span><input value={unit} onChange={event => setUnit(event.target.value)} placeholder="comfyui.service"
        autoCapitalize="off" autoCorrect="off" spellCheck={false} /></label>
      <div className="settings-row settings-row-note"><p className="settings-note">Runs <code>systemctl --user</code> on the server with your SSH keys and config. Nothing else is run, and no password is stored.
        For ComfyUI on this Windows PC, enter <code>local</code> as the host and the full path of its launcher, such as <code>D:\AiStack\ComfyUI\run_comfyui.bat</code>.</p></div>
      <div className="settings-row settings-row-actions"><Button type="submit" disabled={!changed}><Check size={14} /> Save</Button></div>
    </form>
  </section>;
}

const OUTPUT_OPTIONS: { mode: OutputMode; title: string; note: string }[] = [
  { mode: 'workflow', title: 'Follow each workflow', note: 'Use the workflow’s own Save Image and Preview Image nodes.' },
  { mode: 'save', title: 'Always save', note: 'Preview Image nodes become Save Image. Files go to ComfyUI’s output folder, under ComfyStudio.' },
  { mode: 'preview', title: 'Preview only', note: 'Save Image nodes become Preview Image. Images are temporary and cleared when ComfyUI restarts.' },
];

const SETTINGS_CATEGORIES = [
  { id: 'connections', title: 'Connections', icon: Network },
  { id: 'appearance', title: 'Appearance', icon: Palette },
  { id: 'generation', title: 'Generation', icon: SlidersHorizontal },
  { id: 'storage', title: 'Storage', icon: HardDrive },
  { id: 'demo', title: 'Demo', icon: Monitor },
] as const;
type SettingsCategory = typeof SETTINGS_CATEGORIES[number]['id'];

export function SettingsView({ studio, onNavigate }: { studio: Studio; onNavigate?: () => void }) {
  const [category, setCategory] = useState<SettingsCategory>('connections');
  const [clear, setClear] = useState(false);
  const [size, setSize] = useState<number | null>(null);
  const id = useId();
  const narrow = useMediaQuery('(max-width: 599px)');
  useEffect(() => { void trimCache(studio.settings.cacheMb).then(setSize).catch(() => setSize(null)); }, [studio.settings.cacheMb]);
  return <div className="settings-sheet">
    <div className="settings-categories" role="tablist" aria-label="Settings categories" aria-orientation={narrow ? 'horizontal' : 'vertical'}
      onKeyDown={event => {
        const keys = ['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'Home', 'End'];
        if (!keys.includes(event.key)) return;
        event.preventDefault();
        const current = SETTINGS_CATEGORIES.findIndex(item => item.id === category);
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? SETTINGS_CATEGORIES.length - 1
          : (current + (event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? -1 : 1) + SETTINGS_CATEGORIES.length) % SETTINGS_CATEGORIES.length;
        setCategory(SETTINGS_CATEGORIES[next].id);
        event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
      }}>
      {SETTINGS_CATEGORIES.map(item => <button type="button" key={item.id} role="tab" id={`${id}-${item.id}`}
        aria-selected={category === item.id} aria-controls={`${id}-panel`} tabIndex={category === item.id ? 0 : -1}
        onClick={() => setCategory(item.id)}><item.icon size={16} /><span>{item.title}</span></button>)}
    </div>
    <div className="settings-content" role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-${category}`} tabIndex={0} key={category}>
    {category === 'connections' && <section className="settings-section"><header><h2>Connections</h2><p>Saved on this device. Credentials are never stored in URLs.</p></header>
      <div className="settings-group settings-profiles" role="radiogroup" aria-label="Saved connections">{studio.settings.profiles.map(profile => <div key={profile.id} className="settings-row settings-profile-row">
        <label><input type="radio" name="profile" checked={profile.id === studio.settings.activeProfile} onChange={() => studio.setSettings(current => ({ ...current, activeProfile: profile.id, demo: false }))} />
          <span><strong>{profile.name}</strong><small>{profile.url || 'No server address'}</small></span></label>
        <Button onClick={() => { studio.setSettings(current => ({ ...current, activeProfile: profile.id })); studio.setPage('server'); onNavigate?.(); }}>Edit</Button>
        <IconButton title={`Remove ${profile.name} connection profile`} disabled={studio.settings.profiles.length <= 1} onClick={() => studio.setSettings(current => {
          const profiles = current.profiles.filter(item => item.id !== profile.id);
          return { ...current, profiles, activeProfile: current.activeProfile === profile.id ? profiles[0].id : current.activeProfile };
        })}><Trash2 size={15} /></IconButton>
      </div>)}</div>
      <div className="settings-section-actions"><Button onClick={() => {
        const profile = { id: crypto.randomUUID(), name: 'New connection', url: 'http://127.0.0.1:8188' };
        studio.setSettings(current => ({ ...current, profiles: [...current.profiles, profile], activeProfile: profile.id, demo: false }));
        studio.setPage('server');
        onNavigate?.();
      }}><Plus size={14} /> Add connection</Button></div>
    </section>}
    {category === 'appearance' && <section className="settings-section"><header><h2>Appearance</h2><p>Choose light or dark, or follow your system. The moon and sun button in the toolbar switches between them.</p></header>
      <div className="settings-group"><div className="settings-row settings-appearance-row"><span>Appearance</span>
      <div className="segmented" role="group" aria-label="Appearance">{(['system', 'light', 'dark'] as const).map(theme => <button type="button" key={theme}
        aria-pressed={(studio.settings.theme ?? 'system') === theme} onClick={() => studio.setSettings(current => ({ ...current, theme }))}>
        {theme === 'system' ? 'Match system' : theme === 'light' ? 'Light' : 'Dark'}</button>)}</div></div></div>
      <details className="settings-shortcuts"><summary>Keyboard shortcuts</summary><p className="settings-note">Use Ctrl on Linux and Windows, or ⌘ on macOS.</p>
        <div className="settings-group">{[
          ['Generate', '⌘ Enter'], ['Generate four runs', '⌘ Shift Enter'], ['Commands', '⌘ K'], ['Switch workflow', '⌘ O'],
          ['Save workflow or recipe', '⌘ S'], ['Studio / Gallery / Workflows / Server', '⌘ 1–4'], ['Generation controls', '⌘ E'], ['Gallery and queue', '⌘ J'],
          ['Stop a running job', 'Escape'], ['Favorite selected result', 'F'], ['Recall selected recipe', 'R'], ['Shortcut reference', '?'],
        ].map(([label, key]) => <div className="settings-row" key={label}><span>{label}</span><kbd>{shortcut(key)}</kbd></div>)}</div>
      </details>
    </section>}
    {category === 'generation' && <>
    <header className="settings-category-header"><h2>Generation</h2></header>
    <section className="settings-section"><header><h3>Tag suggestions</h3><p>Suggests Danbooru tags as you type in prompt fields. The list comes from the Autocomplete-Plus node on your server, so nothing is downloaded from the internet.</p></header>
      <div className="settings-group">
        <div className="settings-row"><span id={`${id}-suggest-tags`}>Suggest tags</span><button type="button" className="switch" role="switch" aria-labelledby={`${id}-suggest-tags`} aria-checked={studio.settings.tagSuggestions !== false}
          onClick={() => studio.setSettings(current => ({ ...current, tagSuggestions: current.tagSuggestions === false }))}><span /><small>{studio.settings.tagSuggestions !== false ? 'On' : 'Off'}</small></button></div>
        <label className="settings-row settings-select-row"><span>Write tags with</span><select value={studio.settings.tagStyle ?? 'spaces'} onChange={event => studio.setSettings(current => ({ ...current, tagStyle: event.target.value as 'spaces' | 'underscores' }))}>
          <option value="spaces">Spaces (long hair)</option><option value="underscores">Underscores (long_hair)</option></select></label>
        <div className="settings-row settings-row-note"><p className="settings-note" role="status">{studio.settings.tagSuggestions === false ? 'Suggestions are off.'
          : studio.settings.demo ? 'Suggestions are off in the demo workspace.'
          : studio.tags.status === 'ready' ? `${studio.tags.tags.length.toLocaleString()} tags loaded from ${studio.profile.name}.`
          : studio.tags.status === 'loading' ? 'Loading tags from the server…'
          : studio.tags.status === 'missing' ? 'This server has no tag list. Install ComfyUI-Autocomplete-Plus with ComfyUI Manager, restart ComfyUI, then check again.'
          : studio.tags.status === 'error' ? `Tags could not be loaded: ${studio.tags.message}`
          : 'Connect to your server to load tags.'}</p></div>
        {(studio.tags.status === 'missing' || studio.tags.status === 'error') && <div className="settings-row settings-row-actions"><Button onClick={studio.reloadTags}>Check again</Button></div>}
      </div>
    </section>
    <section className="settings-section"><header><h3>Image outputs</h3><p>Choose whether runs started here keep their images on the server or only preview them. This changes the run, not your workflow files.</p></header>
      <div className="settings-group settings-output-options" role="radiogroup" aria-label="Image outputs">{OUTPUT_OPTIONS.map(option => <label className="settings-row settings-radio-row" key={option.mode}>
        <input type="radio" name="output-mode" checked={(studio.settings.outputMode ?? 'workflow') === option.mode}
          onChange={() => studio.setSettings(current => ({ ...current, outputMode: option.mode }))} />
        <span><strong>{option.title}</strong><small>{option.note}</small></span></label>)}</div>
      <p className="settings-note settings-section-note">{studio.settings.demo ? 'The demo workspace simulates its own results, so this setting does not apply there.'
        : studio.connection !== 'connected' ? 'Connect to your server to check whether it can delete generated images.'
        : studio.helper === 'ready' ? `You can delete images this app generated. The Comfy Studio helper is installed on ${studio.profile.name}.`
        : studio.helper === 'missing' ? 'To delete generated images from this app, install the Comfy Studio helper on the server: copy the comfy-studio-files folder from the app’s server folder into ComfyUI’s custom_nodes folder, then restart ComfyUI.'
        : 'Checking whether the server can delete generated images…'}</p>
      {studio.helper === 'missing' && <div className="settings-section-actions"><Button onClick={() => void studio.testConnection()}>Check again</Button></div>}
    </section>
    <section className="settings-section"><header><h3>Live previews</h3><p>Asks the server to stream frames while an image develops. This applies to runs started here and does not change the server’s own settings.</p></header>
      <div className="settings-group"><div className="settings-row"><span id={`${id}-live-previews`}>Show live previews</span><button type="button" className="switch" role="switch" aria-labelledby={`${id}-live-previews`} aria-checked={studio.livePreview}
        onClick={() => studio.setLivePreview(!studio.livePreview)}><span /><small>{studio.livePreview ? 'On' : 'Off'}</small></button></div>
        <label className="settings-row settings-select-row"><span>Preview style</span><select disabled={!studio.livePreview} value={studio.settings.previewMethod === 'none' ? 'auto' : studio.settings.previewMethod ?? 'auto'}
          onChange={event => studio.setSettings(current => ({ ...current, previewMethod: event.target.value as PreviewMethod }))}>
          <option value="auto">Automatic</option><option value="taesd">Sharper (TAESD)</option><option value="latent2rgb">Basic colors</option></select></label>
        <div className="settings-row settings-row-note"><p className="settings-note">{studio.livePreview ? 'Sharper previews need the TAESD decoder files on the server. Without them, Automatic uses basic colors.'
          : 'The last finished image stays in view while the next one generates.'}</p></div></div>
    </section></>}
    {category === 'storage' && <section className="settings-section"><header><h2>Storage</h2><p>Images you view are cached in the app’s local storage. Run records and recipes remain available offline.</p></header>
      <div className="settings-group"><label className="settings-row settings-select-row"><span>Original cache limit</span><select value={studio.settings.cacheMb} onChange={event => studio.setSettings(current => ({ ...current, cacheMb: Number(event.target.value) }))}>
        {[64, 128, 256, 512, 1024].map(value => <option key={value} value={value}>{value} MB</option>)}</select></label>
        <div className="settings-row"><span>Offline originals</span><span className="settings-value num">{size == null ? 'Cache size unavailable' : `${bytesLabel(size)} cached`}</span></div>
        <div className="settings-row settings-row-actions"><Button onClick={() => setClear(true)}><Trash2 size={14} /> Clear cached originals</Button></div>
        {studio.hidden.length > 0 && <div className="settings-row settings-row-actions"><Button onClick={() => { studio.setHidden([]); studio.notify('Hidden results restored to the gallery.'); }}>Restore {studio.hidden.length} hidden results</Button></div>}
      </div>
    </section>}
    {category === 'demo' && <section className="settings-section"><header><h2>Demo workspace</h2><p>Explore the interface using clearly labeled artwork and simulated runs. No server requests, uploads or GPU jobs are made.</p></header>
      <div className="settings-group"><div className="settings-row"><span id={`${id}-demo`}>Enable demo workspace</span><button type="button" className="switch" role="switch" aria-labelledby={`${id}-demo`} aria-checked={studio.settings.demo}
        onClick={() => studio.setSettings(current => ({ ...current, demo: !current.demo }))}><span /><small>{studio.settings.demo ? 'On' : 'Off'}</small></button></div></div>
    </section>}
    </div>
    {clear && <Dialog title="Clear cached originals?" onClose={() => setClear(false)}>
      <div className="dialog-content"><p>This removes cached media from this app only. Your recipes, favorites and server files stay unchanged. Originals will load again when your server is reachable.</p>
        <div className="actions"><Button onClick={() => setClear(false)}>Keep cache</Button><Button className="primary" onClick={() => {
          void clearAssetCache().then(() => { setSize(0); studio.notify('Cached originals cleared. Server files are unchanged.'); }).catch(cause => studio.setError(String(cause)));
          setClear(false);
        }}>Clear local cache</Button></div></div>
    </Dialog>}
  </div>;
}
