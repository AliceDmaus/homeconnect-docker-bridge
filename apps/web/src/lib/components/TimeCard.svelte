<script lang="ts">
  /**
   * When the programme starts or ends: stepped by half an hour with − and +, or set to a clock time
   * directly ("ready at 17:30"), the way the Home Connect app offers it. The appliance takes a
   * relative number of seconds; the clock time is converted, rounded to its step and kept inside
   * its bounds.
   */
  import type { EntityDescriptor } from '$lib/api-types';
  import {
    clockForRelative,
    controlText,
    relativeForClock,
    stepNumber,
    type TimeControl,
  } from '$lib/controls';
  import { enter } from '$lib/motion';
  import Stepper from './Stepper.svelte';

  const {
    control,
    busy,
    send,
    index = 0,
  }: {
    control: TimeControl;
    busy: boolean;
    send: (entity: EntityDescriptor, value: string, shown?: string) => void;
    index?: number;
  } = $props();

  /** Half an hour, the step the app moves a start or end time by. */
  const TIME_STEP = 1800;

  /** A clock time this many seconds from now, `18:37`. */
  function clockIn(seconds: number): string {
    return new Date(Date.now() + seconds * 1000).toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
    });
  }

  function timeText(value: string | null): string {
    const seconds = Number(value);
    if (value === null || !Number.isFinite(seconds)) return '—';
    if (control.kind === 'start' && seconds === 0) return controlText('controls.now');
    return `${control.kind === 'end' ? 'ca. ' : ''}${clockIn(seconds)}`;
  }

  function timeStep(direction: -1 | 1): string | null {
    const entity = control.entity;
    const step = entity.step !== null && entity.step >= TIME_STEP ? entity.step : TIME_STEP;
    // No declared minimum still means no time in the past.
    return stepNumber({ ...entity, step, min: entity.min ?? 0 }, direction);
  }

  function pick(clock: string): void {
    const value = relativeForClock(control.entity, clock);
    if (value !== null && value !== control.entity.value) {
      send(control.entity, value, timeText(value));
    }
  }
</script>

<section
  class="glass flex flex-col gap-4 rounded-3xl border p-5"
  data-testid="programme-time"
  in:enter|global={{ index }}
>
  <span class="text-lg font-semibold tracking-tight">{controlText('controls.time')}</span>
  <Stepper
    label={control.kind === 'start'
      ? controlText('controls.startTime')
      : controlText('controls.endTime')}
    shown={timeText(control.entity.value)}
    down={timeStep(-1)}
    up={timeStep(1)}
    {busy}
    onstep={(value) => send(control.entity, value, timeText(value))}
    testid="programme-time-step"
  />
  <label class="flex items-center justify-between gap-3">
    <span class="text-muted-foreground text-sm">
      {control.kind === 'start' ? controlText('controls.startAt') : controlText('controls.readyAt')}
    </span>
    <input
      type="time"
      data-testid="programme-time-clock"
      disabled={busy}
      value={clockForRelative(control.entity.value)}
      onchange={(event) => pick(event.currentTarget.value)}
      class="bg-surface-strong h-10 rounded-full border px-4 text-sm font-semibold tabular-nums disabled:opacity-60"
    />
  </label>
</section>
