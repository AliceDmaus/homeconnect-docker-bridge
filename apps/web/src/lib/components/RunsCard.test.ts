import { describe, expect, it, vi } from 'vitest';
import type { ConsumptionSettings, Run } from '$lib/api-types';
import { click, render } from '$lib/dom-testing';
import RunsCard from './RunsCard.svelte';

/**
 * The runs card lists the recorded runs. A single run can be removed (a test run, a wrong one),
 * only after a second tap, and the list is read again from the daemon afterwards.
 */
function run(started_ms: number): Run {
  return {
    started_ms,
    ended_ms: started_ms + 3_600_000,
    program: null,
    finished: true,
    energy_kwh: 0.78,
    cost: 0.21,
    detergent_ml: null,
    softener_ml: null,
  };
}

const SETTINGS: ConsumptionSettings = {
  price_per_kwh: null,
  price_entity: null,
  price_from_env: null,
  meters: { washer: 'sensor.washer_energy' },
};

function mount(stored: Run[], deleteRun: (slug: string, startedMs: number) => Promise<void>) {
  let list = stored;
  const api = {
    runs: vi.fn(() => Promise.resolve(list)),
    consumption: () => Promise.resolve(SETTINGS),
    deleteRun: vi.fn(async (slug: string, startedMs: number) => {
      await deleteRun(slug, startedMs);
      list = list.filter((entry) => entry.started_ms !== startedMs);
    }),
  };
  const view = render(RunsCard, { api, slug: 'washer', entities: [], programs: [] });
  return { api, view };
}

describe('runs_card_removes_a_single_run', () => {
  it('asks once more, then removes only that run', async () => {
    const { api, view } = mount([run(2_000), run(1_000)], () => Promise.resolve());
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('run')).toHaveLength(2);
    });

    click(view.queryAll('run-delete')[1] ?? null);
    expect(api.deleteRun).not.toHaveBeenCalled();
    click(view.query('run-delete-confirm'));

    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('run')).toHaveLength(1);
    });
    expect(api.deleteRun).toHaveBeenCalledWith('washer', 1_000);
    view.destroy();
  });

  it('keeps the run when the daemon refuses', async () => {
    const { api, view } = mount([run(1_000)], () => Promise.reject(new Error('no such run')));
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('run')).toHaveLength(1);
    });

    click(view.query('run-delete'));
    click(view.query('run-delete-confirm'));

    await vi.waitFor(() => {
      view.flush();
      expect(view.query('runs-message')?.textContent).toContain('no such run');
    });
    expect(api.deleteRun).toHaveBeenCalledOnce();
    expect(view.queryAll('run')).toHaveLength(1);
    view.destroy();
  });
});

describe('runs_card_shows_the_dosing', () => {
  it('puts what a washer dosed on its own line', async () => {
    const dosed = { ...run(1_000), detergent_ml: 62, softener_ml: 30 };
    const { view } = mount([dosed, run(500)], () => Promise.resolve());
    await vi.waitFor(() => {
      view.flush();
      expect(view.queryAll('run')).toHaveLength(2);
    });
    const lines = view.queryAll('run-dosing');
    expect(lines).toHaveLength(1);
    expect(lines[0]?.textContent).toContain('62');
    expect(lines[0]?.textContent).toContain('30');
    view.destroy();
  });
});
