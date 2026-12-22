/**
 * What an operator changes on the appliance itself, arranged the way the Home Connect app does:
 * power, the selected programme's options (choices, steps, on/off), the start or end time, and
 * setpoints such as a fridge's temperatures. Pure functions over the entity list;
 * `ApplianceControls.svelte` renders them.
 *
 * Everything follows what the appliance says *now*: an option the selected programme does not use
 * is reported unavailable or read-only and is left out rather than offered and refused.
 */
import type { EntityDescriptor } from './api-types';
import { isHeating, offersPower, optionLabel } from './appliance';
import { t } from './i18n.svelte';
import type { MessageKey } from './i18n/en';
import { DOSING_OPTION } from './dosing';
import { programmeRuns } from './programme';

/** The member that switches the appliance off, in the order appliances usually declare them. */
const OFF_MEMBERS = ['Off', 'Standby', 'MainsOff'] as const;

export interface PowerControl {
  readonly entity: EntityDescriptor;
  readonly on: boolean;
  /** The member a press sends: `On` while off, the appliance's own off word while on. */
  readonly next: string;
}

function byKey(
  entities: readonly EntityDescriptor[],
  suffix: string,
): EntityDescriptor | undefined {
  return entities.find((entity) => entity.feature_key?.endsWith(suffix) === true);
}

/** The power switch, when the appliance has a writable one with an `On` and an off member. */
export function powerControl(entities: readonly EntityDescriptor[]): PowerControl | null {
  const entity = byKey(entities, 'Setting.PowerState');
  if (entity === undefined || !entity.writable || !entity.options.includes('On')) {
    return null;
  }
  const off = OFF_MEMBERS.find((member) => entity.options.includes(member));
  if (off === undefined) {
    return null;
  }
  const on = entity.value === 'On';
  return { entity, on, next: on ? off : 'On' };
}

function isBooleanValue(value: string | null): boolean {
  return value === 'true' || value === 'false';
}

/** Writable now: offered by the appliance and accepting writes. */
function changeable(entity: EntityDescriptor): boolean {
  return entity.available && entity.writable && entity.access === 'readWrite';
}

/** Steps shown first, in this order; the rest of the steps are "more". */
const LEADING_STEPS = ['Option.Temperature', 'Option.SpinSpeed'];

export interface ProgrammeOptions {
  /** Two or three members, shown side by side (`Washing` / `WashingAndDrying` / `Drying`). */
  readonly choices: EntityDescriptor[];
  /** Temperature and spin speed: many ordered members, stepped with − and +. */
  readonly steps: EntityDescriptor[];
  /** On/off options, one button each. */
  readonly toggles: EntityDescriptor[];
  /**
   * Many-member options with an `Off` member (stains, extra rinsing, soaking): a switch, and the
   * members to pick from while it is on, as the app shows them under "Advanced".
   */
  readonly switched: EntityDescriptor[];
  /** Every other many-member option, stepped like `steps` under "More". */
  readonly more: EntityDescriptor[];
}

/** The selected programme's options an operator can change now, sorted by name in each group. */
export function programmeOptions(entities: readonly EntityDescriptor[]): ProgrammeOptions {
  const options = entities
    // An option the programme uses carries a value; one with none belongs to another programme or
    // mode (refreshing, soaking) and is not offered even if the appliance calls it writable.
    .filter(
      (entity) =>
        entity.feature_key?.includes('.Option.') === true &&
        changeable(entity) &&
        entity.value !== null,
    )
    .toSorted((a, b) => a.label.localeCompare(b.label));
  const leading = (entity: EntityDescriptor) =>
    LEADING_STEPS.some((suffix) => entity.feature_key?.endsWith(suffix) === true);
  const many = options.filter((entity) => entity.options.length > 3);
  return {
    choices: options.filter((entity) => entity.options.length >= 2 && entity.options.length <= 3),
    steps: LEADING_STEPS.flatMap((suffix) =>
      many.filter((entity) => entity.feature_key?.endsWith(suffix) === true),
    ),
    // The i-DOS containers' switches live on the dosing card, beside what each container holds.
    toggles: options.filter(
      (entity) =>
        entity.options.length === 0 &&
        isBooleanValue(entity.value) &&
        !DOSING_OPTION.test(entity.feature_key ?? ''),
    ),
    switched: many.filter((entity) => !leading(entity) && entity.options.includes('Off')),
    more: many.filter((entity) => !leading(entity) && !entity.options.includes('Off')),
  };
}

/** The member one step down (`-1`) or up (`+1`) from the current one, or `null` at the end. */
export function stepMember(entity: EntityDescriptor, direction: -1 | 1): string | null {
  const at = entity.value === null ? -1 : entity.options.indexOf(entity.value);
  const next = at + direction;
  return at === -1 || next < 0 || next >= entity.options.length
    ? null
    : (entity.options[next] ?? null);
}

/** A number one step down or up, stopping at its bounds; `null` when it is at that one already. */
export function stepNumber(
  { value, min, max, step }: EntityDescriptor,
  direction: -1 | 1,
  fallbackStep = 1,
): string | null {
  const current = Number(value);
  if (value === null || !Number.isFinite(current)) return null;
  const next = current + direction * (step ?? fallbackStep);
  const bounded = Math.min(Math.max(next, min ?? -Infinity), max ?? Infinity);
  // Out of bounds to begin with, stopping at one could move against the button.
  return (bounded - current) * direction > 0 ? String(bounded) : null;
}

export interface TimeControl {
  readonly entity: EntityDescriptor;
  /** `start`: a delayed start (`StartInRelative`); `end`: when it should finish (`FinishInRelative`). */
  readonly kind: 'start' | 'end';
}

/** The start or end time a programme can be shifted by, when the appliance offers one now. */
export function timeControl(entities: readonly EntityDescriptor[]): TimeControl | null {
  const end = byKey(entities, 'Option.FinishInRelative');
  if (end !== undefined && changeable(end)) return { entity: end, kind: 'end' };
  const start = byKey(entities, 'Option.StartInRelative');
  if (start !== undefined && changeable(start)) return { entity: start, kind: 'start' };
  return null;
}

function isLight(entity: EntityDescriptor): boolean {
  return entity.feature_key?.includes('.Light.') === true;
}

/** A prominent on/off setting the appliance accepts now. */
function isSwitch(entity: EntityDescriptor): boolean {
  return (
    entity.feature_key?.includes('.Setting.') === true &&
    entity.prominent &&
    changeable(entity) &&
    entity.options.length === 0 &&
    isBooleanValue(entity.value)
  );
}

const byLabel = (a: EntityDescriptor, b: EntityDescriptor) => a.label.localeCompare(b.label);

function isMode(entity: EntityDescriptor): boolean {
  return entity.feature_key?.endsWith('Mode') === true;
}

/**
 * The appliance's own on/off modes, such as a fridge's super cooling, eco, vacation and sabbath
 * modes. The lights are {@link lighting}; other switches (a child lock) {@link settingSwitches}.
 */
export function modes(entities: readonly EntityDescriptor[]): EntityDescriptor[] {
  return entities
    .filter((entity) => isSwitch(entity) && !isLight(entity) && isMode(entity))
    .toSorted(byLabel);
}

/** Every other prominent on/off setting, such as a child lock. */
export function settingSwitches(entities: readonly EntityDescriptor[]): EntityDescriptor[] {
  return entities
    .filter((entity) => isSwitch(entity) && !isLight(entity) && !isMode(entity))
    .toSorted(byLabel);
}

export interface Lighting {
  /** Each light's on/off switch and its effects (theatre mode). */
  readonly switches: EntityDescriptor[];
  /** Brightness levels an operator can step, while their light is offered. */
  readonly levels: EntityDescriptor[];
}

/** The appliance's lights: what can be switched, and how bright they are. */
export function lighting(entities: readonly EntityDescriptor[]): Lighting {
  return {
    switches: entities.filter((entity) => isSwitch(entity) && isLight(entity)).toSorted(byLabel),
    levels: entities
      .filter(
        (entity) =>
          isLight(entity) &&
          entity.feature_key?.endsWith('.Brightness') === true &&
          changeable(entity) &&
          entity.options.length === 0 &&
          entity.value !== null &&
          Number.isFinite(Number(entity.value)),
      )
      .toSorted(byLabel),
  };
}

/** Writable temperature setpoints, such as a fridge's and a freezer's. */
export function setpoints(entities: readonly EntityDescriptor[]): EntityDescriptor[] {
  return entities.filter(
    (entity) =>
      entity.feature_key?.endsWith('SetpointTemperature') === true &&
      entity.writable &&
      entity.options.length === 0,
  );
}

/** The recommended load in kilograms, when the appliance reports one. */
export function loadRecommendation(entities: readonly EntityDescriptor[]): number | null {
  const grams = Number(byKey(entities, 'Option.LoadRecommendation')?.value);
  return Number.isFinite(grams) && grams > 0 ? grams / 1000 : null;
}

/**
 * Whether the appliance takes a write to `entity` now, by the access word it reports: what stays
 * open while a programme runs ("silence on demand" on a dishwasher).
 */
export function writableNow(entity: Pick<EntityDescriptor, 'access' | 'writable'>): boolean {
  const access = entity.access?.toLowerCase();
  return entity.writable && (access === 'readwrite' || access === 'writeonly');
}

/** Whether a programme runs (or is paused, or waits for its delayed start): settings are locked. */
export function programmeRunning(entities: readonly EntityDescriptor[]): boolean {
  return programmeRuns(
    byKey(entities, 'Status.OperationState')?.value,
    byKey(entities, 'Root.ActiveProgram')?.value,
  );
}

/** The appliance controls' own words, for the controls component (`controls.*` keys only). */
export function controlText(
  key: Extract<MessageKey, `controls.${string}`>,
  params?: Record<string, string | number>,
): string {
  return t(key, params);
}

/** One member's display name on this entity. */
export function memberName(entity: EntityDescriptor, member: string): string {
  return optionLabel(entity.option_labels, member);
}

/** Whether writes to this appliance are confirmed first, because it produces heat. */
export function confirmsWrites(role: string): boolean {
  return isHeating(role);
}

/** Whether the power card is offered for this role; a cooling appliance keeps running. */
export function powerOffered(role: string): boolean {
  return offersPower(role);
}

/** Seconds to the next occurrence of a wall-clock time (`17:30`) after `now`: today or tomorrow. */
function secondsUntilClock(clock: string, now: Date): number | null {
  const match = /^(\d{1,2}):(\d{2})$/u.exec(clock);
  if (match === null) return null;
  const target = new Date(now);
  target.setHours(Number(match[1]), Number(match[2]), 0, 0);
  if (target.getTime() <= now.getTime()) target.setDate(target.getDate() + 1);
  return Math.round((target.getTime() - now.getTime()) / 1000);
}

/**
 * The relative seconds a start or end time chosen on the clock (`17:30`) becomes, rounded to the
 * appliance's step and kept inside its bounds; `null` for an unreadable time.
 */
export function relativeForClock(
  entity: EntityDescriptor,
  clock: string,
  now: Date = new Date(),
): string | null {
  const seconds = secondsUntilClock(clock, now);
  if (seconds === null) return null;
  const step = entity.step !== null && entity.step > 0 ? entity.step : 60;
  let value = Math.round(seconds / step) * step;
  if (entity.min !== null) value = Math.max(value, entity.min);
  if (entity.max !== null) value = Math.min(value, entity.max);
  return String(value);
}

/** The wall-clock time (`17:30`) a relative value in seconds points at, for a time field. */
export function clockForRelative(value: string | null, now: Date = new Date()): string {
  const seconds = Number(value);
  if (value === null || !Number.isFinite(seconds)) return '';
  const at = new Date(now.getTime() + seconds * 1000);
  return `${String(at.getHours()).padStart(2, '0')}:${String(at.getMinutes()).padStart(2, '0')}`;
}
