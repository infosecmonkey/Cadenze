import { expect, test } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings({ sender_name: 'Sam Rivera', sender_email: 'sam@yourco.example' });
});

test('action items: each owner gets their own list, this meeting or all open', async ({ page }) => {
  const s = await seedSeries('Actions Series');
  const first = await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'First sync');
  const second = await meeting(s.series.id, '2026-10-15T14:00:00.000Z', 'Second sync');
  // From the first meeting, overdue and still open.
  await invoke('create_task', {
    meetingId: first.id,
    input: { title: 'Book change windows', due_date: '2026-01-05', assignees: { primary: s.dana.id, secondaries: [] } },
  });
  // From this meeting: Dana leads, Ravi supports; plus one for Lena, who has no email.
  const plan = await invoke<{ id: string }>('create_task', {
    meetingId: second.id,
    input: { title: 'Plan wave 2', due_date: '2099-11-23', assignees: { primary: s.dana.id, secondaries: [s.ravi.id] } },
  });
  await invoke('add_task_update', { taskId: plan.id, meetingId: second.id, body: 'Draft site list shared.', percentComplete: 20 });
  await invoke('create_task', { meetingId: second.id, input: { title: 'Check licences', assignees: { primary: s.lena.id, secondaries: [] } } });

  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-15`);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await page.getByRole('button', { name: 'Send action items' }).click();

  const dialog = page.getByRole('dialog', { name: 'Send action items' });
  await expect(dialog.getByRole('checkbox', { name: 'Send to Dana Whitfield' })).toBeChecked();
  await expect(dialog.getByRole('checkbox', { name: 'Send to Ravi Menon' })).toBeChecked();
  await expect(dialog.getByRole('checkbox', { name: 'Send to Lena Ortiz' })).toBeDisabled(); // no email
  await expect(dialog).toContainText('no email: add one to their contact');

  // This meeting: only Plan wave 2 for Dana; Ravi sees it as supporting.
  await dialog.getByRole('button', { name: 'Preview' }).first().click();
  const dana = dialog.getByLabel('Email to Dana Whitfield');
  await expect(dana).toContainText('Hi Dana,');
  await expect(dana).toContainText('Plan wave 2');
  await expect(dana).toContainText('Latest update: Draft site list shared.');
  await expect(dana).not.toContainText('Book change windows');

  // All open: the older overdue task joins, listed first.
  await dialog.getByRole('radio', { name: /All open/ }).check();
  await expect(dialog).toContainText('1 overdue');
  await dialog.getByRole('button', { name: 'Preview' }).first().click();
  await expect(dana).toContainText('OVERDUE, was due Jan 5, 2026');
  const text = (await dana.textContent()) ?? '';
  expect(text.indexOf('Book change windows')).toBeLessThan(text.indexOf('Plan wave 2'));

  // Record as sent, then it shows in history and on the people next time.
  await dialog.getByRole('radio', { name: /Already sent another way/ }).check();
  await dialog.getByRole('button', { name: 'Record 2' }).click();
  await expect(page.getByText('Recorded 2 as sent')).toBeVisible();
  const history = await invoke<{ scope: string; item_count: number; method: string }[]>('action_items_history', { meetingId: second.id });
  expect(history).toHaveLength(2);
  expect(history.every((h) => h.scope === 'AllOpen' && h.method === 'Manual')).toBe(true);

  await page.getByRole('button', { name: 'Send action items' }).click();
  await expect(dialog).toContainText('last sent');
  await expect(dialog.getByText('Sent from this meeting')).toBeVisible();
  await expect(dialog.getByText('✓ Recorded').first()).toBeVisible();
});

test('action items: nothing to send says so', async ({ page }) => {
  const s = await seedSeries('Quiet Series');
  await meeting(s.series.id, '2026-10-15T14:00:00.000Z', 'Quiet sync');
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-15`);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await page.getByRole('button', { name: 'Send action items' }).click();
  await expect(page.getByText('No open tasks were created or updated in this meeting.')).toBeVisible();
});
