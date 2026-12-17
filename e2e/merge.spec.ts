import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

const feed = (page: Page) => page.getByRole('listbox', { name: 'Meeting feed' });
const feedItem = (page: Page, text: string) => feed(page).getByRole('option').filter({ hasText: text });

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

test('merge a task and a note into one task, then send history to the main card', async ({ page }) => {
  const s = await seedSeries('Merge Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Merge sync');
  const keep = await invoke<{ id: string }>('create_task', { meetingId: m.id, input: { title: 'Upgrade firewall firmware' } });
  const dup = await invoke<{ id: string }>('create_task', {
    meetingId: m.id,
    input: { title: 'Firmware upgrade', description: 'Target 7.6.2 on the HA pair' },
  });
  await invoke('add_task_update', { taskId: dup.id, meetingId: m.id, body: 'Change window booked', percentComplete: 20 });
  await invoke('create_note', { meetingId: m.id, body: 'Check the release notes first' });
  const k1 = `${s.shortCode}-0001`;
  const k2 = `${s.shortCode}-0002`;

  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await feedItem(page, 'Upgrade firewall firmware').click();
  await page.keyboard.press('Enter');
  const editor = page.getByRole('region', { name: `${k1} editor` });
  await editor.getByRole('button', { name: 'Merge others into this…' }).click();

  const dialog = page.getByRole('dialog', { name: 'Merge into one task' });
  await expect(dialog.getByLabel('Keep this task')).toHaveValue(keep.id);
  const pick = dialog.getByRole('combobox', { name: 'Merge these into it' });
  await pick.focus();
  await page.keyboard.type(k2);
  await page.keyboard.press('Enter');
  await page.keyboard.type('release notes');
  await page.keyboard.press('Enter');
  await dialog.getByRole('button', { name: 'Merge', exact: true }).click();
  await expect(page.getByText(`Merged into ${k1}.`)).toBeVisible();

  // The duplicate is closed and says where it went; the note left the feed.
  await expect(feedItem(page, 'Firmware upgrade')).toContainText(`Merged into ${k1}`);
  await expect(feedItem(page, 'Check the release notes first')).toHaveCount(0);
  await expect(feedItem(page, 'Upgrade firewall firmware')).toContainText('2 merged in');

  // History tab on the kept task.
  await feedItem(page, 'Upgrade firewall firmware').click();
  await page.keyboard.press('Enter');
  await editor.getByRole('tab', { name: 'History (2)' }).click();
  const merged = editor.getByRole('region', { name: k2 });
  await expect(merged).toContainText('Target 7.6.2 on the HA pair');
  await expect(merged).toContainText('Change window booked');
  await expect(merged).not.toContainText(`Merged into ${k1}`);
  await merged.getByRole('button', { name: `Send this update from ${k2} to the main card` }).click();
  await expect(merged.getByText('✓ On the main card')).toBeVisible();
  await editor.getByRole('region', { name: 'Merged note' }).getByRole('button', { name: /Send this note/ }).click();

  // Back on Details, both are updates of the kept task; % complete untouched.
  await editor.getByRole('tab', { name: 'Details' }).click();
  await expect(editor.getByText(`From ${k2}: Change window booked`)).toBeVisible();
  await expect(editor.getByText('From a note: Check the release notes first')).toBeVisible();
  await expect(editor.getByText('0%', { exact: true })).toBeVisible();

  // The merged task's card links back to the kept one.
  await page.keyboard.press('Escape');
  await feedItem(page, 'Firmware upgrade').click();
  await page.keyboard.press('Enter');
  const old = page.getByRole('region', { name: `${k2} editor` });
  await expect(old.getByText('carry on there')).toBeVisible();
  await expect(old.getByRole('button', { name: 'Merge others into this…' })).toHaveCount(0);
});

test('a note can be merged into a task from its own card', async ({ page }) => {
  const s = await seedSeries('Merge Note Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Merge note sync');
  const t = await invoke<{ id: string }>('create_task', { meetingId: m.id, input: { title: 'Renew support contract' } });
  await invoke('create_note', { meetingId: m.id, body: 'Contract ends in March' });

  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await feedItem(page, 'Contract ends in March').click();
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Merge into a task…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Merge into one task' });
  await expect(dialog.getByRole('button', { name: 'Remove Contract ends in March' })).toBeVisible();
  await dialog.getByLabel('Keep this task').selectOption(t.id);
  await dialog.getByRole('button', { name: 'Merge', exact: true }).click();
  await expect(feedItem(page, 'Contract ends in March')).toHaveCount(0);
  await expect(feedItem(page, 'Renew support contract')).toContainText('1 merged in');
});
