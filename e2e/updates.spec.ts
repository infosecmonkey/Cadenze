import { expect, test } from '@playwright/test';
import { invoke, resetSettings } from './seed';

test.beforeEach(async () => {
  await resetSettings();
});

test('Settings → Updates: checking at launch is on by default and can be turned off', async ({ page }) => {
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Settings');
  await page.keyboard.press('Enter');

  const card = page.getByRole('region', { name: 'Updates' });
  const toggle = card.getByLabel('Check for updates when Cadenze starts');
  await expect(toggle).toBeChecked();
  // The browser under test isn't the app, so there's nothing to check against.
  await expect(card.getByRole('button', { name: 'Check now' })).toBeDisabled();

  await toggle.uncheck();
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect.poll(async () => (await invoke<{ check_updates: boolean }>('get_settings', {})).check_updates).toBe(false);
  // No update card appears in the bridge.
  await expect(page.getByText(/is available/)).toHaveCount(0);
});
