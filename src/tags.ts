/**
 * Danbooru tag suggestions for prompt fields. Everything here is pure text work; the tag list itself
 * comes from the server (see `fetchTagCsv` in client.ts) and the UI lives in PromptField.tsx.
 */

export interface Tag {
  /** Danbooru name, lowercase with underscores. */
  name: string;
  /** Danbooru category id: 0 general, 1 artist, 3 copyright, 4 character, 5 meta. */
  category: number;
  count: number;
  /** Alternative names as written in the data, for display. */
  aliases: string[];
  /** `aliases` in search form. */
  aliasKeys: string[];
}

export const CATEGORY_NAMES: Record<number, string> = { 0: 'general', 1: 'artist', 3: 'copyright', 4: 'character', 5: 'meta' };
export type TagStyle = 'spaces' | 'underscores';

/** The form text is compared in: lowercase, no escapes, runs of spaces and underscores as one underscore. */
export const searchKey = (text: string) => text.toLowerCase().replace(/\\/g, '').trim().replace(/[\s_]+/g, '_');

function splitCsvLine(line: string): string[] {
  const fields: string[] = [];
  let field = '';
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const char = line[i];
    if (quoted) {
      if (char === '"' && line[i + 1] === '"') { field += '"'; i++; }
      else if (char === '"') quoted = false;
      else field += char;
    } else if (char === '"') quoted = true;
    else if (char === ',') { fields.push(field); field = ''; }
    else field += char;
  }
  fields.push(field);
  return fields;
}

/** Parses `tag,category,count,alias` rows into a list ordered by post count, most used first. */
export function parseTagCsv(text: string): Tag[] {
  const tags: Tag[] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!line) continue;
    const [name, category, count, alias = ''] = splitCsvLine(line);
    const posts = Number(count);
    if (!name || !Number.isFinite(posts)) continue; // The header row has no numeric count.
    const aliases = alias.split(',').map(item => item.trim()).filter(Boolean);
    tags.push({ name, category: Number(category) || 0, count: posts, aliases, aliasKeys: aliases.map(searchKey) });
  }
  return tags.sort((a, b) => b.count - a.count);
}

export interface Suggestion {
  tag: Tag;
  /** Set when the query matched an alias rather than the tag name. */
  alias?: string;
  /** Matched span, in `alias` when set and otherwise in `tag.name`. */
  start: number;
  length: number;
  /** The tag is already in the prompt. */
  used: boolean;
}

export const MIN_QUERY = 2;

/**
 * Tags whose name starts with the query come first, then names with a word that starts with it, then
 * aliases that start with it, then names that merely contain it. Each group keeps most used first.
 */
export function searchTags(tags: Tag[], query: string, limit = 8, used: ReadonlySet<string> = new Set()): Suggestion[] {
  const key = searchKey(query);
  if (key.replace(/_/g, '').length < MIN_QUERY) return [];
  // A trailing space means the next word has started: "long " matches long_hair, not longing.
  const needle = /\s$/.test(query) && !key.endsWith('_') ? `${key}_` : key;
  const groups: Suggestion[][] = [[], [], [], []];
  for (const tag of tags) {
    let group = -1;
    let alias: string | undefined;
    let start = 0;
    if (tag.name.startsWith(needle)) group = 0;
    else if (tag.name.includes(`_${needle}`)) { group = 1; start = tag.name.indexOf(`_${needle}`) + 1; }
    else {
      const index = tag.aliasKeys.findIndex(item => item.startsWith(needle));
      if (index >= 0) { group = 2; alias = tag.aliases[index]; }
      else if (needle.length >= 3 && tag.name.includes(needle)) { group = 3; start = tag.name.indexOf(needle); }
    }
    if (group < 0 || groups[group].length >= limit) continue;
    groups[group].push({ tag, alias, start, length: key.length, used: used.has(tag.name) });
    if (group === 0 && groups[0].length >= limit) break;
  }
  return groups.flat().slice(0, limit);
}

export interface TagToken { start: number; end: number; query: string }

const isSeparator = (text: string, index: number) => {
  const char = text[index];
  if (char === ',' || char === '\n' || char === '|') return true;
  return (char === '(' || char === ')') && text[index - 1] !== '\\';
};

/**
 * The comma-separated tag being typed at `caret`. Parentheses and `|` also end a tag so weighted
 * groups like `(blue hair:1.2)` work, but an escaped `\(` stays part of the name. `<lora:...>` and
 * `<embedding:...>` syntax is left alone.
 */
export function tokenAt(text: string, caret: number): TagToken | null {
  let start = caret;
  while (start > 0 && !isSeparator(text, start - 1)) start--;
  while (start < caret && /\s/.test(text[start])) start++;
  let end = caret;
  while (end < text.length && !isSeparator(text, end) && text[end] !== ':' && !/\s/.test(text[end])) end++;
  const query = text.slice(start, caret);
  if (query.trimStart().startsWith('<') || !query.trim()) return null;
  return { start, end, query };
}

/** Tag names already written in `text`, ignoring weights, escapes and parentheses. */
export function usedTags(text: string): Set<string> {
  const names = new Set<string>();
  for (const part of text.split(/[,\n|]/)) {
    // Weight wrappers are unescaped parentheses; `\(` belongs to the tag name.
    const bare = part.replace(/(?<!\\)[()]/g, '').replace(/:-?[\d.]+\s*$/, '');
    const name = searchKey(bare.replace(/\\([()])/g, '$1'));
    if (name) names.add(name);
  }
  return names;
}

/** How a tag reads in the prompt. Emoticons such as `^_^` and `o_o` keep their underscores. */
export function tagLabel(name: string, style: TagStyle) {
  return style === 'spaces' && name.length > 3 ? name.replace(/_/g, ' ') : name;
}

/** Replaces `token` with the chosen tag and returns the new text with the caret after the tag and its comma. */
export function insertTag(text: string, token: TagToken, name: string, style: TagStyle): { text: string; caret: number } {
  // Parentheses mean weights in a prompt, so a tag like `miku_(vocaloid)` is written with escapes.
  const label = tagLabel(name, style).replace(/[()]/g, '\\$&');
  let after = text.slice(token.end);
  // Inside a weighted group or before an existing comma there is nothing to add.
  const separator = after === '' ? ', ' : after.startsWith('\n') ? ',' : /^[ \t]/.test(after) ? ', ' : '';
  if (separator === ', ') after = after.replace(/^[ \t]+/, '');
  const existing = /^,[ \t]?/.exec(after)?.[0].length ?? 0;
  return {
    text: text.slice(0, token.start) + label + separator + after,
    caret: token.start + label.length + separator.length + existing,
  };
}

/** Adjusts a selected phrase, retaining its selection for repeated weight shortcuts. */
export function adjustTagWeight(text: string, start: number, end: number, delta: number) {
  if (start === end) return null;
  const selected = text.slice(start, end);
  const wrapped = /^\(([\s\S]*):(-?\d+(?:\.\d+)?)\)$/.exec(selected);
  const suffix = /^:(-?\d+(?:\.\d+)?)\)/.exec(text.slice(end));
  let phrase = wrapped?.[1] ?? selected;
  let weight = wrapped ? Number(wrapped[2]) : 1;
  if (!wrapped && start > 0 && text[start - 1] === '(' && text[start - 2] !== '\\' && suffix) {
    start--;
    end += suffix[0].length;
    weight = Number(suffix[1]);
  } else if (!wrapped && selected.startsWith('(') && selected.endsWith(')')) {
    phrase = selected.slice(1, -1);
    weight = 1.1;
  }
  const nextWeight = Math.round((weight + delta) * 10) / 10;
  const replacement = nextWeight === 1 ? phrase : `(${phrase}:${nextWeight.toFixed(1)})`;
  return { text: text.slice(0, start) + replacement + text.slice(end), start, end: start + replacement.length };
}

/** 4974288 becomes 5.0M, 651387 becomes 651k. */
export function formatCount(count: number) {
  if (count >= 1e6) return `${(count / 1e6).toFixed(1)}M`;
  if (count >= 1e4) return `${Math.round(count / 1e3)}k`;
  if (count >= 1e3) return `${(count / 1e3).toFixed(1)}k`;
  return String(count);
}
