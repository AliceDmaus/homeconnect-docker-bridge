<script lang="ts">
  /**
   * Everything the operator changes on the appliance below its programme card, laid out the way the
   * Home Connect app does: power, the programme's options, i-DOS, the start or end time, the
   * appliance's own settings, then the quick actions. Switched off, only power is offered.
   *
   * One {@link WriteGate} carries every write: confirmed first on an appliance that produces heat,
   * sent at once elsewhere.
   */
  import type { EntityDescriptor } from '$lib/api-types';
  import {
    confirmsWrites,
    controlText,
    memberName,
    powerControl,
    powerOffered,
    programmeRunning,
    timeControl,
  } from '$lib/controls';
  import { WriteGate, type Writer } from '$lib/write.svelte';
  import DosingCard from './DosingCard.svelte';
  import PowerCard from './PowerCard.svelte';
  import ProgrammeOptionsCard from './ProgrammeOptionsCard.svelte';
  import QuickActions from './QuickActions.svelte';
  import SettingsCards from './SettingsCards.svelte';
  import TimeCard from './TimeCard.svelte';
  import WriteConfirmation from './WriteConfirmation.svelte';

  const {
    entities,
    slug,
    role,
    write,
    index = 0,
  }: {
    entities: EntityDescriptor[];
    slug: string;
    role: string;
    write: Writer;
    index?: number;
  } = $props();

  const gate = new WriteGate();
  const confirmFirst = $derived(confirmsWrites(role));
  const power = $derived(powerOffered(role) ? powerControl(entities) : null);
  const time = $derived(timeControl(entities));
  const off = $derived(power !== null && !power.on);
  /**
   * While a programme runs, stop and pause (on the programme card) are offered, and the options
   * the appliance opens mid-run; everything else is locked.
   */
  const running = $derived(programmeRunning(entities));
  const locked = $derived(gate.busy || running);

  function send(entity: EntityDescriptor, value: string, shown?: string): void {
    const proposed = {
      featureKey: entity.feature_key ?? '',
      value,
      label: `${entity.label} → ${shown ?? memberName(entity, value)}`,
    };
    if (confirmFirst) {
      gate.propose(proposed);
    } else {
      void gate.send(slug, write, proposed);
    }
  }
</script>

{#if power !== null}
  <PowerCard control={power} busy={locked} {send} {index} />
{/if}

{#if running}
  <p
    class="glass text-muted-foreground rounded-2xl border px-4 py-3 text-sm"
    data-testid="controls-locked"
  >
    {controlText('controls.locked')}
  </p>
{/if}

<!-- Switched off: only the power card; nothing else can be set until it is on. -->
{#if !off}
  <ProgrammeOptionsCard {entities} busy={gate.busy} {running} {send} index={index + 1} />
  <DosingCard {entities} busy={locked} {send} index={index + 2} />
  {#if time !== null}
    <TimeCard control={time} busy={locked} {send} index={index + 2} />
  {/if}
  <SettingsCards {entities} busy={gate.busy} {running} {send} index={index + 2} />
  {#if !running}
    <QuickActions {entities} {slug} {role} {write} index={index + 3} />
  {/if}
{/if}

{#if confirmFirst}
  <WriteConfirmation {gate} {slug} {role} {write} />
{/if}
