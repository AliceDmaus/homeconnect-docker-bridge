<script lang="ts">
  /**
   * The appliance's recorded runs: this month's totals, then the latest runs with programme, when,
   * how long, the energy the meter counted and what it cost, and on a washer what it dosed.
   *
   * Refetched when the operation state changes, since a run is recorded when a programme ends.
   * A single run can be removed (a test run, a wrong one) after a second tap.
   */
  import type { ApiClient } from '$lib/api';
  import type { EntityDescriptor, ProgramDescriptor, Run } from '$lib/api-types';
  import { History, X } from '$lib/icons';
  import { enter } from '$lib/motion';
  import { costText, kwhText, monthTotals, runDuration, runText, whenText } from '$lib/runs';

  const {
    api,
    slug,
    entities,
    programs,
    index = 0,
  }: {
    api: Pick<ApiClient, 'runs' | 'deleteRun' | 'consumption'>;
    slug: string;
    entities: EntityDescriptor[];
    programs: ProgramDescriptor[];
    index?: number;
  } = $props();

  /** How many runs the card lists; the month's totals count them all. */
  const SHOWN = 8;

  let runs = $state<Run[]>([]);
  let metered = $state(true);
  /** The run whose removal waits for the second tap. */
  let confirming = $state<number | null>(null);
  let busy = $state(false);
  let message = $state<string | null>(null);

  const operation = $derived(
    entities.find((entity) => entity.feature_key?.endsWith('Status.OperationState') === true)
      ?.value ?? null,
  );
  const totals = $derived(monthTotals(runs));

  function fetchRuns(): void {
    void api
      .runs(slug)
      .then((list) => (runs = list))
      .catch(() => (runs = []));
  }

  /**
   * After the operation state changes, a run may just have ended: its energy arrives a few
   * seconds later and a washer's dosing about 90 s later, so the list is read again then.
   */
  const LATER_MS = [5_000, 100_000];

  $effect(() => {
    void operation;
    void slug;
    fetchRuns();
    const timers = LATER_MS.map((delay) => setTimeout(fetchRuns, delay));
    return () => {
      for (const timer of timers) clearTimeout(timer);
    };
  });

  $effect(() => {
    void slug;
    void api
      .consumption()
      .then((settings) => (metered = settings.meters[slug] !== undefined))
      .catch(() => (metered = true));
  });

  async function remove(run: Run): Promise<void> {
    busy = true;
    confirming = null;
    message = null;
    try {
      await api.deleteRun(slug, run.started_ms);
      runs = await api.runs(slug);
    } catch (error) {
      message = error instanceof Error ? error.message : String(error);
    } finally {
      busy = false;
    }
  }

  function programme(run: Run): string {
    return (
      programs.find((program) => program.feature_key === run.program)?.label ??
      runText('runs.unknownProgramme')
    );
  }

  function details(run: Run): string {
    const parts = [runDuration(run)];
    if (run.energy_kwh !== null) parts.push(kwhText(run.energy_kwh));
    if (!run.finished) parts.push(runText('runs.aborted'));
    return parts.join(' · ');
  }

  /** What a washer dosed, on its own line so a phone does not cut it off; empty otherwise. */
  function dosing(run: Run): string {
    const parts: string[] = [];
    if (run.detergent_ml !== null) parts.push(runText('runs.detergent', { ml: run.detergent_ml }));
    if (run.softener_ml !== null) parts.push(runText('runs.softener', { ml: run.softener_ml }));
    return parts.join(' · ');
  }
</script>

<section
  class="glass flex flex-col gap-4 rounded-3xl border p-5"
  data-testid="runs"
  in:enter|global={{ index }}
>
  <span class="flex items-center gap-2 text-lg font-semibold tracking-tight">
    <History class="text-primary size-5" aria-hidden="true" />
    {runText('runs.title')}
  </span>

  {#if runs.length === 0}
    <p class="text-muted-foreground text-sm">{runText('runs.empty')}</p>
  {:else}
    <div
      class="bg-primary/10 text-primary flex flex-wrap items-baseline justify-between gap-2 rounded-2xl px-4 py-3 text-sm"
      data-testid="runs-month"
    >
      <span class="font-medium">{runText('runs.month', { runs: totals.runs })}</span>
      {#if totals.measured}
        <span class="font-semibold tabular-nums">
          {kwhText(totals.kwh)} · {costText(totals.cost)}
        </span>
      {/if}
    </div>

    <ul class="flex flex-col gap-2">
      {#each runs.slice(0, SHOWN) as run (run.started_ms)}
        <li
          class="bg-surface-strong/60 flex items-center justify-between gap-3 rounded-2xl border px-4 py-3"
          data-testid="run"
        >
          <div class="flex min-w-0 flex-col">
            <span class="truncate text-sm font-semibold">{programme(run)}</span>
            <span class="text-muted-foreground text-xs">
              {whenText(run.started_ms)} · {details(run)}
            </span>
            {#if dosing(run) !== ''}
              <span class="text-muted-foreground text-xs" data-testid="run-dosing">
                {dosing(run)}
              </span>
            {/if}
          </div>
          <div class="flex shrink-0 items-center gap-1">
            {#if run.cost !== null}
              <span class="text-sm font-semibold tabular-nums">{costText(run.cost)}</span>
            {/if}
            {#if confirming === run.started_ms}
              <button
                type="button"
                data-testid="run-delete-confirm"
                disabled={busy}
                onclick={() => void remove(run)}
                class="press text-destructive rounded-full border px-3 py-1.5 text-xs font-semibold"
              >
                {runText('runs.confirmDelete')}
              </button>
            {:else}
              <button
                type="button"
                data-testid="run-delete"
                disabled={busy}
                onclick={() => (confirming = run.started_ms)}
                aria-label={runText('runs.delete', { name: programme(run) })}
                class="press text-muted-foreground hover:text-foreground flex size-8 items-center justify-center rounded-full"
              >
                <X class="size-4" aria-hidden="true" />
              </button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  {#if message !== null}
    <p class="text-destructive text-xs" data-testid="runs-message">{message}</p>
  {/if}

  {#if !metered}
    <p class="text-muted-foreground text-xs">{runText('runs.noMeter')}</p>
  {/if}
</section>
