// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { PromptField } from './PromptField';
import { parseTagCsv } from './tags';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
beforeEach(() => Object.defineProperty(document, 'execCommand', { configurable: true, value: vi.fn(() => false) }));
afterEach(() => Reflect.deleteProperty(document, 'execCommand'));

it('recomputes the active tag after a controlled prompt is replaced without an input event', async () => {
  const tags = parseTagCsv('long_hair,0,100,\nshort_hair,0,90,');
  const onChange = vi.fn();
  const container = document.createElement('div');
  document.body.append(container);
  const root = createRoot(container);
  const render = (value: string) => root.render(<PromptField id="prompt" value={value} onChange={onChange}
    tags={tags} style="spaces" className="" placeholder="" invalid={false} />);
  try {
    await act(async () => render('long ha'));
    const field = container.querySelector('textarea')!;
    await act(async () => {
      field.setSelectionRange(field.value.length, field.value.length);
      field.focus();
    });
    expect(document.querySelector('[role="option"]')?.textContent).toContain('long hair');

    await act(async () => render('short ha'));
    const suggestion = document.querySelector<HTMLElement>('[role="option"]')!;
    expect(suggestion.textContent).toContain('short hair');
    await act(async () => suggestion.click());
    expect(onChange).toHaveBeenCalledWith('short hair, ');
  } finally {
    await act(async () => root.unmount());
    container.remove();
  }
});

it('completes at the caret without removing the next phrase and keeps weighted text selected', async () => {
  const tags = parseTagCsv('long_hair,0,100,');
  const container = document.createElement('div');
  document.body.append(container);
  const root = createRoot(container);
  function Editor() {
    const [value, setValue] = useState('long ha blue sky, solo');
    return <PromptField id="prompt" value={value} onChange={setValue} tags={tags}
      style="spaces" className="" placeholder="" invalid={false} />;
  }
  try {
    await act(async () => root.render(<Editor />));
    const field = container.querySelector('textarea')!;
    await act(async () => { field.setSelectionRange(7, 7); field.focus(); });
    await act(async () => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true })));
    expect(field.value).toBe('long hair, blue sky, solo');
    expect(field.selectionStart).toBe(11);
    expect(document.execCommand).toHaveBeenCalledWith('insertText', false, 'ir,');
    await act(async () => field.setSelectionRange(11, 19));
    await act(async () => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', shiftKey: true, bubbles: true, cancelable: true })));
    expect(field.value).toBe('long hair, (blue sky:1.1), solo');
    expect(field.value.slice(field.selectionStart, field.selectionEnd)).toBe('(blue sky:1.1)');
    await act(async () => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', shiftKey: true, bubbles: true, cancelable: true })));
    expect(field.value).toBe('long hair, (blue sky:1.2), solo');
  } finally {
    await act(async () => root.unmount());
    container.remove();
  }
});
