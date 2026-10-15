import { expect, it } from 'vitest';
import { normalizeSettings } from './preferences';
import { DEFAULT_SETTINGS } from './types';

it('starts with no personal server or automatic remote connection', () => {
  expect(DEFAULT_SETTINGS.profiles[0]).toEqual({ id: 'desktop', name: 'My server', url: '' });
});
it('recovers malformed saved settings safely', () => {
  for (const value of [null, [], {}, { profiles: [null, { id: 1 }] }]) {
    expect(normalizeSettings(value).profiles).toEqual(DEFAULT_SETTINGS.profiles);
  }
  const recovered = normalizeSettings({
    profiles: [
      { id: 'one', name: 'Kept', url: 'https://gpu.example/comfy/', ssh: 'gpu', service: 'comfyui.service' },
      { id: 'one', url: 'http://duplicate.example' },
      { id: 'bad', url: 'https://user:secret@invalid.example' },
    ], activeProfile: 'missing', theme: 'broken', cacheMb: Infinity,
  });
  expect(recovered.profiles).toHaveLength(2);
  expect(recovered.profiles[0]).toEqual({ id: 'one', name: 'Kept', url: 'https://gpu.example/comfy', ssh: 'gpu', service: 'comfyui.service' });
  expect(recovered.profiles[1].url).toBe('');
  expect(recovered.activeProfile).toBe('one');
  expect(recovered.theme).toBe('system');
  expect(recovered.cacheMb).toBe(256);
});
