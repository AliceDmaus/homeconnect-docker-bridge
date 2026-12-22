<script lang="ts">
  /**
   * The operator's own presets for this appliance: a programme with its options, saved from what
   * the appliance holds now and started in one tap. Each preset is also a button in Home
   * Assistant.
   *
   * Starting needs remote start allowed at the appliance. With remote start off or the door open
   * a tap selects the preset (programme and options) instead, as the vendor app does, and it is
   * started at the appliance. The appliance's refusal is shown as it comes. Deleting asks once more inline, since the viewer refuses browser dialogs.
   *
   * On an appliance that produces heat a start asks once more too, like every other write there.
   *
   * The pencil changes a preset in place (name and option values), keeping its id and so its Home
   * Assistant button.
   */
  import type { ApiClient } from '$lib/api';
  import type { EntityDescriptor, Preset, ProgramDescriptor } from '$lib/api-types';
  import { confirmsWrites, memberName, writableNow } from '$lib/controls';
  import { startBlock } from '$lib/programme';
  import { presetText } from '$lib/presets';
  import { Pencil, Play, Plus, Star, X } from '$lib/icons';
  import PresetEditor from './PresetEditor.svelte';
  import { enter } from '$lib/motion';

  const {
    api,
    slug,
    role,
    entities,
    programs,
    index = 0,
  }: {
    api: Pick<
      ApiClient,
      'presets' | 'savePreset' | 'updatePreset' | 'deletePreset' | 'startPreset'
    >;
    slug: string;
    role: string;
    entities: EntityDescriptor[];
    programs: ProgramDescriptor[];
    index?: number;
  } = $props();

  let presets = $state<Preset[]>([]);
  let name = $state('');
  let busy = $state(false);
  let message = $state<{ text: string; bad: boolean } | null>(null);
  let confirming = $state<string | null>(null);
  /** The preset whose start waits for the second tap, on an appliance that produces heat. */
  let starting = $state<string | null>(null);
  /** The preset whose editor is open. */
  let editing = $state<string | null>(null);

  const selected = $derived(
    entities.find((entity) => entity.feature_key?.endsWith('Root.SelectedProgram') === true)
      ?.value ?? null,
  );
  const canSave = $derived(selected !== null && selected !== '0' && name.trim() !== '');
  /** Why the appliance would refuse a start now: remote start off, or the door open. */
  const block = $derived(startBlock(entities));
  /**
   * Whether the appliance takes no programme at all now: a washer switched off reports its
   * selection read-only, and is reached again once remote start is on at the appliance.
   */
  const unreachable = $derived.by(() => {
    const selection = entities.find(
      (entity) => entity.feature_key?.endsWith('Root.SelectedProgram') === true,
    );
    return (
      selection !== undefined &&
      selection.access !== null &&
      selection.access !== undefined &&
      !writableNow(selection)
    );
  });

  async function load(): Promise<void> {
    try {
      presets = await api.presets(slug);
    } catch {
      presets = [];
    }
  }

  $effect(() => {
    void slug;
    void load();
  });

  function failure(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
  }

  async function save(): Promise<void> {
    busy = true;
    message = null;
    try {
      const saved = await api.savePreset(slug, name.trim());
      name = '';
      await load();
      message = { text: presetText('presets.saved', { name: saved.name }), bad: false };
    } catch (error) {
      message = { text: failure(error), bad: true };
    } finally {
      busy = false;
    }
  }

  function requestStart(preset: Preset): void {
    if (confirmsWrites(role) && !unreachable) {
      message = null;
      starting = starting === preset.id ? null : preset.id;
      return;
    }
    void start(preset);
  }

  async function start(preset: Preset): Promise<void> {
    starting = null;
    if (unreachable) {
      message = { text: presetText('presets.remoteStartNeeded'), bad: true };
      return;
    }
    busy = true;
    message = null;
    // Held back at the appliance: the server selects instead of starting.
    const selectsOnly = block !== null;
    try {
      const outcome = await api.startPreset(slug, preset.id);
      message =
        outcome.outcome === 'accepted'
          ? {
              text: presetText(selectsOnly ? 'presets.selected' : 'presets.started', {
                name: preset.name,
              }),
              bad: false,
            }
          : { text: presetText('presets.refused', { reason: outcome.reason }), bad: true };
    } catch (error) {
      message = { text: failure(error), bad: true };
    } finally {
      busy = false;
    }
  }

  async function update(
    preset: Preset,
    newName: string,
    options: Record<string, string>,
  ): Promise<void> {
    busy = true;
    message = null;
    try {
      const saved = await api.updatePreset(slug, preset.id, { name: newName, options });
      editing = null;
      await load();
      message = { text: presetText('presets.changed', { name: saved.name }), bad: false };
    } catch (error) {
      message = { text: failure(error), bad: true };
    } finally {
      busy = false;
    }
  }

  async function remove(preset: Preset): Promise<void> {
    busy = true;
    confirming = null;
    try {
      await api.deletePreset(slug, preset.id);
      await load();
    } catch (error) {
      message = { text: failure(error), bad: true };
    } finally {
      busy = false;
    }
  }

  /** "Cotton · 40 °C · 1400 rpm · Wrinkle guard": the programme, then what the options say. */
  function summary(preset: Preset): string {
    const programme =
      programs.find((program) => program.feature_key === preset.program)?.label ?? preset.program;
    const parts = Object.entries(preset.options).flatMap(([key, value]) => {
      const entity = entities.find((candidate) => candidate.feature_key === key);
      if (entity === undefined || value === 'false' || value === 'Off') return [];
      return [value === 'true' ? entity.label : memberName(entity, value)];
    });
    return [programme, ...parts.slice(0, 4)].join(' · ');
  }
</script>

<section
  class="glass flex flex-col gap-4 rounded-3xl border p-5"
  data-testid="presets"
  in:enter|global={{ index }}
>
  <span class="flex items-center gap-2 text-lg font-semibold tracking-tight">
    <Star class="text-primary size-5" aria-hidden="true" />
    {presetText('presets.title')}
  </span>

  {#if presets.length === 0}
    <p class="text-muted-foreground text-sm">{presetText('presets.empty')}</p>
  {/if}

  {#each presets as preset (preset.id)}
    <div
      class="bg-surface-strong/60 flex flex-col gap-3 rounded-2xl border p-3"
      data-testid="preset"
      data-id={preset.id}
    >
      <div class="flex items-center gap-3">
        <button
          type="button"
          data-testid="preset-start"
          disabled={busy || block === 'running'}
          title={unreachable
            ? presetText('presets.remoteStartNeeded')
            : block === 'running'
              ? presetText('presets.running')
              : block === 'remoteStart'
                ? presetText('presets.remoteStartOff')
                : block === 'doorOpen'
                  ? presetText('presets.doorOpen')
                  : undefined}
          onclick={() => requestStart(preset)}
          aria-label={presetText('presets.start', { name: preset.name })}
          class="press bg-primary text-primary-foreground flex size-10 shrink-0 items-center justify-center rounded-full disabled:opacity-60"
        >
          <Play class="size-4" aria-hidden="true" />
        </button>
        <div class="flex min-w-0 flex-1 flex-col">
          <span class="truncate font-semibold">{preset.name}</span>
          <span class="text-muted-foreground truncate text-xs">{summary(preset)}</span>
        </div>
        <button
          type="button"
          data-testid="preset-edit"
          disabled={busy}
          onclick={() => {
            confirming = null;
            editing = editing === preset.id ? null : preset.id;
          }}
          aria-label={presetText('presets.edit', { name: preset.name })}
          aria-expanded={editing === preset.id}
          class="press text-muted-foreground hover:text-foreground flex size-8 shrink-0 items-center justify-center rounded-full"
        >
          <Pencil class="size-4" aria-hidden="true" />
        </button>
        {#if confirming === preset.id}
          <button
            type="button"
            data-testid="preset-delete-confirm"
            disabled={busy}
            onclick={() => void remove(preset)}
            class="press text-destructive rounded-full border px-3 py-1.5 text-xs font-semibold"
          >
            {presetText('presets.confirmDelete')}
          </button>
        {:else}
          <button
            type="button"
            data-testid="preset-delete"
            disabled={busy}
            onclick={() => (confirming = preset.id)}
            aria-label={presetText('presets.delete', { name: preset.name })}
            class="press text-muted-foreground hover:text-foreground flex size-8 items-center justify-center rounded-full"
          >
            <X class="size-4" aria-hidden="true" />
          </button>
        {/if}
      </div>
      {#if starting === preset.id}
        <div
          class="flex flex-wrap items-center justify-between gap-2"
          data-testid="preset-start-question"
        >
          <span class="text-destructive min-w-0 flex-1 text-xs font-medium">
            {presetText('presets.confirmHeat')}
          </span>
          <button
            type="button"
            data-testid="preset-start-cancel"
            onclick={() => (starting = null)}
            class="press rounded-full border px-3 py-1.5 text-xs font-semibold"
          >
            {presetText('presets.cancel')}
          </button>
          <button
            type="button"
            data-testid="preset-start-confirm"
            disabled={busy || block === 'running'}
            onclick={() => void start(preset)}
            class="press text-destructive rounded-full border px-3 py-1.5 text-xs font-semibold disabled:opacity-50"
          >
            {presetText('presets.confirmStart')}
          </button>
        </div>
      {/if}
      {#if editing === preset.id}
        <PresetEditor
          {preset}
          {entities}
          {busy}
          onsave={(newName, options) => void update(preset, newName, options)}
          oncancel={() => (editing = null)}
        />
      {/if}
    </div>
  {/each}

  <form
    class="flex flex-wrap items-center gap-2"
    onsubmit={(event) => {
      event.preventDefault();
      if (canSave) void save();
    }}
  >
    <input
      data-testid="preset-name"
      bind:value={name}
      maxlength="40"
      placeholder={presetText('presets.namePlaceholder')}
      class="bg-surface-strong h-10 min-w-0 flex-1 rounded-full border px-4 text-sm"
    />
    <button
      type="submit"
      data-testid="preset-save"
      disabled={busy || !canSave || block === 'running'}
      class="press bg-surface-strong hover:bg-card inline-flex h-10 items-center gap-1.5 rounded-full border px-4 text-sm font-medium disabled:opacity-50"
    >
      <Plus class="size-4" aria-hidden="true" />
      {presetText('presets.save')}
    </button>
  </form>
  {#if selected === null || selected === '0'}
    <p class="text-muted-foreground text-xs">{presetText('presets.needProgramme')}</p>
  {/if}

  {#if message !== null}
    <p
      class={`text-sm font-medium ${message.bad ? 'text-destructive' : 'text-success'}`}
      data-testid="preset-message"
    >
      {message.text}
    </p>
  {/if}
</section>
