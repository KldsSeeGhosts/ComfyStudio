import { useEffect, useState } from 'react';
import { Check, Database, FolderOpen, HardDrive, Network, Play, Plus, Power, RotateCcw, Search, Server, ShieldCheck, Square, Trash2 } from 'lucide-react';
import { Button, bytesLabel, Dialog, IconButton, shortcut } from './components';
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
  return <main className="server-page"><header className="page-actions"><p className="count-line">{studio.settings.demo ? 'Simulated hardware, no server is contacted' : studio.profile.name}</p>
    <Button onClick={() => void studio.testConnection()}><RotateCcw size={15} /> Test connection</Button></header>
    <div className="server-layout"><section className="server-connection panel"><header><Network size={19} /><h2>Connection</h2><span className={`connection-label ${studio.connection}`}>{studio.settings.demo ? 'Demo' : studio.connection}</span></header>
      <form onSubmit={event => { event.preventDefault(); studio.saveProfile(name, url); if (url.replace(/\/$/, '') === studio.profile.url) void studio.testConnection(); }}>
        <label>Connection name<input value={name} onChange={event => setName(event.target.value)} placeholder="My server" required /></label>
        <label>ComfyUI server URL<input type="url" value={url} onChange={event => setUrl(event.target.value)} placeholder="http://127.0.0.1:8188" required /></label>
        <p className="form-help">Enter your ComfyUI address, usually on port 8188. Tailscale hostnames and HTTPS reverse-proxy paths are supported. No server is contacted until an address is saved.</p>
        <p className="form-help">Use a trusted private network or an authenticated HTTPS proxy. ComfyUI and the optional file helper do not add multi-user isolation.</p>
        <Button type="submit" className="primary"><Check size={15} /> Save and connect</Button>
      </form>
      <div className="connection-checks"><div><span className={`status-dot ${navigator.onLine ? 'connected' : 'offline'}`} />Device network<span>{navigator.onLine ? 'Online' : 'Offline'}</span></div>
        <div><span className={`status-dot ${studio.portOpen === true ? 'connected' : studio.portOpen === false ? 'offline' : 'neutral'}`} />Server port<span>{studio.portOpen === null ? 'Not tested' : studio.portOpen ? 'Reachable' : 'Unreachable'}</span></div>
        <div><span className={`status-dot ${studio.connection}`} />ComfyUI API<span>{studio.connection === 'connected' ? 'Responding' : studio.connection === 'denied' ? 'Access denied' : 'Unavailable'}</span></div></div>
      <div className="privacy-note"><ShieldCheck size={17} /><p>No cloud account. No model uploads. Your connection stays on the tailnet when you use a tailnet-only server.</p></div>
    </section>
    {!studio.settings.demo && <ServicePanel studio={studio} />}
    <section className="server-hardware panel"><header><HardDrive size={19} /><h2>{studio.stats ? 'Server hardware' : 'Waiting for the server'}</h2></header>
      {device ? <><strong className="device-name">{device.name}</strong><span className="last-reported">{studio.settings.demo ? 'Simulated, no actual GPU is used' : studio.connection === 'connected' ? 'Reported by ComfyUI' : 'Last reported before disconnect'}</span>
        <div className="hardware-memory"><span>GPU memory</span><strong>{bytesLabel(used)} <small>/ {bytesLabel(device.vram_total)}</small></strong></div>
        <div className="memory-bar"><span style={{ width: `${device.vram_total ? used / device.vram_total * 100 : 0}%` }} /></div>
        <dl><div><dt>System memory</dt><dd>{bytesLabel(studio.stats?.system?.ram_total ?? 0)}</dd></div>
          <div><dt>ComfyUI</dt><dd>{studio.stats?.system?.comfyui_version ?? 'Version not reported'}</dd></div>
          <div><dt>Python</dt><dd>{studio.stats?.system?.python_version?.split(' ')[0] ?? 'Not reported'}</dd></div>
          <div><dt>Node types</dt><dd>{Object.keys(studio.definitions).length}</dd></div></dl></>
        : <div className="hardware-empty"><Server size={30} /><p>Connect to see the GPU, memory and installed node types.</p><small>Nothing is installed by this client.</small></div>}
      <div className="server-tools"><Button disabled={studio.connection !== 'connected'} onClick={() => void studio.loadServerWorkflows()}><FolderOpen size={15} /> Load saved workflows</Button>
        <Button disabled={studio.connection !== 'connected'} onClick={() => void studio.refresh()}><Database size={15} /> Import server history</Button></div>
    </section>
    <section className="model-browser panel"><header><FolderOpen size={19} /><h2>Models on the server</h2><span>{models.length} files</span></header>
      <div className="model-filters"><select aria-label="Model folder" value={folder} onChange={event => setFolder(event.target.value)}>
        {(folders.length ? folders : ['checkpoints']).map(value => <option key={value} value={value}>{value.replace(/_/g, ' ')}</option>)}</select>
        <label className="search-input"><Search size={15} /><input aria-label="Search models" placeholder="Find a model" value={search} onChange={event => setSearch(event.target.value)} /></label></div>
      {modelError && <p className="inline-notice warning">{modelError}</p>}
      <div className="model-list">{models.filter(model => model.toLowerCase().includes(search.toLowerCase())).map(model => <div key={model}><span className="model-extension">{model.split('.').pop()}</span><strong>{model}</strong><span>Server file</span></div>)}
        {!models.length && <p>{loading ? 'Reading server model folders…' : studio.connection !== 'connected' ? 'Connect to browse your models.' : 'No models in this folder.'}</p>}</div>
      <p className="form-help">These files stay on the desktop. ComfyStudio does not download, install or modify models.</p>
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
  return <section className="server-service panel"><header><Power size={19} /><h2>ComfyUI service</h2>
    <span className={`connection-label ${status.tone}`}>{status.label}</span></header>
    {studio.serviceReady && <div className="service-actions">
      {state !== 'active' && <Button className="primary" disabled={Boolean(busy)} onClick={() => studio.requestService('start')}><Play size={14} /> Start</Button>}
      <Button disabled={Boolean(busy)} onClick={() => studio.requestService('restart')}><RotateCcw size={14} /> Restart</Button>
      {state !== 'inactive' && <Button disabled={Boolean(busy)} onClick={() => studio.requestService('stop')}><Square size={13} /> Stop</Button>}
      {state === 'error' && <Button disabled={Boolean(busy)} onClick={studio.checkService}>Check again</Button>}
    </div>}
    {message && <p className="inline-notice warning">{message}</p>}
    <form onSubmit={event => { event.preventDefault(); studio.saveService(ssh, unit); }}>
      <div className="service-fields"><label>SSH host<input value={ssh} onChange={event => setSsh(event.target.value)} placeholder="myserver or me@myserver"
        autoCapitalize="off" autoCorrect="off" spellCheck={false} /></label>
        <label>Service<input value={unit} onChange={event => setUnit(event.target.value)} placeholder="comfyui.service"
          autoCapitalize="off" autoCorrect="off" spellCheck={false} /></label></div>
      <p className="form-help">Runs <code>systemctl --user</code> on the server with your SSH keys and config. Nothing else is run, and no password is stored.
        For ComfyUI on this Windows PC, enter <code>local</code> as the host and the full path of its launcher, such as <code>D:\AiStack\ComfyUI\run_comfyui.bat</code>.</p>
      <Button type="submit" disabled={!changed}><Check size={15} /> Save</Button>
    </form>
  </section>;
}

const OUTPUT_OPTIONS: { mode: OutputMode; title: string; note: string }[] = [
  { mode: 'workflow', title: 'Follow each workflow', note: 'Use the workflow’s own Save Image and Preview Image nodes.' },
  { mode: 'save', title: 'Always save', note: 'Preview Image nodes become Save Image. Files go to ComfyUI’s output folder, under ComfyStudio.' },
  { mode: 'preview', title: 'Preview only', note: 'Save Image nodes become Preview Image. Images are temporary and cleared when ComfyUI restarts.' },
];

export function SettingsView({ studio }: { studio: Studio }) {
  const [clear, setClear] = useState(false);
  const [size, setSize] = useState<number | null>(null);
  useEffect(() => { void trimCache(studio.settings.cacheMb).then(setSize).catch(() => setSize(null)); }, [studio.settings.cacheMb]);
  return <main className="settings-page">
    <section className="settings-section"><header><h2>Connections</h2><p>Saved on this device. Credentials are never stored in URLs.</p></header>
      <div className="profiles">{studio.settings.profiles.map(profile => <div key={profile.id} className="profile-row">
        <label><input type="radio" name="profile" checked={profile.id === studio.settings.activeProfile} onChange={() => studio.setSettings(current => ({ ...current, activeProfile: profile.id, demo: false }))} />
          <span><strong>{profile.name}</strong><small>{profile.url}</small></span></label>
        <Button onClick={() => { studio.setSettings(current => ({ ...current, activeProfile: profile.id })); studio.setPage('server'); }}>Edit</Button>
        <IconButton title="Remove connection profile" disabled={studio.settings.profiles.length <= 1} onClick={() => studio.setSettings(current => {
          const profiles = current.profiles.filter(item => item.id !== profile.id);
          return { ...current, profiles, activeProfile: current.activeProfile === profile.id ? profiles[0].id : current.activeProfile };
        })}><Trash2 size={15} /></IconButton>
      </div>)}</div>
      <Button onClick={() => {
        const profile = { id: crypto.randomUUID(), name: 'New connection', url: 'http://127.0.0.1:8188' };
        studio.setSettings(current => ({ ...current, profiles: [...current.profiles, profile], activeProfile: profile.id, demo: false }));
        studio.setPage('server');
      }}><Plus size={14} /> Add connection</Button>
    </section>
    <section className="settings-section"><header><h2>Appearance</h2><p>Light or dark, or follow your Mac. The moon and sun button in the toolbar switches between them.</p></header>
      <div className="theme-options" role="group" aria-label="Appearance">{(['system', 'light', 'dark'] as const).map(theme => <button type="button" key={theme}
        aria-pressed={(studio.settings.theme ?? 'system') === theme} onClick={() => studio.setSettings(current => ({ ...current, theme }))}>
        {theme === 'system' ? 'Match system' : theme === 'light' ? 'Light' : 'Dark'}</button>)}</div>
    </section>
    <section className="settings-section"><header><h2>Tag suggestions</h2><p>Suggests Danbooru tags as you type in prompt fields. The list comes from the Autocomplete-Plus node on your server, so nothing is downloaded from the internet.</p></header>
      <div className="tag-settings">
        <label className="demo-toggle"><input type="checkbox" checked={studio.settings.tagSuggestions !== false}
          onChange={event => studio.setSettings(current => ({ ...current, tagSuggestions: event.target.checked }))} /> Suggest tags</label>
        <div className="cache-settings"><label>Write tags with<select value={studio.settings.tagStyle ?? 'spaces'} onChange={event => studio.setSettings(current => ({ ...current, tagStyle: event.target.value as 'spaces' | 'underscores' }))}>
          <option value="spaces">Spaces (long hair)</option><option value="underscores">Underscores (long_hair)</option></select></label></div>
        <p className="form-help">{studio.settings.tagSuggestions === false ? 'Suggestions are off.'
          : studio.settings.demo ? 'Suggestions are off in the demo workspace.'
          : studio.tags.status === 'ready' ? `${studio.tags.tags.length.toLocaleString()} tags loaded from ${studio.profile.name}.`
          : studio.tags.status === 'loading' ? 'Loading tags from the server…'
          : studio.tags.status === 'missing' ? 'This server has no tag list. Install ComfyUI-Autocomplete-Plus with ComfyUI Manager, restart ComfyUI, then check again.'
          : studio.tags.status === 'error' ? `Tags could not be loaded: ${studio.tags.message}`
          : 'Connect to your server to load tags.'}</p>
        {(studio.tags.status === 'missing' || studio.tags.status === 'error') && <Button onClick={studio.reloadTags}>Check again</Button>}
      </div>
    </section>
    <section className="settings-section"><header><h2>Image outputs</h2><p>Choose whether runs started here keep their images on the server or only preview them. This changes the run, not your workflow files.</p></header>
      <div className="output-settings">
        <div className="profiles" role="radiogroup" aria-label="Image outputs">{OUTPUT_OPTIONS.map(option => <div className="profile-row" key={option.mode}>
          <label><input type="radio" name="output-mode" checked={(studio.settings.outputMode ?? 'workflow') === option.mode}
            onChange={() => studio.setSettings(current => ({ ...current, outputMode: option.mode }))} />
            <span><strong>{option.title}</strong><small>{option.note}</small></span></label></div>)}</div>
        <p className="form-help">{studio.settings.demo ? 'The demo workspace simulates its own results, so this setting does not apply there.'
          : studio.connection !== 'connected' ? 'Connect to your server to check whether it can delete generated images.'
          : studio.helper === 'ready' ? `You can delete images this app generated. The Comfy Studio helper is installed on ${studio.profile.name}.`
          : studio.helper === 'missing' ? 'To delete generated images from this app, install the Comfy Studio helper on the server: copy the comfy-studio-files folder from the app’s server folder into ComfyUI’s custom_nodes folder, then restart ComfyUI.'
          : 'Checking whether the server can delete generated images…'}</p>
        {studio.helper === 'missing' && <Button onClick={() => void studio.testConnection()}>Check again</Button>}
      </div>
    </section>
    <section className="settings-section"><header><h2>Live previews</h2><p>Asks the server to stream frames while an image develops. This applies to runs started here and does not change the server’s own settings.</p></header>
      <div className="cache-settings"><label>Show live previews<button type="button" className="switch" role="switch" aria-checked={studio.livePreview}
        onClick={() => studio.setLivePreview(!studio.livePreview)}><span /><small>{studio.livePreview ? 'On' : 'Off'}</small></button></label>
        <label>Preview style<select disabled={!studio.livePreview} value={studio.settings.previewMethod === 'none' ? 'auto' : studio.settings.previewMethod ?? 'auto'}
          onChange={event => studio.setSettings(current => ({ ...current, previewMethod: event.target.value as PreviewMethod }))}>
          <option value="auto">Automatic</option><option value="taesd">Sharper (TAESD)</option><option value="latent2rgb">Basic colors</option></select></label>
        <span>{studio.livePreview ? 'Sharper previews need the TAESD decoder files on the server. Without them, Automatic uses basic colors.'
          : 'The last finished image stays in view while the next one generates.'}</span></div>
    </section>
    <section className="settings-section"><header><h2>Offline originals</h2><p>Images you view are cached in the app’s local storage. Run records and recipes remain available offline.</p></header>
      <div className="cache-settings"><label>Original cache limit<select value={studio.settings.cacheMb} onChange={event => studio.setSettings(current => ({ ...current, cacheMb: Number(event.target.value) }))}>
        {[64, 128, 256, 512, 1024].map(value => <option key={value} value={value}>{value} MB</option>)}</select></label>
        <span>{size == null ? 'Cache size unavailable' : `${bytesLabel(size)} cached`}</span><Button onClick={() => setClear(true)}><Trash2 size={14} /> Clear cached originals</Button></div>
      {studio.hidden.length > 0 && <Button onClick={() => { studio.setHidden([]); studio.notify('Hidden results restored to the gallery.'); }}>Restore {studio.hidden.length} hidden results</Button>}
    </section>
    <section className="settings-section"><header><h2>Demo workspace</h2><p>Explore the interface using clearly labeled artwork and simulated runs. No server requests, uploads or GPU jobs are made.</p></header>
      <label className="demo-toggle"><input type="checkbox" checked={studio.settings.demo} onChange={event => studio.setSettings(current => ({ ...current, demo: event.target.checked }))} /> Enable demo workspace</label>
    </section>
    <section className="settings-section"><header><h2>Keyboard shortcuts</h2><p>Use Ctrl on Linux and Windows, or ⌘ on macOS.</p></header>
      <div className="shortcut-grid">{[
        ['Generate', '⌘ Enter'], ['Generate four runs', '⌘ Shift Enter'], ['Commands', '⌘ K'], ['Switch workflow', '⌘ O'],
        ['Save workflow or recipe', '⌘ S'], ['Studio / Workflows / Gallery / Server', '⌘ 1–4'], ['Generation controls', '⌘ E'], ['Gallery and queue', '⌘ J'],
        ['Stop a running job', 'Escape'], ['Favorite selected result', 'F'], ['Recall selected recipe', 'R'], ['Shortcut reference', '?'],
      ].map(([label, key]) => <div key={label}><span>{label}</span><kbd>{shortcut(key)}</kbd></div>)}</div>
    </section>
    {clear && <Dialog title="Clear cached originals?" onClose={() => setClear(false)}>
      <div className="dialog-content"><p>This removes cached media from this app only. Your recipes, favorites and server files stay unchanged. Originals will load again when your server is reachable.</p>
        <div className="actions"><Button onClick={() => setClear(false)}>Keep cache</Button><Button className="primary" onClick={() => {
          void clearAssetCache().then(() => { setSize(0); studio.notify('Cached originals cleared. Server files are unchanged.'); }).catch(cause => studio.setError(String(cause)));
          setClear(false);
        }}>Clear local cache</Button></div></div>
    </Dialog>}
  </main>;
}
