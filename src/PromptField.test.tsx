// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { PromptField } from './PromptField';
import { parseTagCsv } from './tags';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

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
