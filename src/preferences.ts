import { DEFAULT_SETTINGS, type ServerProfile, type Settings } from './types';

/** Treat old or damaged browser storage as input, not as a trusted TypeScript object. */
export function normalizeSettings(value: unknown): Settings {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return DEFAULT_SETTINGS;
  const saved = value as Record<string, unknown>;
  const ids = new Set<string>();
  const profiles: ServerProfile[] = [];
  for (const item of Array.isArray(saved.profiles) ? saved.profiles.slice(0, 32) : []) {
    if (!item || typeof item !== 'object' || typeof item.id !== 'string' || !item.id || ids.has(item.id)) continue;
    let url = typeof item.url === 'string' ? item.url.trim() : '';
    try {
      if (url) {
        const parsed = new URL(url);
        if (!['http:', 'https:'].includes(parsed.protocol) || parsed.username || parsed.password || parsed.search || parsed.hash) url = '';
        else url = parsed.toString().replace(/\/$/, '');
      }
    } catch { url = ''; }
    ids.add(item.id);
    profiles.push({
      id: item.id, name: typeof item.name === 'string' && item.name.trim() ? item.name : 'My server', url,
      ...(typeof item.ssh === 'string' ? { ssh: item.ssh } : {}),
      ...(typeof item.service === 'string' ? { service: item.service } : {}),
    });
  }
  if (!profiles.length) profiles.push(...DEFAULT_SETTINGS.profiles);
  return {
    profiles, activeProfile: profiles.some(profile => profile.id === saved.activeProfile) ? String(saved.activeProfile) : profiles[0].id,
    demo: saved.demo === true,
    cacheMb: typeof saved.cacheMb === 'number' && Number.isFinite(saved.cacheMb) ? Math.min(4096, Math.max(0, saved.cacheMb)) : DEFAULT_SETTINGS.cacheMb,
    theme: ['system', 'light', 'dark'].includes(String(saved.theme)) ? saved.theme as Settings['theme'] : 'system',
    previewMethod: ['auto', 'latent2rgb', 'taesd', 'none'].includes(String(saved.previewMethod)) ? saved.previewMethod as Settings['previewMethod'] : 'auto',
    livePreview: saved.livePreview !== false,
    outputMode: ['workflow', 'save', 'preview'].includes(String(saved.outputMode)) ? saved.outputMode as Settings['outputMode'] : 'workflow',
    tagSuggestions: saved.tagSuggestions !== false,
    tagStyle: saved.tagStyle === 'underscores' ? 'underscores' : 'spaces',
  };
}
