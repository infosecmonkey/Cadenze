import { expect, test, type Page } from '@playwright/test';
import { invoke } from './seed';

// The bridge runs a real cadenze-sync server and keeps credentials in memory.

async function openSync(page: Page) {
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Settings');
  await page.keyboard.press('Enter');
  return page.getByRole('region', { name: 'Sync' });
}

test.afterEach(async () => {
  await invoke('sync_turn_off');
});

test('Settings → Sync: wrong details are explained before anything changes', async ({ page }) => {
  const card = await openSync(page);
  await card.getByRole('button', { name: 'Join from another Mac' }).click();
  await card.getByRole('button', { name: 'Join' }).click();
  await expect(card.getByRole('alert')).toContainText('server address, the code and the pairing phrase');

  await card.getByLabel('Server address').fill('http://sync.example.ts.net');
  await card.getByLabel('One-time code').fill('AAAA-BBBB-CCCC');
  await card.getByLabel('Pairing phrase').fill('not a phrase');
  await card.getByRole('button', { name: 'Join' }).click();
  await expect(card.getByRole('alert')).toContainText('pairing phrase');

  await card.getByRole('button', { name: 'Cancel' }).click();
  await card.getByRole('button', { name: 'Set up on this Mac' }).click();
  await card.getByLabel('Server address').fill('http://sync.example.ts.net');
  await card.getByLabel('One-time code').fill('AAAA-BBBB-CCCC');
  await card.getByRole('button', { name: 'Set up sync' }).click();
  await expect(card.getByRole('alert')).toContainText('use https://');
  expect((await invoke<{ enabled: boolean }>('sync_status')).enabled).toBe(false);
});

test('Settings → Sync: set up, see the phrase, sync, turn off', async ({ page }) => {
  const { base, code } = await invoke<{ base: string; code: string }>('e2e_sync_server', { name: 'Office Mac' });
  const card = await openSync(page);
  await card.getByRole('button', { name: 'Set up on this Mac' }).click();
  await card.getByLabel('Server address').fill(base);
  await card.getByLabel('One-time code').fill(code.toLowerCase());
  await card.getByRole('button', { name: 'Set up sync' }).click();

  const phrase = page.getByTestId('sync-phrase');
  await expect(phrase).toHaveText(/^([A-Z2-7]{5}-){10}[A-Z2-7]{5}$/);
  await page.getByRole('button', { name: 'Done' }).click();

  await expect(card).toContainText('Office Mac');
  await card.getByRole('button', { name: 'Sync now' }).click();
  await expect(card.getByTestId('sync-last')).not.toHaveText(/Not yet|Syncing/);
  await expect(page.getByTestId('sync-indicator')).toContainText(/Synced/);

  await card.getByRole('button', { name: 'Show pairing phrase' }).click();
  await expect(phrase).toHaveText(/^[A-Z2-7-]{65}$/);
  await page.getByRole('button', { name: 'Done' }).click();

  await card.getByRole('button', { name: 'Turn off sync…' }).click();
  await page.getByRole('button', { name: 'Turn off', exact: true }).click();
  await expect(card.getByRole('button', { name: 'Set up on this Mac' })).toBeVisible();
  await expect(page.getByTestId('sync-indicator')).toHaveCount(0);
});
