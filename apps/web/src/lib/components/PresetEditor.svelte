<script lang="ts">
  /**
   * Changes one preset in place: its name and the values of the options it holds. The preset keeps
   * its id, so its Home Assistant button (and every dashboard button pressing it) keeps working;
   * deleting and saving anew would give it a new entity.
   *
   * Only the stored values change: the appliance is not contacted, and an option the programme
   * does not take is not added. The daemon refuses a value the option does not have; one that only
   * this programme does not take is refused when the preset starts. A number's bounds are not
   * enforced here: the live ones are those of the programme selected now, not of the preset's.
   */
  import type { EntityDescriptor, Preset } from '$lib/api-types';
  import { memberName } from '$lib/controls';
  import { presetText } from '$lib/presets';

  const {
    preset,
    entities,
    busy,
    onsave,
    oncancel,
  }: {
    preset: Preset;
    entities: EntityDescriptor[];
    busy: boolean;
    onsave: (name: string, options: Record<string, string>) => void;
    oncancel: () => void;
  } = $props();

  // A draft of the preset as it was when the editor opened; the card re-mounts it per preset.
  // svelte-ignore state_referenced_locally
  const draft = $state<{ name: string; values: Record<string, string> }>({
    name: preset.name,
    values: { ...preset.options },
  });

  type Kind = 'toggle' | 'choice' | 'number' | 'text';

  function entityFor(key: string): EntityDescriptor | undefined {
    return entities.find((candidate) => candidate.feature_key === key);
  }

  function kindOf(entity: EntityDescriptor | undefined, value: string): Kind {
    if (value === 'true' || value === 'false') return 'toggle';
    if (entity !== undefined && entity.options.length > 0) return 'choice';
    if (/^-?\d+(?:\.\d+)?$/u.test(value)) return 'number';
    return 'text';
  }

  /** The appliance's members, plus the stored one should the description not list it. */
  function members(entity: EntityDescriptor, current: string): string[] {
    return entity.options.includes(current) ? entity.options : [current, ...entity.options];
  }

  const rows = $derived(
    Object.keys(preset.options).map((key) => {
      const entity = entityFor(key);
      return {
        key,
        entity,
        label: entity?.label ?? key.split('.').at(-1) ?? key,
        kind: kindOf(entity, preset.options[key] ?? ''),
      };
    }),
  );
  const filled = $derived(
    rows.every((row) => row.kind !== 'number' || (draft.values[row.key] ?? '').trim() !== ''),
  );
  const valid = $derived(filled && draft.name.trim() !== '' && draft.name.trim().length <= 40);
</script>

<form
  class="flex flex-col gap-3"
  data-testid="preset-editor"
  onsubmit={(event) => {
    event.preventDefault();
    if (valid) onsave(draft.name.trim(), { ...draft.values });
  }}
>
  <label class="flex flex-col gap-1 text-xs font-medium">
    {presetText('presets.nameLabel')}
    <input
      data-testid="preset-edit-name"
      bind:value={draft.name}
      maxlength="40"
      class="bg-surface-strong h-10 min-w-0 rounded-full border px-4 text-sm font-normal"
    />
  </label>

  {#if rows.length === 0}
    <p class="text-muted-foreground text-xs">{presetText('presets.noOptions')}</p>
  {/if}

  {#each rows as row (row.key)}
    <label
      class="flex items-center justify-between gap-3 text-sm"
      data-testid="preset-edit-option"
      data-key={row.key}
    >
      <span class="min-w-0 flex-1">
        {row.label}{row.kind === 'number' && row.entity?.unit ? ` (${row.entity.unit})` : ''}
      </span>
      {#if row.kind === 'toggle'}
        <input
          type="checkbox"
          class="size-5 shrink-0"
          checked={draft.values[row.key] === 'true'}
          onchange={(event) => (draft.values[row.key] = String(event.currentTarget.checked))}
        />
      {:else if row.kind === 'choice' && row.entity !== undefined}
        <select
          bind:value={draft.values[row.key]}
          class="bg-surface-strong h-9 max-w-[55%] shrink-0 rounded-full border px-3 text-sm"
        >
          {#each members(row.entity, preset.options[row.key] ?? '') as member (member)}
            <option value={member}>{memberName(row.entity, member)}</option>
          {/each}
        </select>
      {:else if row.kind === 'number'}
        <input
          type="number"
          inputmode="decimal"
          required
          step="any"
          value={draft.values[row.key]}
          oninput={(event) => (draft.values[row.key] = event.currentTarget.value)}
          class="bg-surface-strong h-9 w-28 shrink-0 rounded-full border px-3 text-right text-sm tabular-nums"
        />
      {:else}
        <input
          bind:value={draft.values[row.key]}
          class="bg-surface-strong h-9 w-36 shrink-0 rounded-full border px-3 text-sm"
        />
      {/if}
    </label>
  {/each}

  <p class="text-muted-foreground text-xs">{presetText('presets.editHint')}</p>

  <div class="flex flex-wrap justify-end gap-2">
    <button
      type="button"
      data-testid="preset-edit-cancel"
      onclick={oncancel}
      class="press bg-surface-strong h-10 rounded-full border px-4 text-sm font-medium"
    >
      {presetText('presets.cancel')}
    </button>
    <button
      type="submit"
      data-testid="preset-edit-save"
      disabled={busy || !valid}
      class="press bg-primary text-primary-foreground h-10 rounded-full px-4 text-sm font-semibold disabled:opacity-50"
    >
      {presetText('presets.saveChanges')}
    </button>
  </div>
</form>
