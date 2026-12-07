<script lang="ts">
  /**
   * The selected programme's options, laid out like the Home Connect app: the recommended load,
   * two or three choices side by side, temperature and spin speed with − and +, on/off options as
   * buttons, and "Advanced" with switch-and-pick options and the rest stepped.
   *
   * While a programme runs, only the options the appliance reports writable now stay live: a
   * dishwasher takes "silence on demand" or VarioSpeed mid-run, and nothing else.
   */
  import type { EntityDescriptor } from '$lib/api-types';
  import {
    controlText,
    loadRecommendation,
    memberName,
    programmeOptions,
    stepMember,
    writableNow,
  } from '$lib/controls';
  import { enter } from '$lib/motion';
  import AdvancedOption from './AdvancedOption.svelte';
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

  const options = $derived(programmeOptions(entities));
  const load = $derived(loadRecommendation(entities));
  const anyOption = $derived(
    options.choices.length +
      options.steps.length +
      options.toggles.length +
      options.switched.length +
      options.more.length >
      0 || load !== null,
  );

  /** Whether `option` is held: a write is in flight, or a programme runs and it is not open now. */
  function held(option: EntityDescriptor): boolean {
    return busy || (running && !writableNow(option));
  }

  function memberText(entity: EntityDescriptor): string {
    return entity.value === null ? '—' : memberName(entity, entity.value);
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

{#if anyOption}
  <section class={CARD} data-testid="programme-options" in:enter|global={{ index }}>
    {#if load !== null}
      <p class="bg-primary/10 text-primary rounded-2xl px-4 py-3 text-sm" data-testid="load">
        {controlText('controls.load')}:
        <span class="font-semibold"
          >{controlText('controls.loadValue', { kg: load.toLocaleString() })}</span
        >
      </p>
    {/if}

    {#each options.choices as option (option.uid)}
      <div class="flex flex-col gap-2" data-testid="programme-option" data-key={option.feature_key}>
        <span class="text-muted-foreground text-xs font-medium">{option.label}</span>
        <div class="flex flex-wrap gap-2">
          {#each option.options as member (member)}
            {@const chosen = option.value === member}
            <button
              type="button"
              data-testid="programme-option-value"
              data-value={member}
              aria-pressed={chosen}
              disabled={held(option) || chosen}
              onclick={() => send(option, member)}
              class={`${CHIP} ${
                chosen
                  ? 'border-primary bg-primary/15 text-primary'
                  : 'bg-surface-strong hover:bg-card'
              }`}
            >
              {memberName(option, member)}
            </button>
          {/each}
        </div>
      </div>
    {/each}

    {#each options.steps as option (option.uid)}
      <Stepper
        label={option.label}
        shown={memberText(option)}
        down={stepMember(option, -1)}
        up={stepMember(option, 1)}
        busy={held(option)}
        onstep={(value) => send(option, value)}
        testid="programme-option-step"
      />
    {/each}

    {#if options.toggles.length > 0}
      <div class="flex flex-col gap-2">
        <span class="text-lg font-semibold tracking-tight">{controlText('controls.options')}</span>
        <div class="flex flex-wrap gap-2">
          {#each options.toggles as option (option.uid)}
            {@render toggle(option, 'programme-option-toggle')}
          {/each}
        </div>
      </div>
    {/if}

    {#if options.switched.length + options.more.length > 0}
      <div class="flex flex-col gap-3">
        <span class="text-lg font-semibold tracking-tight">{controlText('controls.more')}</span>
        {#each options.switched as option (option.uid)}
          <AdvancedOption {option} busy={held(option)} {send} />
        {/each}
        {#each options.more as option (option.uid)}
          <Stepper
            label={option.label}
            shown={memberText(option)}
            down={stepMember(option, -1)}
            up={stepMember(option, 1)}
            busy={held(option)}
            onstep={(value) => send(option, value)}
            testid="programme-option-more"
          />
        {/each}
      </div>
    {/if}
  </section>
{/if}
