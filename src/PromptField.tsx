import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';
import {
  adjustTagWeight, CATEGORY_NAMES, formatCount, insertTag, searchTags, tagLabel, tokenAt, usedTags,
  type Suggestion, type Tag, type TagStyle, type TagToken,
} from './tags';

const ROWS = 8;
const WIDTH = 340;
const ROW_HEIGHT = 30;
const CHROME_HEIGHT = 41;

const MIRRORED = [
  'fontFamily', 'fontSize', 'fontStyle', 'fontWeight', 'letterSpacing', 'lineHeight', 'paddingTop', 'paddingRight',
  'paddingBottom', 'paddingLeft', 'tabSize', 'textTransform', 'wordSpacing', 'textIndent',
] as const;

/** Viewport position of the character at `index`, found by laying the same text out in a hidden copy. */
function caretPoint(field: HTMLTextAreaElement, index: number) {
  const style = getComputedStyle(field);
  const mirror = document.createElement('div');
  for (const name of MIRRORED) mirror.style[name] = style[name];
  Object.assign(mirror.style, {
    position: 'absolute', visibility: 'hidden', left: '-9999px', top: '0', boxSizing: 'border-box',
    width: `${field.clientWidth}px`, whiteSpace: 'pre-wrap', overflowWrap: 'break-word',
  });
  mirror.textContent = field.value.slice(0, index);
  const marker = document.createElement('span');
  // The word itself is measured so a word that would wrap is placed on the line it wraps to.
  marker.textContent = field.value.slice(index).split(/\s/)[0] || '.';
  mirror.append(marker);
  document.body.append(mirror);
  const box = field.getBoundingClientRect();
  const point = {
    x: box.left + field.clientLeft + marker.offsetLeft - field.scrollLeft,
    y: box.top + field.clientTop + marker.offsetTop - field.scrollTop,
    line: Number.parseFloat(style.lineHeight) || 21,
  };
  mirror.remove();
  return point;
}

interface PromptFieldProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  /** Tags to suggest from. Empty turns suggestions off. */
  tags: Tag[];
  style: TagStyle;
  className: string;
  placeholder: string;
  invalid: boolean;
}

/** A prompt textarea that suggests Danbooru tags for the comma-separated tag being typed. */
export function PromptField({ id, value, onChange, tags, style, className, placeholder, invalid }: PromptFieldProps) {
  const field = useRef<HTMLTextAreaElement>(null);
  const pendingSelection = useRef<[number, number] | null>(null);
  const lastQuery = useRef<string | undefined>(undefined);
  const listId = useId();
  const [token, setToken] = useState<TagToken | null>(null);
  const [focused, setFocused] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const [active, setActive] = useState(0);
  const [anchor, setAnchor] = useState<{ x: number; y: number; line: number } | null>(null);

  const suggestions = useMemo(() => {
    if (!token || token.end > value.length || value.slice(token.start, token.start + token.query.length) !== token.query) return [];
    return searchTags(tags, token.query, ROWS, usedTags(value.slice(0, token.start) + value.slice(token.end)));
  }, [tags, token, value]);
  const open = focused && !dismissed && suggestions.length > 0;
  const current = Math.min(active, suggestions.length - 1);
  const tokenStart = token?.start;

  const sync = (element: HTMLTextAreaElement) => {
    const next = element.selectionStart === element.selectionEnd ? tokenAt(element.value, element.selectionStart) : null;
    setToken(previous => previous?.start === next?.start && previous?.end === next?.end && previous?.query === next?.query ? previous : next);
    if (next?.query !== lastQuery.current) {
      lastQuery.current = next?.query;
      setActive(0);
      setDismissed(false);
    }
  };

  // The field grows with the prompt up to its CSS max-height, then scrolls, so the whole prompt is readable at once.
  useLayoutEffect(() => {
    const element = field.current;
    if (!element) return;
    const fit = () => {
      if (!element.clientWidth) return;
      element.style.height = 'auto';
      element.style.height = `${element.scrollHeight + element.offsetHeight - element.clientHeight}px`;
    };
    fit();
    // Width changes rewrap the text, including when a hidden panel is shown again.
    let width = element.clientWidth;
    const observer = new ResizeObserver(() => { if (element.clientWidth !== width) { width = element.clientWidth; fit(); } });
    observer.observe(element);
    return () => observer.disconnect();
  }, [value]);
  // The caret can only be placed after React has written the new text into the textarea.
  useLayoutEffect(() => {
    if (pendingSelection.current === null || !field.current) return;
    field.current.setSelectionRange(...pendingSelection.current);
    pendingSelection.current = null;
    sync(field.current);
    setDismissed(true);
  });
  // Changing workflows, undoing or loading a result can replace the controlled value without a
  // textarea input event. Never apply a suggestion using a token from the previous prompt.
  useLayoutEffect(() => {
    if (field.current) sync(field.current);
  }, [id, value]);

  useLayoutEffect(() => {
    const element = field.current;
    if (!open || !element || tokenStart === undefined) return;
    const place = () => setAnchor(caretPoint(element, tokenStart));
    place();
    window.addEventListener('scroll', place, true);
    window.addEventListener('resize', place);
    return () => { window.removeEventListener('scroll', place, true); window.removeEventListener('resize', place); };
  }, [open, tokenStart, value]);

  const edit = (text: string, start: number, end = start) => {
    const element = field.current;
    if (!element) return;
    let from = 0;
    while (from < value.length && from < text.length && value[from] === text[from]) from++;
    let oldEnd = value.length;
    let newEnd = text.length;
    while (oldEnd > from && newEnd > from && value[oldEnd - 1] === text[newEnd - 1]) { oldEnd--; newEnd--; }
    element.focus();
    element.setSelectionRange(from, oldEnd);
    // A native edit preserves the browser's undo history; assigning value would erase it.
    if (!document.execCommand('insertText', false, text.slice(from, newEnd))) {
      element.setRangeText(text.slice(from, newEnd), from, oldEnd, 'end');
    }
    pendingSelection.current = [start, end];
    onChange(text);
  };

  const accept = (suggestion: Suggestion) => {
    if (!token) return;
    const result = insertTag(value, token, suggestion.tag.name, style);
    edit(result.text, result.caret);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // Enter while composing Japanese or Chinese text confirms the composition, not a suggestion.
    if (event.nativeEvent.isComposing) return;
    if (event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey && ['ArrowUp', 'ArrowDown'].includes(event.key)) {
      const element = event.currentTarget;
      const result = adjustTagWeight(value, element.selectionStart, element.selectionEnd, event.key === 'ArrowUp' ? 0.1 : -0.1);
      if (result) {
        event.preventDefault();
        edit(result.text, result.start, result.end);
        return;
      }
    }
    if (!open) return;
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (step) {
      event.preventDefault();
      setActive((current + step + suggestions.length) % suggestions.length);
    } else if ((event.key === 'Enter' || event.key === 'Tab') && !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      accept(suggestions[current]);
    } else if (event.key === 'Escape') {
      // The first Escape closes the list; the app's own Escape handling only sees the next one.
      event.preventDefault();
      event.stopPropagation();
      setDismissed(true);
    }
  };

  const combobox = tags.length > 0 ? {
    role: 'combobox', 'aria-expanded': open, 'aria-autocomplete': 'list' as const,
    'aria-controls': open ? listId : undefined, 'aria-activedescendant': open ? `${listId}-${current}` : undefined,
  } : {};

  let popover = null;
  if (open && anchor && field.current) {
    const width = Math.min(WIDTH, window.innerWidth - 16);
    const below = anchor.y + anchor.line + 4;
    const room = window.innerHeight - below - 8;
    const height = suggestions.length * ROW_HEIGHT + CHROME_HEIGHT;
    const flip = height > room && anchor.y > room;
    popover = createPortal(
      <div className="tag-popover" onMouseDown={event => event.preventDefault()}
        style={{ left: Math.max(8, Math.min(anchor.x, window.innerWidth - width - 8)), width, ...(flip ? { bottom: window.innerHeight - anchor.y + 4 } : { top: below }) }}>
        <ul id={listId} role="listbox" aria-label="Tag suggestions">
          {suggestions.map((item, index) => {
            const category = CATEGORY_NAMES[item.tag.category] ?? 'general';
            const name = tagLabel(item.tag.name, style);
            const count = formatCount(item.tag.count);
            return <li key={item.tag.name} id={`${listId}-${index}`} role="option" aria-selected={index === current}
              className={`${index === current ? 'selected' : ''} ${item.used ? 'used' : ''}`}
              aria-label={`${name}, ${category}, ${count} posts${item.used ? ', already in the prompt' : ''}`}
              onMouseMove={() => setActive(index)} onClick={() => accept(item)}>
              <i className={`tag-dot ${category}`} aria-hidden="true" />
              <span className="tag-name">
                {item.alias ? name : <>{name.slice(0, item.start)}<b>{name.slice(item.start, item.start + item.length)}</b>{name.slice(item.start + item.length)}</>}
                {item.alias && <small><b>{item.alias.slice(0, item.length)}</b>{item.alias.slice(item.length)}</small>}
              </span>
              <span className="tag-count">{count}</span>
            </li>;
          })}
        </ul>
        <footer><span><kbd>↑</kbd> <kbd>↓</kbd> choose</span><span><kbd>Tab</kbd> insert</span><span><kbd>Esc</kbd> close</span></footer>
      </div>,
      // A modal dialog sits in the top layer, so the list must live inside it to be seen.
      field.current.closest('dialog') ?? document.body,
    );
  }

  return <>
    <textarea ref={field} id={id} className={className} value={value} placeholder={placeholder} aria-invalid={invalid} spellCheck
      {...combobox}
      onChange={event => { onChange(event.target.value); sync(event.target); }}
      onSelect={event => sync(event.currentTarget)}
      onFocus={event => { setFocused(true); sync(event.currentTarget); }} onBlur={() => setFocused(false)} onKeyDown={onKeyDown} />
    {popover}
  </>;
}
