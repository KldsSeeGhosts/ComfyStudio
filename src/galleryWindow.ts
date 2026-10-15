import { useLayoutEffect, useRef, useState } from 'react';

/** Fixed captions keep row geometry predictable without measuring every image. */
export function galleryWindow(count: number, width: number, minimum: number, viewport: number, scroll: number,
  columnGap = 14, rowGap = 20) {
  const columns = Math.max(1, Math.floor((Math.max(0, width) + columnGap) / (minimum + columnGap)));
  const tileWidth = Math.max(0, (width - (columns - 1) * columnGap) / columns);
  const rowHeight = tileWidth * 1216 / 832 + 63;
  const pitch = rowHeight + rowGap;
  const rows = Math.ceil(count / columns);
  const startRow = Math.max(0, Math.min(rows - 1, Math.floor(Math.max(0, scroll) / pitch) - 1));
  const endRow = Math.min(rows, Math.ceil((Math.max(0, scroll) + viewport) / pitch) + 1);
  return { columns, rowHeight, rows, start: startRow * columns, end: Math.min(count, Math.max(startRow + 1, endRow) * columns) };
}

export function useGalleryWindow(count: number, size: number, reset = '') {
  const pageRef = useRef<HTMLElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const previousReset = useRef(reset);
  const [window, setWindow] = useState(() => galleryWindow(count, 0, size, 0, 0));
  useLayoutEffect(() => {
    const page = pageRef.current, grid = gridRef.current;
    if (!page || !grid) return;
    if (previousReset.current !== reset) page.scrollTop = 0;
    previousReset.current = reset;
    let frame = 0;
    let width = 0, top = 0, viewport = 0, minimum = size, columnGap = 14, rowGap = 20;
    const update = () => {
      frame = 0;
      const next = galleryWindow(count, width, minimum, viewport, page.scrollTop - top, columnGap, rowGap);
      setWindow(previous => Object.keys(next).every(key => next[key as keyof typeof next] === previous[key as keyof typeof next]) ? previous : next);
    };
    const measure = () => {
      const style = getComputedStyle(grid);
      width = grid.clientWidth - parseFloat(style.paddingLeft || '0') - parseFloat(style.paddingRight || '0');
      top = grid.getBoundingClientRect().top - page.getBoundingClientRect().top + page.scrollTop;
      viewport = page.clientHeight;
      minimum = matchMedia('(max-width: 599px)').matches ? Math.min(160, size) : size;
      columnGap = parseFloat(style.columnGap) || 14;
      rowGap = parseFloat(style.rowGap) || 20;
      update();
    };
    const scroll = () => { if (!frame) frame = requestAnimationFrame(update); };
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(page);
    observer?.observe(grid);
    page.addEventListener('scroll', scroll, { passive: true });
    globalThis.addEventListener('resize', measure);
    measure();
    return () => {
      observer?.disconnect();
      page.removeEventListener('scroll', scroll);
      globalThis.removeEventListener('resize', measure);
      cancelAnimationFrame(frame);
    };
  }, [count, size, reset]);
  return { pageRef, gridRef, ...window };
}
