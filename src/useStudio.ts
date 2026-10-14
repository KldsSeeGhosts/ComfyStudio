import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  DEFAULT_SETTINGS, EMPTY_PROGRESS, EMPTY_QUEUE,
  type ComfyEvent, type History, type Json, type NodeDefinitions, type Page, type Progress,
  type Prompt, type Queue, type Result, type RunRecord, type ServerStats, type ServiceAction, type ServiceState,
  type Settings, type Workflow,
} from './types';
import {
  applyOutputMode, bypassNodes, errorMessage, hasUnsavedEdits, hashPrompt, importWorkflow, patchEditorGraph, resultsFromHistory, runPrompt,
  starterWorkflow, withInput, workflowProblems,
} from './workflows';
import {
  backupPath, listServerFiles, readServerFile, recipeFile, RECIPE_DIR, safeName, workflowFromRecipe,
  WORKFLOW_DIR, writeServerFile,
} from './serverFiles';
import {
  assetKey, deleteServerFile, downloadAsset, fetchHelperStatus, fetchTagCsv, getAsset, native, normalizeServer,
  request, serviceControl, subscribe, uploadImage,
} from './client';
import { readHistory, removeAsset, writeHistory } from './cache';
import {
  addDemoRun, demoDefinitions, demoHistory, demoPreview, demoPrompt, demoQueue, demoStats,
  DEMO_SERVER, finishDemoRun, interruptDemoRun, removeDemoRun, startDemoRun,
} from './demo';
import { parseTagCsv, type Tag } from './tags';

export function usePersisted<T>(key: string, fallback: T) {
  const [value, setValue] = useState<T>(() => {
    try { return JSON.parse(localStorage.getItem(`comfy-studio:${key}`) ?? 'null') ?? fallback; }
    catch { return fallback; }
  });
  useEffect(() => {
    try { localStorage.setItem(`comfy-studio:${key}`, JSON.stringify(value)); }
    catch { /* A full settings store must not crash a running job. */ }
  }, [key, value]);
  return [value, setValue] as const;
}

export function useStudio() {
  const [settings, setSettings] = usePersisted<Settings>('settings', DEFAULT_SETTINGS);
  const [workflows, setWorkflows] = usePersisted<Workflow[]>('workflows', [starterWorkflow()]);
  const [activeId, setActiveId] = usePersisted<string>('active-workflow', 'starter-sdxl');
  const [favorites, setFavorites] = usePersisted<string[]>('favorites', []);
  const [hidden, setHidden] = usePersisted<string[]>('hidden-results', []);
  const [deleted, setDeleted] = usePersisted<string[]>('deleted-results', []);
  const [runJournal, setRunJournal] = usePersisted<Record<string, RunRecord[]>>('runs', {});
  const journalRef = useRef(runJournal);
  journalRef.current = runJournal;
  const [page, setPage] = useState<Page>('studio');
  const [connection, setConnection] = useState<'connecting' | 'connected' | 'offline' | 'denied'>('connecting');
  const [stats, setStats] = useState<ServerStats | null>(null);
  const [definitions, setDefinitions] = useState<NodeDefinitions>({});
  const [history, setHistory] = useState<History>({});
  const [queue, setQueue] = useState<Queue>(EMPTY_QUEUE);
  const [progress, setProgress] = useState<Progress>(EMPTY_PROGRESS);
  const [selected, setSelected] = useState<Result | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [seedMode, setSeedMode] = usePersisted<'random' | 'fixed' | 'increment'>('seed-mode', 'random');
  const [count, setCount] = useState(1);
  const [auto, setAuto] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [importing, setImporting] = useState(false);
  const [nodeErrors, setNodeErrors] = useState<Record<string, string>>({});
  const [portOpen, setPortOpen] = useState<boolean | null>(null);
  const [lastRecipe, setLastRecipe] = useState<Prompt | null>(null);
  const [sessionIds, setSessionIds] = useState<string[]>([]);
  const [retry, setRetry] = useState(0);
  const [tagRetry, setTagRetry] = useState(0);
  const [tagState, setTagState] = useState<{ status: 'off' | 'loading' | 'ready' | 'missing' | 'error'; tags: Tag[]; message?: string }>({ status: 'off', tags: [] });
  const [helper, setHelper] = useState<'unknown' | 'ready' | 'missing'>('unknown');
  const [service, setService] = useState<{ state: ServiceState; busy: ServiceAction | null; message?: string }>({ state: 'unset', busy: null });
  const serviceDenied = useRef(false);
  const tagCache = useRef(new Map<string, Tag[]>());
  const clientId = useRef(crypto.randomUUID());
  const epoch = useRef(0);
  const denied = useRef(false);
  const runningRefresh = useRef(false);
  const profile = settings.profiles.find(item => item.id === settings.activeProfile) ?? settings.profiles[0] ?? DEFAULT_SETTINGS.profiles[0];
  const server = settings.demo ? DEMO_SERVER : profile.url;
  const active = workflows.find(workflow => workflow.id === activeId) ?? workflows[0];
  const effective = settings.demo && active?.source === 'starter'
    ? { ...active, name: 'Light studies (demo)', prompt: { ...demoPrompt(), ...active.prompt,
      '1': demoPrompt()['1'], '2': active.prompt['2'].inputs.text ? active.prompt['2'] : demoPrompt()['2'],
    } } : active;
  const currentServer = useRef(server);
  currentServer.current = server;
  const results = resultsFromHistory(history, server).filter(result => !hidden.includes(result.id) && !deleted.includes(result.id));
  const problems = effective ? workflowProblems(effective, definitions) : [];
  const lostRuns = (runJournal[server] ?? []).filter(run => run.status === 'lost');

  const notify = useCallback((message: string) => {
    setNotice(message);
  }, []);
  useEffect(() => {
    if (!notice) return;
    const timeout = setTimeout(() => setNotice(null), 5000);
    return () => clearTimeout(timeout);
  }, [notice]);

  // The tag list is large and rarely changes, so it loads once per server and stays for the session.
  const tagsEnabled = settings.tagSuggestions !== false && !settings.demo;
  const online = connection === 'connected';
  useEffect(() => {
    const cached = tagCache.current.get(server);
    if (!tagsEnabled) { setTagState({ status: 'off', tags: [] }); return; }
    if (cached) { setTagState({ status: 'ready', tags: cached }); return; }
    if (!online) { setTagState({ status: 'off', tags: [] }); return; }
    let cancelled = false;
    setTagState({ status: 'loading', tags: [] });
    fetchTagCsv(server).then(csv => {
      if (cancelled) return;
      const tags = csv === null ? [] : parseTagCsv(csv);
      if (tags.length) tagCache.current.set(server, tags);
      setTagState({ status: tags.length ? 'ready' : 'missing', tags });
    }).catch(cause => { if (!cancelled) setTagState({ status: 'error', tags: [], message: errorMessage(cause) }); });
    return () => { cancelled = true; };
  }, [tagsEnabled, online, server, tagRetry]);

  // Deleting files needs the helper node on the server. Check for it on connect and on Test connection.
  useEffect(() => {
    if (settings.demo || !online) { setHelper('unknown'); return; }
    let cancelled = false;
    fetchHelperStatus(server).then(ready => { if (!cancelled) setHelper(ready ? 'ready' : 'missing'); })
      .catch(() => { if (!cancelled) setHelper('unknown'); });
    return () => { cancelled = true; };
  }, [online, server, settings.demo, retry]);

  // ComfyUI cannot start itself, so its service is checked and controlled over the user's SSH.
  const serviceReady = !settings.demo && Boolean(profile.ssh && profile.service);
  const checkService = useCallback(async (manual = false) => {
    if (!serviceReady || (serviceDenied.current && !manual)) return;
    try {
      const state = await serviceControl(profile.ssh!, profile.service!, 'status');
      serviceDenied.current = false;
      setService(current => ({ ...current, state: (['active', 'inactive', 'activating', 'deactivating', 'failed'].includes(state) ? state : 'unknown') as ServiceState, message: undefined }));
    } catch (cause) {
      const message = errorMessage(cause);
      // A refused login or unverified host key stops automatic checks until the user asks again.
      if (/refused|host key/i.test(message)) serviceDenied.current = true;
      setService(current => ({ ...current, state: 'error', message }));
    }
  }, [serviceReady, profile.ssh, profile.service]);
  useEffect(() => {
    serviceDenied.current = false;
    setService({ state: serviceReady ? 'unknown' : 'unset', busy: null });
  }, [serviceReady, profile.ssh, profile.service]);
  useEffect(() => {
    if (connection !== 'connecting') void checkService();
  }, [checkService, connection]);

  const refresh = useCallback(async (full = false) => {
    const token = epoch.current;
    if (settings.demo) {
      setStats(demoStats); setDefinitions(demoDefinitions); setQueue(demoQueue()); setHistory(demoHistory());
      setConnection('connected'); return;
    }
    if (denied.current || runningRefresh.current) return;
    runningRefresh.current = true;
    try {
      const nextStats = await request<ServerStats>(server, '/system_stats');
      if (token !== epoch.current) return;
      setStats(nextStats); setPortOpen(true); setConnection('connected');
      const [nextQueue, nextHistory] = await Promise.all([
        request<Queue>(server, '/queue'), request<History>(server, full ? '/history' : '/history?max_items=200'),
      ]);
      if (token !== epoch.current) return;
      const queued = new Set([...nextQueue.queue_running, ...nextQueue.queue_pending].map(run => run[1]));
      const unsettled = (journalRef.current[server] ?? []).filter(run => ['pending', 'running'].includes(run.status));
      for (const run of unsettled) {
        if (!queued.has(run.id) && !nextHistory[run.id]) {
          const exact = await request<History>(server, `/history/${run.id}`);
          Object.assign(nextHistory, exact);
        }
      }
      if (token !== epoch.current) return;
      const runningIds = new Set(nextQueue.queue_running.map(run => run[1]));
      setRunJournal(current => ({ ...current, [server]: (current[server] ?? []).map(run => {
        const completed = nextHistory[run.id];
        if (!completed && !queued.has(run.id) && !['pending', 'running'].includes(run.status)) return run;
        let status: RunRecord['status'] = run.status;
        if (completed) {
          const interrupted = completed.status?.messages?.some(([event]) => event === 'execution_interrupted');
          status = interrupted ? 'interrupted' : completed.status?.status_str === 'error' ? 'failed' : 'succeeded';
        } else if (queued.has(run.id)) status = runningIds.has(run.id) ? 'running' : 'pending';
        else if (Date.now() - run.created > 10000) status = 'lost';
        return { ...run, status };
      }) }));
      setProgress(current => {
        if (!current.promptId || current.state !== 'running') return current;
        const completed = nextHistory[current.promptId];
        if (completed) {
          const state = completed.status?.messages?.some(([event]) => event === 'execution_interrupted')
            ? 'interrupted' : completed.status?.status_str === 'error' ? 'error' : 'done';
          return { ...current, state, nodeId: null, duration: current.started ? (Date.now() - current.started) / 1000 : null };
        }
        if (!queued.has(current.promptId) && current.started && Date.now() - current.started > 10000) {
          return { ...current, state: 'lost', nodeId: null, duration: null };
        }
        return current;
      });
      setQueue(nextQueue);
      setHistory(current => {
        const merged = { ...current, ...nextHistory };
        const ordered = Object.entries(merged).sort((a, b) =>
          Number(b[1].prompt?.[3]?.create_time ?? 0) - Number(a[1].prompt?.[3]?.create_time ?? 0));
        const trimmed = Object.fromEntries(ordered.slice(0, 1000));
        void writeHistory(server, trimmed).catch(() => undefined);
        return trimmed;
      });
      if (full || !Object.keys(definitions).length) {
        const nextDefinitions = await request<NodeDefinitions>(server, '/object_info');
        if (token !== epoch.current) return;
        setDefinitions(nextDefinitions);
        setWorkflows(items => items.map(workflow => {
          if (!workflow.original || !workflow.issues.length || workflow.server && workflow.server !== server) return workflow;
          const converted = importWorkflow(workflow.original, workflow.name, nextDefinitions, workflow.source, workflow.server);
          return { ...converted, id: workflow.id, pinned: workflow.pinned, bypassed: workflow.bypassed, updated: workflow.updated,
            serverFile: workflow.serverFile, syncedHash: workflow.serverFile ? hashPrompt(converted.prompt) : undefined };
        }));
      }
    } catch (cause) {
      if (token !== epoch.current) return;
      const message = errorMessage(cause);
      if (/authentication denied/i.test(message)) {
        denied.current = true; setConnection('denied'); setError(message);
      } else setConnection('offline');
    } finally {
      if (token === epoch.current) runningRefresh.current = false;
    }
  }, [server, settings.demo, definitions, setWorkflows, setRunJournal]);
  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;

  useEffect(() => {
    epoch.current++;
    runningRefresh.current = false; denied.current = false;
    const token = epoch.current;
    setConnection('connecting'); setStats(null); setDefinitions({});
    setHistory({}); setQueue(EMPTY_QUEUE); setProgress(EMPTY_PROGRESS);
    setSelected(null); setPortOpen(null); setNodeErrors({}); setError(null); setSessionIds([]);
    void readHistory(server).then(value => {
      if (token === epoch.current && value && !settings.demo) setHistory(current => ({ ...value, ...current }));
    }).catch(() => undefined);
    void refreshRef.current();
    if (settings.demo) return;
    let stop: (() => void) | undefined;
    let disposed = false;
    const subscriptionAbort = new AbortController();
    let refreshedAt = 0;
    const handler = (event: ComfyEvent) => {
      if (disposed || token !== epoch.current) return;
      const { type, data } = event;
      if (type === 'connection') {
        if (data.state === 'denied') {
          denied.current = true; setConnection('denied');
          setError('Authentication denied. Check the server access policy; automatic retries are stopped.');
        } else if (data.state === 'connected') {
          setConnection('connected'); void refreshRef.current();
        } else setConnection('offline');
      } else if (type === 'execution_start') {
        setProgress({ ...EMPTY_PROGRESS, state: 'running', promptId: String(data.prompt_id), started: Date.now() });
        const id = String(data.prompt_id);
        setQueue(current => {
          const item = current.queue_pending.find(run => run[1] === id);
          return item ? {
            queue_running: [...current.queue_running.filter(run => run[1] !== id), item],
            queue_pending: current.queue_pending.filter(run => run[1] !== id),
          } : current;
        });
        setTimeout(() => { if (!disposed) void refreshRef.current(); }, 200);
      } else if (type === 'executing') {
        setProgress(current => ({ ...current, nodeId: data.node == null ? null : String(data.node),
          promptId: typeof data.prompt_id === 'string' ? data.prompt_id : current.promptId }));
      } else if (type === 'progress') {
        setProgress(current => ({ ...current, state: 'running', value: Number(data.value ?? 0), max: Number(data.max ?? 0),
          nodeId: data.node != null ? String(data.node) : current.nodeId }));
      } else if (type === 'preview' && typeof data.url === 'string') {
        setProgress(current => ({ ...current, frames: [...current.frames, { step: current.value, url: String(data.url) }].slice(-4) }));
      } else if (type === 'execution_success') {
        setProgress(current => ({ ...current, state: 'done', nodeId: null, duration: current.started ? (Date.now() - current.started) / 1000 : null }));
        void refreshRef.current();
      } else if (type === 'execution_error' || type === 'execution_interrupted') {
        setProgress(current => ({ ...current, state: type === 'execution_error' ? 'error' : 'interrupted' }));
        if (type === 'execution_error') setError(`${String(data.node_type ?? 'Workflow')} #${String(data.node_id ?? '')}: ${String(data.exception_message ?? 'Execution failed.')}`);
        void refreshRef.current();
      } else if (['status', 'executed'].includes(type) && Date.now() - refreshedAt > 1000) {
        refreshedAt = Date.now(); void refreshRef.current();
      }
    };
    void subscribe(server, clientId.current, handler, subscriptionAbort.signal).then(cleanup => {
      if (disposed) cleanup(); else stop = cleanup;
    }).catch(cause => { if (!disposed) { setConnection('offline'); setError(errorMessage(cause)); } });
    const interval = setInterval(() => { if (!denied.current) void refreshRef.current(); }, 15000);
    const onFocus = () => { if (!denied.current) void refreshRef.current(); };
    window.addEventListener('focus', onFocus);
    return () => { disposed = true; subscriptionAbort.abort(); stop?.(); clearInterval(interval); window.removeEventListener('focus', onFocus); };
  }, [server, settings.demo, retry]);

  // The last image stays on screen through the next run, so the finished result replaces it directly.
  // A layout effect swaps it in before paint, with no empty frame in between.
  // The finished run is remembered until its result arrives: with Auto, the next run often starts before the
  // history refresh lands, and the result must still be shown then.
  const shownRun = useRef<string | null>(null);
  const awaitingRun = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (progress.state === 'done' && progress.promptId && shownRun.current !== progress.promptId) awaitingRun.current = progress.promptId;
    const id = awaitingRun.current;
    if (!id) return;
    const completed = results.find(result => result.promptId === id);
    if (completed) { shownRun.current = id; awaitingRun.current = null; setSelected(completed); }
  }, [history, progress.state, progress.promptId]);
  // Older settings stored "off" as the preview method itself.
  const livePreview = settings.livePreview !== false && settings.previewMethod !== 'none';
  const setLivePreview = (on: boolean) => setSettings(current => ({
    ...current, livePreview: on, previewMethod: on && current.previewMethod === 'none' ? 'auto' : current.previewMethod,
  }));
  const finishing = progress.state === 'done' && Boolean(progress.promptId) && shownRun.current !== progress.promptId
    && !history[progress.promptId ?? ''];

  // Auto queues the recipe again each time the queue empties, like ComfyUI's instant run mode.
  const autoRun = useRef<string | null>(null);
  useEffect(() => {
    if (!auto) { autoRun.current = null; return; }
    if (['error', 'interrupted', 'lost'].includes(progress.state) || problems.length) { setAuto(false); return; }
    if (submitting || connection !== 'connected' || progress.state === 'running' || queue.queue_pending.length) return;
    if (progress.state !== 'done' && queue.queue_running.length) return;
    const key = progress.promptId ?? 'start';
    if (autoRun.current === key) return;
    autoRun.current = key;
    void generate(undefined, true);
  });

  useEffect(() => {
    if (!settings.demo) return;
    let item: ReturnType<typeof startDemoRun>;
    let step = 0;
    const timer = setInterval(() => {
      if (!item) {
        item = startDemoRun();
        if (!item) return;
        step = 0;
        setQueue(demoQueue());
        setProgress({ ...EMPTY_PROGRESS, state: 'running', promptId: item[1], nodeId: '5', started: Date.now(), max: 28 });
        return;
      }
      if (!demoQueue().queue_running.some(run => run[1] === item![1])) {
        item = undefined; return;
      }
      step++;
      setProgress(current => ({ ...current, value: step,
        frames: step % 3 === 0 ? [...current.frames, { step, url: demoPreview(Math.floor(step / 8)) }] : current.frames }));
      if (step >= 28) {
        finishDemoRun(item);
        setHistory(demoHistory()); setQueue(demoQueue());
        setProgress(current => ({ ...current, state: 'done', duration: 5.6, nodeId: null }));
        item = undefined;
      }
    }, 200);
    return () => { clearInterval(timer); interruptDemoRun(); };
  }, [settings.demo]);

  const selectWorkflow = (workflow: Workflow) => {
    setActiveId(workflow.id); setPage('studio'); setNodeErrors({}); setLastRecipe(null);
  };
  const changeInput = (nodeId: string, key: string, value: Json) => {
    if (!active) return;
    setWorkflows(items => items.map(workflow => workflow.id === active.id
      ? { ...workflow, prompt: withInput(workflow.prompt, nodeId, key, value), updated: Date.now() } : workflow));
    setNodeErrors(current => { const next = { ...current }; delete next[nodeId]; return next; });
  };
  /** Leaves a node out of runs (a LoRA set to None) or puts it back. */
  const setBypassed = (nodeId: string, on: boolean) => {
    if (!active) return;
    setWorkflows(items => items.map(workflow => workflow.id === active.id ? {
      ...workflow, updated: Date.now(),
      bypassed: on ? [...new Set([...(workflow.bypassed ?? []), nodeId])] : (workflow.bypassed ?? []).filter(id => id !== nodeId),
    } : workflow));
    setNodeErrors(current => { const next = { ...current }; delete next[nodeId]; return next; });
  };
  const togglePin = (id: string) => {
    if (!active) return;
    setWorkflows(items => items.map(workflow => workflow.id === active.id ? {
      ...workflow, pinned: workflow.pinned.includes(id) ? workflow.pinned.filter(item => item !== id) : [...workflow.pinned, id],
    } : workflow));
  };
  const importRaw = (value: unknown, name: string) => {
    try {
      const workflow = importWorkflow(value, name, definitions);
      setWorkflows(items => [...items, workflow]); setActiveId(workflow.id);
      setPage('workflows'); notify(workflow.issues.length ? 'Workflow imported. Review the conversion notes before running.' : 'Workflow imported.');
    } catch (cause) { setError(errorMessage(cause)); }
  };
  const importFile = async (file: File) => {
    try { importRaw(JSON.parse(await file.text()), file.name); } catch (cause) { setError(errorMessage(cause)); }
  };
  const loadServerWorkflows = async () => {
    if (settings.demo) { notify('Demo mode has one simulated workflow. Turn it off to load your server workflows.'); return; }
    setImporting(true);
    try {
      const imported: Workflow[] = [];
      for (const file of await listServerFiles(server, WORKFLOW_DIR)) {
        const path = `${WORKFLOW_DIR}/${file}`;
        const workflow = importWorkflow(await readServerFile(server, path), file, definitions, 'server', server);
        imported.push({ ...workflow, id: `server:${server}:${file}`, serverFile: path, syncedHash: hashPrompt(workflow.prompt) });
      }
      let recipes = 0;
      for (const file of await listServerFiles(server, RECIPE_DIR)) {
        const path = `${RECIPE_DIR}/${file}`;
        const recipe = workflowFromRecipe(await readServerFile(server, path), path, server);
        if (recipe) { imported.push(recipe); recipes++; }
      }
      if (server !== currentServer.current) return;
      // Edits that were never saved to the server are not replaced by a reload.
      const keep = new Set(workflows.filter(item => hasUnsavedEdits(item) && imported.some(incoming => incoming.id === item.id)).map(item => item.id));
      const kept = keep.size;
      setWorkflows(items => [
        ...items.filter(workflow => !imported.some(incoming => incoming.id === workflow.id) || keep.has(workflow.id)),
        ...imported.filter(workflow => !keep.has(workflow.id)).map(workflow => {
          const existing = items.find(item => item.id === workflow.id);
          return { ...workflow, pinned: existing?.pinned ?? workflow.pinned, bypassed: existing?.bypassed ?? workflow.bypassed };
        }),
      ]);
      const total = imported.length - recipes;
      notify(`${total} workflow${total === 1 ? '' : 's'}${recipes ? ` and ${recipes} recipe${recipes === 1 ? '' : 's'}` : ''} loaded from the server.${kept ? ` ${kept} with unsaved edits kept as they are.` : ''}`);
      setPage('workflows');
    } catch (cause) { setError(errorMessage(cause)); }
    finally { setImporting(false); }
  };
  /**
   * Writes the active workflow to the server. Only ever called from an explicit Save, and new files
   * are never allowed to replace existing ones. Replacing a ComfyUI workflow saves a backup first.
   */
  const saveToServer = async (mode: 'update' | 'copy' | 'recipe' | 'update-recipe', name: string) => {
    if (!effective || settings.demo || connection !== 'connected') throw new Error('Connect to your server to save there.');
    const label = safeName(name);
    const patch = () => {
      if (!effective.original || effective.issues.length) throw new Error('This workflow has no editor file to write back to. Save it as a recipe instead.');
      const patched = patchEditorGraph(effective.original, effective.prompt, definitions);
      if (!patched.verified) throw new Error('This workflow cannot be written back without risking its layout or settings. Save it as a recipe instead.');
      return patched.graph;
    };
    const track = (workflow: Workflow) => {
      setWorkflows(items => [...items.filter(item => item.id !== workflow.id), workflow]);
      selectWorkflow(workflow);
    };
    if (mode === 'update') {
      const path = effective.serverFile;
      if (!path?.startsWith(`${WORKFLOW_DIR}/`)) throw new Error('This workflow did not come from a server file.');
      const graph = patch();
      await writeServerFile(server, backupPath(path), await readServerFile(server, path), false);
      await writeServerFile(server, path, graph, true);
      setWorkflows(items => items.map(item => item.id === effective.id
        ? { ...item, original: graph, syncedHash: hashPrompt(item.prompt), updated: Date.now() } : item));
      notify(`Updated ${path.slice(WORKFLOW_DIR.length + 1)} on ${profile.name}. The previous version is in comfy-studio/backups.`);
    } else if (mode === 'copy') {
      const path = `${WORKFLOW_DIR}/${label}.json`;
      const graph = patch();
      await writeServerFile(server, path, graph, false);
      track({ ...effective, id: `server:${server}:${label}.json`, name: label, source: 'server', original: graph, server,
        serverFile: path, syncedHash: hashPrompt(effective.prompt), updated: Date.now() });
      notify(`Saved ${label}.json to ${profile.name}. It now appears in ComfyUI.`);
    } else if (mode === 'recipe') {
      const path = `${RECIPE_DIR}/${label}.json`;
      await writeServerFile(server, path, recipeFile(effective, label) as unknown as Json, false);
      track({ id: `recipe:${server}:${path}`, name: label, source: 'preset', prompt: structuredClone(effective.prompt), issues: [],
        pinned: effective.pinned, bypassed: effective.bypassed, updated: Date.now(), server, serverFile: path, syncedHash: hashPrompt(effective.prompt) });
      notify(`Recipe ${label} saved to ${profile.name}.`);
    } else {
      const path = effective.serverFile;
      if (!path?.startsWith(`${RECIPE_DIR}/`)) throw new Error('This is not a server recipe.');
      await writeServerFile(server, path, recipeFile(effective, effective.name) as unknown as Json, true);
      setWorkflows(items => items.map(item => item.id === effective.id
        ? { ...item, syncedHash: hashPrompt(item.prompt), updated: Date.now() } : item));
      notify(`Recipe ${effective.name} updated on ${profile.name}.`);
    }
  };
  const generate = async (overrideCount?: number, quiet = false) => {
    if (!effective || submitting || connection !== 'connected') return;
    if (problems.length) { setPage('workflows'); setError(problems.join('\n')); return; }
    setSubmitting(true); setError(null); setNodeErrors({});
    let submitted = 0;
    const amount = overrideCount ?? count;
    try {
      for (let iteration = 0; iteration < amount; iteration++) {
        const seeded = runPrompt(effective.prompt, seedMode, iteration);
        // The recorded recipe is what actually ran, so bypassed nodes are left out of it too.
        const recipe = bypassNodes(seeded, effective.bypassed, definitions);
        // The output mode only changes what is submitted, never the workflow or the recorded recipe.
        const prompt = settings.demo ? recipe : applyOutputMode(recipe, settings.outputMode ?? 'workflow', effective.name);
        const id = crypto.randomUUID();
        const extra = { studio_workflow: effective.name, create_time: Date.now(), preview_method: livePreview ? settings.previewMethod ?? 'auto' : 'none' };
        let returned: { prompt_id: string };
        if (settings.demo) {
          addDemoRun([Date.now(), id, prompt, extra, ['7']]); returned = { prompt_id: id };
        } else returned = await request<{ prompt_id: string }>(server, '/prompt', 'POST', {
          prompt, client_id: clientId.current, prompt_id: id, extra_data: extra,
        });
        submitted++;
        if (!settings.demo) setRunJournal(current => ({
          ...current, [server]: [
            ...(current[server] ?? []).slice(-99),
            { id: returned.prompt_id, prompt: recipe, workflow: effective.name, created: Date.now(), status: 'pending' },
          ],
        }));
        setSessionIds(items => [...items, returned.prompt_id]);
        setLastRecipe(seeded);
      }
      if (settings.demo) setQueue(demoQueue());
      else void refreshRef.current();
      if (!quiet) notify(`${submitted} ${settings.demo ? 'simulated run' : 'run'}${submitted === 1 ? '' : 's'} added to the queue.`);
    } catch (cause) {
      setAuto(false);
      const message = errorMessage(cause);
      setError(`${submitted ? `${submitted} of ${amount} runs were queued.\n` : ''}${message}`);
      try {
        const details = JSON.parse(cause instanceof Error ? cause.message : String(cause)).node_errors ?? {};
        setNodeErrors(Object.fromEntries(Object.entries(details).map(([id, value]) => [id, JSON.stringify(value)])));
      } catch { /* Non-validation transport errors have no node mapping. */ }
    } finally { setSubmitting(false); }
  };
  /** Stops the running job and removes the runs this session still has waiting. Auto turns off. */
  const stopRuns = async () => {
    setAuto(false);
    // The queue is read fresh, since the cached copy can lag behind runs that were just submitted.
    const current = settings.demo ? demoQueue() : await request<Queue>(server, '/queue').catch(() => queue);
    const waiting = current.queue_pending.map(item => item[1]).filter(id => sessionIds.includes(id));
    const running = current.queue_running[0]?.[1] ?? progress.promptId;
    for (const id of waiting) await cancelRun(id, false);
    if (running) await cancelRun(running, true);
  };
  const cancelRun = async (id: string, running: boolean) => {
    try {
      if (settings.demo) {
        if (running) { interruptDemoRun(); setProgress(current => ({ ...current, state: 'interrupted' })); }
        else removeDemoRun(id);
        setQueue(demoQueue());
      } else {
        await request(server, running ? '/interrupt' : '/queue', 'POST', running ? { prompt_id: id } : { delete: [id] });
        if (!running) setRunJournal(current => ({
          ...current, [server]: (current[server] ?? []).map(run => run.id === id ? { ...run, status: 'cancelled' } : run),
        }));
        void refreshRef.current();
      }
    } catch (cause) { setError(errorMessage(cause)); }
  };
  const reuse = (result: Result, newSeed = false) => {
    const workflow: Workflow = {
      id: crypto.randomUUID(), name: result.workflow === 'Server history' ? 'Recalled recipe' : result.workflow,
      source: 'result', prompt: structuredClone(result.prompt), issues: [], pinned: [], updated: Date.now(),
    };
    setWorkflows(items => [...items, workflow]); selectWorkflow(workflow);
    setSeedMode(newSeed ? 'random' : 'fixed'); setSelected(result);
    notify(newSeed ? 'Recipe recalled. The next run uses a new seed.' : 'Exact recipe recalled, including its recorded seed.');
  };
  const saveRecipe = (name: string) => {
    if (!effective) return;
    const workflow: Workflow = { ...effective, id: crypto.randomUUID(), name, source: 'preset', updated: Date.now(),
      original: undefined, prompt: structuredClone(effective.prompt), issues: [] };
    setWorkflows(items => [...items, workflow]); setActiveId(workflow.id); notify('Recipe saved on this device.');
  };
  const toggleFavorite = (id: string) => setFavorites(items => items.includes(id) ? items.filter(item => item !== id) : [...items, id]);
  const download = async (result: Result) => {
    try { if (await downloadAsset(result.server, result.asset, settings.cacheMb)) notify('Original saved.'); }
    catch (cause) { setError(errorMessage(cause)); }
  };
  const uploadReference = async (file: File, nodeId: string) => {
    if (settings.demo) { notify('Reference uploads are disabled in demo mode.'); return; }
    try {
      const uploaded = await uploadImage(server, file);
      changeInput(nodeId, 'image', [uploaded.subfolder, uploaded.name].filter(Boolean).join('/'));
      notify('Reference image uploaded to the server.');
    } catch (cause) { setError(errorMessage(cause)); }
  };
  const referenceFromResult = async (result: Result) => {
    const target = Object.entries(effective?.prompt ?? {}).find(([, node]) => /loadimage/i.test(node.class_type));
    if (!target) { setError('The current workflow has no LoadImage input. Choose an image-to-image workflow first.'); return; }
    try {
      const blob = await getAsset(result.server, result.asset, settings.cacheMb);
      await uploadReference(new File([blob], result.asset.filename, { type: blob.type }), target[0]);
      setPage('studio');
    } catch (cause) { setError(errorMessage(cause)); }
  };
  const testConnection = async () => {
    if (settings.demo) { setPortOpen(true); return; }
    denied.current = false;
    setConnection('connecting'); setError(null);
    if (native) {
      try { setPortOpen(await invoke<boolean>('check_port', { server })); }
      catch { setPortOpen(false); }
    }
    await refreshRef.current(true);
    setRetry(value => value + 1);
  };
  /** Starts, stops or restarts ComfyUI, then follows the server until it answers or goes quiet. */
  const controlService = async (action: Exclude<ServiceAction, 'status'>) => {
    if (!serviceReady || service.busy) return;
    setService(current => ({ ...current, busy: action, message: undefined }));
    try {
      await serviceControl(profile.ssh!, profile.service!, action);
      if (action === 'stop') {
        notify(`ComfyUI stopped on ${profile.name}.`);
      } else {
        // ComfyUI takes a while to load its nodes, so wait for its API before reconnecting.
        const target = server;
        for (let attempt = 0; attempt < 60 && currentServer.current === target; attempt++) {
          await new Promise(resolve => setTimeout(resolve, 2000));
          try { await request(target, '/system_stats'); break; } catch { /* Still starting. */ }
        }
        notify(action === 'start' ? `ComfyUI started on ${profile.name}.` : `ComfyUI restarted on ${profile.name}.`);
      }
      void testConnection();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setService(current => ({ ...current, busy: null }));
      void checkService(true);
    }
  };
  // Stopping or restarting drops queued runs, so ask first when there are any.
  const [serviceConfirm, setServiceConfirm] = useState<'stop' | 'restart' | null>(null);
  const requestService = (action: Exclude<ServiceAction, 'status'>) => {
    if (action !== 'start' && connection === 'connected' && queue.queue_running.length + queue.queue_pending.length > 0) setServiceConfirm(action);
    else void controlService(action);
  };
  const saveService = (ssh: string, unit: string) => setSettings(current => ({
    ...current, profiles: current.profiles.map(item => item.id === profile.id
      ? { ...item, ssh: ssh.trim() || undefined, service: unit.trim() || undefined } : item),
  }));
  const saveProfile = (name: string, url: string) => {
    try {
      const normalized = normalizeServer(url);
      setSettings(current => ({ ...current, profiles: current.profiles.map(item => item.id === profile.id
        ? { ...item, name: name.trim() || new URL(normalized).hostname, url: normalized } : item), demo: false }));
      notify('Connection saved. Credentials are not stored.');
    } catch (cause) { setError(errorMessage(cause)); }
  };
  const removeWorkflow = (id: string) => {
    setWorkflows(items => items.filter(item => item.id !== id)); notify('Local workflow copy removed. The server file is unchanged.');
  };
  const hideResult = (id: string) => {
    setHidden(items => [...items, id]); setSelected(null); notify('Removed from this device’s gallery. The server file is unchanged.');
  };
  /** Deletes a file this app generated from the server, then forgets it here. Throws if the server refuses. */
  const deleteResult = async (result: Result) => {
    if (result.server !== DEMO_SERVER) await deleteServerFile(result.server, result.asset, result.promptId);
    await removeAsset(assetKey(result.server, result.asset)).catch(() => undefined);
    setDeleted(items => [...items, result.id]);
    setFavorites(items => items.filter(item => item !== result.id));
    setSelected(current => current?.id === result.id ? null : current);
    notify(result.server === DEMO_SERVER ? 'Demo image removed.' : `Deleted ${result.asset.filename} from ${profile.name}.`);
  };
  const canDelete = (result: Result) => result.byStudio && ['output', 'temp'].includes(result.asset.type)
    && (result.server === DEMO_SERVER || connection === 'connected' && helper === 'ready');
  const clearError = () => setError(null);
  const recallLostRun = (run: RunRecord) => {
    const workflow: Workflow = {
      id: crypto.randomUUID(), name: run.workflow, source: 'result', prompt: structuredClone(run.prompt),
      issues: [], pinned: [], updated: Date.now(),
    };
    setWorkflows(items => [...items, workflow]); selectWorkflow(workflow); setSeedMode('fixed');
    notify('Lost run recalled. Review the recipe and Generate to submit it again.');
  };
  const dismissLostRun = (id: string) => setRunJournal(current => ({
    ...current, [server]: (current[server] ?? []).filter(run => run.id !== id),
  }));
  return {
    settings, setSettings, workflows, active: effective, setWorkflows, activeId, setActiveId, selectWorkflow,
    page, setPage, profile, server, connection, stats, definitions, history, queue, progress, results,
    selected, setSelected, favorites, toggleFavorite, hidden, setHidden,
    error, setError, clearError, notice, notify, count, setCount, auto, setAuto, finishing, livePreview, setLivePreview, seedMode, setSeedMode,
    submitting, importing, problems, nodeErrors, portOpen, lastRecipe, sessionIds, lostRuns, recallLostRun, dismissLostRun,
    changeInput, setBypassed, togglePin, importFile, importRaw, loadServerWorkflows, generate, cancelRun, stopRuns,
    reuse, saveRecipe, saveToServer, unsaved: hasUnsavedEdits(active), download, uploadReference, referenceFromResult, testConnection, saveProfile,
    removeWorkflow, hideResult, deleteResult, canDelete, helper, refresh: () => refreshRef.current(true),
    tags: tagState, reloadTags: () => setTagRetry(value => value + 1),
    service, serviceReady, requestService, controlService, serviceConfirm, setServiceConfirm, saveService,
    checkService: () => void checkService(true),
  };
}
export type Studio = ReturnType<typeof useStudio>;
