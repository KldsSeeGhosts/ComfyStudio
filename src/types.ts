export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Link = [string, number];
export interface PromptNode {
  class_type: string;
  inputs: Record<string, Json>;
  _meta?: { title?: string };
}
export type Prompt = Record<string, PromptNode>;
export interface NodeDefinition {
  display_name?: string;
  category?: string;
  input: {
    required?: Record<string, [string | Json[], Record<string, Json>?]>;
    optional?: Record<string, [string | Json[], Record<string, Json>?]>;
  };
  input_order?: { required?: string[]; optional?: string[] };
  output_node?: boolean;
  output?: string[];
}
export type NodeDefinitions = Record<string, NodeDefinition>;
export interface Workflow {
  id: string;
  name: string;
  source: 'server' | 'imported' | 'preset' | 'result' | 'starter';
  prompt: Prompt;
  original?: Json;
  issues: string[];
  pinned: string[];
  /** Node ids left out of runs, e.g. a LoRA set to None. The stored prompt keeps their settings. */
  bypassed?: string[];
  updated: number;
  server?: string;
  /** Path under the server's user data this workflow was loaded from or saved to, e.g. `workflows/SDXL.json`. */
  serverFile?: string;
  /** Versioned SHA-256 saved-state signature (including recipe pins/bypasses). Legacy hashes fail dirty. */
  syncedHash?: string;
  /** Versioned SHA-256 of canonical server-file contents last loaded or saved, for conflict detection. */
  serverRevision?: string;
}
export type PreviewMethod = 'auto' | 'latent2rgb' | 'taesd' | 'none';
/** `workflow` runs each workflow as written; `save` and `preview` override its image output nodes for runs started here. */
export type OutputMode = 'workflow' | 'save' | 'preview';
export interface Control {
  id: string;
  nodeId: string;
  key: string;
  label: string;
  nodeTitle: string;
  kind: 'text' | 'number' | 'select' | 'boolean' | 'image' | 'json';
  value: Json;
  options?: Json[];
  min?: number;
  max?: number;
  step?: number;
  group: 'Prompt' | 'Reference images' | 'Image' | 'Sampling' | 'Other';
}
export interface Asset {
  filename: string;
  subfolder: string;
  type: string;
  /** Cache identity for a particular run, since output filenames can be reused. */
  revision?: string;
}
export type QueueItem = [number, string, Prompt, Record<string, Json>, string[]];
export interface Queue {
  queue_running: QueueItem[];
  queue_pending: QueueItem[];
}
export interface HistoryItem {
  prompt: QueueItem;
  outputs: Record<string, Record<string, Json>>;
  status?: { status_str?: string; completed?: boolean; messages?: [string, Record<string, Json>][] };
}
export type History = Record<string, HistoryItem>;
export interface Result {
  id: string;
  promptId: string;
  nodeId: string;
  asset: Asset;
  prompt: Prompt;
  title: string;
  workflow: string;
  created: number;
  duration: number | null;
  dimensions?: { width: number; height: number };
  media: 'image' | 'video' | 'audio';
  server: string;
  /** True when the run was started by this app, so its files may be deleted from here. */
  byStudio: boolean;
}
export interface RunRecord {
  id: string;
  prompt: Prompt;
  workflow: string;
  created: number;
  status: 'pending' | 'running' | 'succeeded' | 'failed' | 'interrupted' | 'cancelled' | 'lost';
}
export interface ServerStats {
  system?: {
    os?: string;
    python_version?: string;
    comfyui_version?: string;
    ram_total?: number;
    ram_free?: number;
  };
  devices?: { name: string; type: string; vram_total: number; vram_free: number; torch_vram_total?: number }[];
}
export interface ServerProfile {
  id: string;
  name: string;
  url: string;
  /** SSH destination for starting and stopping ComfyUI, from the user's own SSH config, e.g. `myserver` or `me@myserver`. */
  ssh?: string;
  /** The systemd user service that runs ComfyUI on that host, e.g. `comfyui.service`. */
  service?: string;
}
export type ServiceAction = 'status' | 'start' | 'stop' | 'restart';
/** What `systemctl is-active` reported, or `unset` when the connection has no SSH host and service. */
export type ServiceState = 'unset' | 'unknown' | 'active' | 'inactive' | 'activating' | 'deactivating' | 'failed' | 'error';
export interface Settings {
  profiles: ServerProfile[];
  activeProfile: string;
  cacheMb: number;
  demo: boolean;
  /** Sent with each run so the server streams preview frames without a launch flag. */
  previewMethod?: PreviewMethod;
  /** Show the run developing in the viewer. Off keeps the last finished image up and asks the server for no previews. */
  livePreview?: boolean;
  /** Whether runs save images on the server or only preview them. `workflow` leaves each workflow as written. */
  outputMode?: OutputMode;
  /** Suggest Danbooru tags in prompt fields. On unless set to false. */
  tagSuggestions?: boolean;
  /** How inserted tags are written: `long hair` or `long_hair`. */
  tagStyle?: 'spaces' | 'underscores';
  /** Light or dark palette. `system` follows macOS. */
  theme?: Theme;
}
export type Theme = 'system' | 'light' | 'dark';
export interface ComfyEvent {
  type: string;
  data: Record<string, Json>;
}
export interface Progress {
  promptId: string | null;
  nodeId: string | null;
  value: number;
  max: number;
  state: 'idle' | 'running' | 'done' | 'error' | 'interrupted' | 'lost';
  started: number | null;
  duration: number | null;
  frames: { step: number; url: string }[];
}
export type Page = 'studio' | 'workflows' | 'gallery' | 'server' | 'settings';
export const EMPTY_QUEUE: Queue = { queue_running: [], queue_pending: [] };
export const EMPTY_PROGRESS: Progress = {
  promptId: null, nodeId: null, value: 0, max: 0,
  state: 'idle', started: null, duration: null, frames: [],
};
export const DEFAULT_SETTINGS: Settings = {
  profiles: [{ id: 'desktop', name: 'My server', url: '' }],
  activeProfile: 'desktop', theme: 'system', cacheMb: 256, demo: false, previewMethod: 'auto', outputMode: 'workflow',
  tagSuggestions: true, tagStyle: 'spaces',
};
