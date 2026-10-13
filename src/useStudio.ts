import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  DEFAULT_SETTINGS, EMPTY_PROGRESS, EMPTY_QUEUE,
  type ComfyEvent, type History, type Json, type NodeDefinitions, type Page, type Progress,
  type Prompt, type Queue, type Result, type RunRecord, type ServerStats, type Settings, type Workflow,
} from './types';
import { errorMessage, importWorkflow, resultsFromHistory, runPrompt, starterWorkflow, withInput, workflowProblems } from './workflows';
import { downloadAsset, getAsset, native, normalizeServer, request, subscribe, uploadImage } from './client';
import { readHistory, writeHistory } from './cache';
import {
  addDemoRun, demoDefinitions, demoHistory, demoPreview, demoPrompt, demoQueue, demoStats,
  DEMO_SERVER, finishDemoRun, interruptDemoRun, removeDemoRun, startDemoRun,
} from './demo';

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
  const [submitting, setSubmitting] = useState(false);
  const [importing, setImporting] = useState(false);
  const [nodeErrors, setNodeErrors] = useState<Record<string, string>>({});
  const [portOpen, setPortOpen] = useState<boolean | null>(null);
  const [lastRecipe, setLastRecipe] = useState<Prompt | null>(null);
  const [sessionIds, setSessionIds] = useState<string[]>([]);
  const [retry, setRetry] = useState(0);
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
  const results = resultsFromHistory(history, server).filter(result => !hidden.includes(result.id));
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
          return { ...converted, id: workflow.id, pinned: workflow.pinned, updated: workflow.updated };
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
        setSelected(null);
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
        setProgress(current => ({ ...current, frames: [...current.frames, { step: current.value, url: String(data.url) }].slice(-64) }));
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

  useEffect(() => {
    if (progress.state === 'done' && !selected) {
      const completed = results.find(result => result.promptId === progress.promptId);
      if (completed) setSelected(completed);
    }
  }, [history, progress.state, progress.promptId, selected]);

  useEffect(() => {
    if (!settings.demo) return;
    let item: ReturnType<typeof startDemoRun>;
    let step = 0;
    const timer = setInterval(() => {
      if (!item) {
        item = startDemoRun();
        if (!item) return;
        step = 0;
        setSelected(null); setQueue(demoQueue());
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
        clearInterval(timer);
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
      const files = await request<string[]>(server, '/userdata?dir=workflows&recurse=true');
      const imported: Workflow[] = [];
      for (const file of files.filter(file => file.endsWith('.json'))) {
        const raw = await request<Json>(server, `/userdata/${encodeURIComponent(`workflows/${file}`)}`);
        const workflow = importWorkflow(raw, file, definitions, 'server', server);
        imported.push({ ...workflow, id: `server:${server}:${file}` });
      }
      if (server !== currentServer.current) return;
      setWorkflows(items => [
        ...items.filter(workflow => !imported.some(incoming => incoming.id === workflow.id)),
        ...imported.map(workflow => ({ ...workflow, pinned: items.find(existing => existing.id === workflow.id)?.pinned ?? [] })),
      ]);
      notify(`${imported.length} server workflow${imported.length === 1 ? '' : 's'} loaded. Copies are saved on this device.`);
      setPage('workflows');
    } catch (cause) { setError(errorMessage(cause)); }
    finally { setImporting(false); }
  };
  const generate = async (overrideCount?: number) => {
    if (!effective || submitting || connection !== 'connected') return;
    if (problems.length) { setPage('workflows'); setError(problems.join('\n')); return; }
    setSubmitting(true); setError(null); setNodeErrors({});
    let submitted = 0;
    const amount = overrideCount ?? count;
    try {
      for (let iteration = 0; iteration < amount; iteration++) {
        const prompt = runPrompt(effective.prompt, seedMode, iteration);
        const id = crypto.randomUUID();
        const extra = { studio_workflow: effective.name, create_time: Date.now() };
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
            { id: returned.prompt_id, prompt, workflow: effective.name, created: Date.now(), status: 'pending' },
          ],
        }));
        setSessionIds(items => [...items, returned.prompt_id]);
        setLastRecipe(prompt);
      }
      if (settings.demo) setQueue(demoQueue());
      else void refreshRef.current();
      notify(`${submitted} ${settings.demo ? 'simulated run' : 'run'}${submitted === 1 ? '' : 's'} added to the queue.`);
    } catch (cause) {
      const message = errorMessage(cause);
      setError(`${submitted ? `${submitted} of ${amount} runs were queued.\n` : ''}${message}`);
      try {
        const details = JSON.parse(cause instanceof Error ? cause.message : String(cause)).node_errors ?? {};
        setNodeErrors(Object.fromEntries(Object.entries(details).map(([id, value]) => [id, JSON.stringify(value)])));
      } catch { /* Non-validation transport errors have no node mapping. */ }
    } finally { setSubmitting(false); }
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
    error, setError, clearError, notice, notify, count, setCount, seedMode, setSeedMode,
    submitting, importing, problems, nodeErrors, portOpen, lastRecipe, sessionIds, lostRuns, recallLostRun, dismissLostRun,
    changeInput, togglePin, importFile, importRaw, loadServerWorkflows, generate, cancelRun,
    reuse, saveRecipe, download, uploadReference, referenceFromResult, testConnection, saveProfile,
    removeWorkflow, hideResult, refresh: () => refreshRef.current(true),
  };
}
export type Studio = ReturnType<typeof useStudio>;
