import { describe, expect, it, vi } from 'vitest';
import type { EntityDescriptor, Preset } from '$lib/api-types';
import { click, render, select, type } from '$lib/dom-testing';
import PresetsCard from './PresetsCard.svelte';

/**
 * A preset is changed in place: name and option values, keeping its id, so the Home Assistant
 * button pressing it keeps working.
 */
const TEMP = 'LaundryCare.Washer.Option.Temperature';
const PREWASH = 'LaundryCare.Washer.Option.Prewash';

function entity(key: string, options: string[]): EntityDescriptor {
  return {
    uid: 1,
    feature_key: key,
    feature_path: null,
    access: 'readWrite',
    writable: true,
    options,
    label: key.split('.').at(-1) ?? key,
    label_source: 'derived',
    description: null,
    option_labels: {},
    value: null,
    prominent: false,
    available: true,
    min: null,
    max: null,
    step: null,
    unit: null,
  };
}

const STORED: Preset = {
  id: 'towels',
  name: 'Towels',
  program: 'P',
  options: { [TEMP]: 'GC40', [PREWASH]: 'false' },
};

function mount(role = 'washer', stored = STORED) {
  let list = [stored];
  const api = {
    presets: vi.fn(() => Promise.resolve(list)),
    savePreset: vi.fn(),
    deletePreset: vi.fn(),
    startPreset: vi.fn(() => Promise.resolve({ outcome: 'accepted' as const })),
    updatePreset: vi.fn(
      (_slug: string, id: string, update: { name: string; options: Record<string, string> }) => {
        const saved = { ...STORED, id, name: update.name, options: update.options };
        list = [saved];
        return Promise.resolve(saved);
      },
    ),
  };
  const entities = [entity(TEMP, ['GC30', 'GC40', 'GC60']), entity(PREWASH, [])];
  const view = render(PresetsCard, { api, slug: 'washer', role, entities, programs: [] });
  return { api, view };
}

describe('presets_card_edits_a_preset_in_place', () => {
  it('sends the new name and option values under the same id', async () => {
    const { api, view } = mount();
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('preset')).toHaveLength(1);
    });

    click(view.query('preset-edit'));
    view.flush();
    expect(view.query('preset-editor')).not.toBeNull();

    type(view.query('preset-edit-name'), 'Big towels');
    const rows = view.queryAll('preset-edit-option');
    select(rows.find((row) => row.dataset.key === TEMP)?.querySelector('select') ?? null, 'GC60');
    click(rows.find((row) => row.dataset.key === PREWASH)?.querySelector('input') ?? null);
    view.flush();
    click(view.query('preset-edit-save'));

    await vi.waitFor(() => {
      view.flush();
      expect(view.query('preset-editor')).toBeNull();
    });
    expect(api.updatePreset).toHaveBeenCalledWith('washer', 'towels', {
      name: 'Big towels',
      options: { [TEMP]: 'GC60', [PREWASH]: 'true' },
    });
    expect(api.deletePreset).not.toHaveBeenCalled();
    view.destroy();
  });

  it('changes nothing when cancelled', async () => {
    const { api, view } = mount();
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('preset')).toHaveLength(1);
    });
    click(view.query('preset-edit'));
    view.flush();
    click(view.query('preset-edit-cancel'));
    view.flush();
    expect(view.query('preset-editor')).toBeNull();
    expect(api.updatePreset).not.toHaveBeenCalled();
    view.destroy();
  });

  it('cannot save an emptied number', async () => {
    const { api, view } = mount('washer', { ...STORED, options: { [PREWASH]: '40' } });
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('preset')).toHaveLength(1);
    });
    click(view.query('preset-edit'));
    type(view.query('preset-edit-option')?.querySelector('input') ?? null, '');
    expect(view.query('preset-edit-save')?.hasAttribute('disabled')).toBe(true);
    expect(api.updatePreset).not.toHaveBeenCalled();
    view.destroy();
  });
});

describe('presets_card_asks_before_a_hot_start', () => {
  it.each([
    ['oven', true],
    ['washer', false],
  ])('%s: asks first is %s', async (role, asks) => {
    const { api, view } = mount(role);
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('preset')).toHaveLength(1);
    });
    click(view.query('preset-start'));
    expect(api.startPreset).toHaveBeenCalledTimes(asks ? 0 : 1);
    if (asks) {
      click(view.query('preset-start-confirm'));
      expect(api.startPreset).toHaveBeenCalledExactlyOnceWith('washer', 'towels');
    }
    view.destroy();
  });
});
