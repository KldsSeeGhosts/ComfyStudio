import { httpStatus, request } from './client';
import { hashPrompt, validatePrompt } from './workflows';
import type { Json, Prompt, Workflow } from './types';

/** ComfyUI's own workflow files. */
export const WORKFLOW_DIR = 'workflows';
/** Studio recipes: run-format prompts plus pinned controls. ComfyUI does not list these. */
export const RECIPE_DIR = 'comfy-studio/recipes';
/** Copies of ComfyUI workflow files taken just before the studio replaces them. */
export const BACKUP_DIR = 'comfy-studio/backups';

export class FileExistsError extends Error {
  constructor(public path: string) { super(`${baseName(path)} is already on the server.`); }
}

const fileRoute = (path: string, query = '') => `/userdata/${encodeURIComponent(path)}${query}`;
export const baseName = (path: string) => (path.split('/').pop() ?? path).replace(/\.json$/i, '');

/** A file name the server and every filesystem accept: letters, numbers, spaces and . _ ( ) - */
export function safeName(value: string): string {
  const cleaned = value.normalize('NFC').replace(/[^\p{L}\p{N} ._()-]/gu, '').replace(/\s+/g, ' ')
    .replace(/^[. ]+/, '').slice(0, 80).replace(/[. ]+$/, '');
  return cleaned || 'Untitled';
}

export async function listServerFiles(server: string, dir: string): Promise<string[]> {
  try {
    const files = await request<string[]>(server, `/userdata?dir=${encodeURIComponent(dir)}&recurse=true`);
    return files.filter(file => file.endsWith('.json'));
  } catch (cause) {
    if (httpStatus(cause) === 404) return []; // The folder is created by the first save.
    throw cause;
  }
}

export const readServerFile = (server: string, path: string) => request<Json>(server, fileRoute(path));

/** Writes a JSON file. Without `overwrite`, an existing file is never replaced. */
export async function writeServerFile(server: string, path: string, value: Json, overwrite: boolean) {
  try {
    await request(server, fileRoute(path, `?overwrite=${overwrite}`), 'POST', value);
  } catch (cause) {
    if (httpStatus(cause) === 409) throw new FileExistsError(path);
    throw cause;
  }
}

export function backupPath(path: string, now = new Date()) {
  const pad = (value: number, length = 2) => String(value).padStart(length, '0');
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}-${pad(now.getMilliseconds(), 3)}`;
  return `${BACKUP_DIR}/${safeName(baseName(path))}-${stamp}.json`;
}

export interface RecipeFile {
  format: 'comfy-studio-recipe';
  version: 1;
  name: string;
  saved: string;
  prompt: Prompt;
  pinned: string[];
  /** Nodes left out of runs, such as a LoRA set to None. */
  bypassed?: string[];
  /** The workflow file this recipe was made from, when there was one. */
  basedOn?: string;
}

export const recipeFile = (workflow: Workflow, name: string): RecipeFile => ({
  format: 'comfy-studio-recipe', version: 1, name, saved: new Date().toISOString(),
  prompt: workflow.prompt, pinned: workflow.pinned, ...(workflow.bypassed?.length ? { bypassed: workflow.bypassed } : {}),
  ...(workflow.serverFile ? { basedOn: workflow.serverFile } : {}),
});

export function workflowFromRecipe(raw: unknown, path: string, server: string): Workflow | null {
  if (!raw || typeof raw !== 'object') return null;
  const value = raw as Partial<RecipeFile>;
  if (value.format !== 'comfy-studio-recipe' || value.version !== 1) return null;
  let prompt: Prompt;
  try { prompt = validatePrompt(value.prompt); } catch { return null; }
  return {
    id: `recipe:${server}:${path}`, name: typeof value.name === 'string' && value.name ? value.name : baseName(path),
    source: 'preset', prompt, issues: [], pinned: Array.isArray(value.pinned) ? value.pinned.filter(id => typeof id === 'string') : [],
    bypassed: Array.isArray(value.bypassed) ? value.bypassed.filter(id => typeof id === 'string' && Boolean(prompt[id])) : undefined,
    updated: Date.parse(value.saved ?? '') || Date.now(), server, serverFile: path, syncedHash: hashPrompt(prompt),
  };
}
