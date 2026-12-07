<script lang="ts">
  /**
   * The appliance's own settings an operator reaches for, one card per kind: modes (a fridge's
   * super cooling, eco, vacation and sabbath modes), other switches (a child lock), lighting with
   * its brightness, and temperature setpoints.
   *
   * While a programme runs, only the settings the appliance reports writable now stay live: a
   * washer's child lock goes on and off mid-run.
   */
  import type { EntityDescriptor } from '$lib/api-types';
  import {
    controlText,
    lighting,
    modes,
    setpoints,
    settingSwitches,
    stepNumber,
    writableNow,
  } from '$lib/controls';
  import { enter } from '$lib/motion';
  import Stepper from './Stepper.svelte';

  const {
    entities,
    busy,
    running = false,
    send,
    index = 0,
  }: {
    entities: EntityDescriptor[];
    busy: boolean;
    running?: boolean;
    send: (entity: EntityDescriptor, value: string, shown?: string) => void;
    index?: number;
  } = $props();

  const switches = $derived(modes(entities));
  const others = $derived(settingSwitches(entities));
  const lights = $derived(lighting(entities));
  const temperatures = $derived(setpoints(entities));

  /** Brightness moves in tens, as on the appliance's own panel. */
  const LEVEL_STEP = 10;

  /** Whether `setting` is held: a write is in flight, or a programme runs and it is not open now. */
  function held(setting: EntityDescriptor): boolean {
    return busy || (running && !writableNow(setting));
  }

  function withUnit(value: string | null, unit: string | null): string {
    return value === null ? '—' : `${value} ${unit ?? ''}`.trim();
  }

  const CARD = 'glass flex flex-col gap-4 rounded-3xl border p-5';
  const CHIP =
    'press inline-flex items-center rounded-full border px-4 py-2 text-sm font-medium disabled:cursor-wait disabled:opacity-60';
</script>

{#snippet toggle(option: EntityDescriptor, testid: string)}
  {@const on = option.value === 'true'}
  <button
    type="button"
    data-testid={testid}
    data-key={option.feature_key}
    aria-pressed={on}
    disabled={held(option)}
    onclick={() =>
      send(
        option,
        on ? 'false' : 'true',
        on ? controlText('controls.off') : controlText('controls.on'),
      )}
    class={`${CHIP} ${
      on ? 'border-primary bg-primary/15 text-primary' : 'bg-surface-strong hover:bg-card'
    }`}
  >
    {option.label}
  </button>
{/snippet}

{#snippet switchCard(title: string, list: EntityDescriptor[], card: string, testid: string)}
  <section class={CARD} data-testid={card} in:enter|global={{ index }}>
    <span class="text-lg font-semibold tracking-tight">{title}</span>
    <div class="flex flex-wrap gap-2">
      {#each list as option (option.uid)}
        {@render toggle(option, testid)}
      {/each}
    </div>
  </section>
{/snippet}

{#if switches.length > 0}
  {@render switchCard(controlText('controls.modes'), switches, 'modes', 'mode-toggle')}
{/if}

{#if others.length > 0}
  {@render switchCard(
    controlText('controls.settings'),
    others,
    'setting-switches',
    'setting-toggle',
  )}
{/if}

{#if lights.switches.length + lights.levels.length > 0}
  <section class={CARD} data-testid="lighting" in:enter|global={{ index }}>
    <span class="text-lg font-semibold tracking-tight">{controlText('controls.lighting')}</span>
    <div class="flex flex-wrap gap-2">
      {#each lights.switches as option (option.uid)}
        {@render toggle(option, 'light-toggle')}
      {/each}
    </div>
    {#each lights.levels as level (level.uid)}
      {@const stepped = { ...level, step: Math.max(level.step ?? 1, LEVEL_STEP) }}
      <Stepper
        label={level.label}
        shown={withUnit(level.value, level.unit)}
        down={stepNumber(stepped, -1)}
        up={stepNumber(stepped, 1)}
        busy={held(level)}
        onstep={(value) => send(level, value, withUnit(value, level.unit))}
        testid="light-level"
      />
    {/each}
  </section>
{/if}

{#if temperatures.length > 0}
  <section class={CARD} data-testid="setpoints" in:enter|global={{ index }}>
    <span class="text-lg font-semibold tracking-tight">{controlText('controls.temperatures')}</span>
    {#each temperatures as setpoint (setpoint.uid)}
      <Stepper
        label={setpoint.label}
        shown={withUnit(setpoint.value, setpoint.unit)}
        down={stepNumber(setpoint, -1)}
        up={stepNumber(setpoint, 1)}
        busy={held(setpoint)}
        onstep={(value) => send(setpoint, value, withUnit(value, setpoint.unit))}
        testid="setpoint-step"
      />
    {/each}
  </section>
{/if}
