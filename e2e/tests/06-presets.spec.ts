import { expect, test } from '../support/fixtures.ts';

const DISCOVERY = 'homeassistant/device/homeconnect_dishwasher/config';

interface DeviceMessage {
  components: Record<string, { platform: string; command_topic: string; payload_press?: string }>;
}

/** The preset button's command topic in the latest announcement after the first `after` ones. */
function buttonTopic(messages: { payload: string }[], after = 0): string | null {
  if (messages.length <= after) return null;
  const last = messages.at(-1)?.payload ?? '{}';
  return (JSON.parse(last) as DeviceMessage).components.preset_night_run?.command_topic ?? null;
}

test('a preset is saved, announced as a button, only selected without remote start, changed in place, and deleted', async ({
  page,
  device,
  broker,
}) => {
  await broker.subscribe(DISCOVERY);
  await page.goto(`/#/devices/${device}`);

  // A preset saves the selected programme, so pick one first.
  await page.getByTestId('programme-select').click();
  await page.getByRole('option').first().click();
  await expect(page.getByTestId('programme-select')).not.toHaveText(/choose/iu);

  const card = page.getByTestId('presets');
  await card.getByTestId('preset-name').fill('Night run');
  await card.getByTestId('preset-save').click();
  const preset = card.locator('[data-testid="preset"][data-id="night_run"]');
  await expect(preset).toBeVisible();

  // Home Assistant gets a button that sends the preset on the start topic.
  await expect
    .poll(() => buttonTopic(broker.on(DISCOVERY)))
    .toBe(`homeconnect/${device}/_control/start_program/set`);

  // The simulator has remote start off: a tap would only select the preset, and says so.
  await expect(page.getByTestId('remote-start-blocked')).toHaveCount(1);
  await expect(preset.getByTestId('preset-start')).toBeEnabled();
  await expect(preset.getByTestId('preset-start')).toHaveAttribute('title', /selects the preset/u);

  // Changed in place: the id, and so the Home Assistant button, stays.
  const generation = broker.on(DISCOVERY).length;
  await preset.getByTestId('preset-edit').click();
  await preset.getByTestId('preset-edit-name').fill('Late run');
  await preset.getByTestId('preset-edit-save').click();
  await expect(preset.getByTestId('preset-editor')).toHaveCount(0);
  await expect(preset).toContainText('Late run');
  await expect
    .poll(() => buttonTopic(broker.on(DISCOVERY), generation))
    .toBe(`homeconnect/${device}/_control/start_program/set`);

  await preset.getByTestId('preset-delete').click();
  await preset.getByTestId('preset-delete-confirm').click();
  await expect(preset).toHaveCount(0);
  await expect.poll(() => buttonTopic(broker.on(DISCOVERY))).toBeNull();
});
