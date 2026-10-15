import { describe, expect, it } from 'vitest';
import { galleryWindow } from './galleryWindow';

describe('gallery row window', () => {
  it('bounds mounted cards independently of the size of the library', () => {
    for (const count of [100, 1000, 10000]) {
      const visible = galleryWindow(count, 1200, 220, 720, 0);
      expect(visible.columns).toBe(5);
      expect(visible.start).toBe(0);
      expect(visible.end - visible.start).toBeLessThanOrEqual(20);
    }
  });

  it('includes an overscan row on either side while scrolling, including the last partial row', () => {
    const first = galleryWindow(997, 1200, 220, 720, 0);
    const middle = galleryWindow(997, 1200, 220, 720, (first.rowHeight + 20) * 10);
    expect(middle.start).toBe(45);
    expect(middle.end).toBeGreaterThan(55);
    const last = galleryWindow(997, 1200, 220, 720, 999999);
    expect(last.start).toBeLessThan(997);
    expect(last.end).toBe(997);
  });

  it('handles empty, narrow and resized grids without invalid geometry', () => {
    expect(galleryWindow(0, 0, 220, 0, 0)).toMatchObject({ start: 0, end: 0, rows: 0, columns: 1 });
    expect(galleryWindow(1000, 140, 160, 600, 0)).toMatchObject({ columns: 1 });
    const larger = galleryWindow(1000, 1200, 360, 720, 0);
    expect(larger.columns).toBe(3);
    expect(larger.end - larger.start).toBeLessThan(20);
  });
});
