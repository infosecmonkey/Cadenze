import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

const feed = (page: Page) => page.getByRole('listbox', { name: 'Meeting feed' });
const feedItem = (page: Page, text: string) => feed(page).getByRole('option').filter({ hasText: text });

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

async function open(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
  // The meeting page has loaded (its feed may be empty).
  await expect(page.getByRole('button', { name: 'Minutes', exact: true })).toBeVisible();
}

test('single card by default: opening one folds the other; multi card keeps both', async ({ page }) => {
  const s = await seedSeries('Cards Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Cards sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'First task', description: 'First details' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Second task', description: 'Second details' } });
  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);

  const toggle = page.getByRole('button', { name: /Single card|Multi card/ });
  await expect(toggle).toHaveText('Single card');
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('First details');
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  await expect(feedItem(page, `${s.shortCode}-0002`)).toContainText('Second details');
  await expect(feedItem(page, `${s.shortCode}-0001`)).not.toContainText('First details');

  // Opening an editor also folds the open card.
  await page.keyboard.press('k');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('region', { name: `${s.shortCode}-0001 editor` })).toBeVisible();
  await expect(feedItem(page, `${s.shortCode}-0002`)).not.toContainText('Second details');
  await page.keyboard.press('Escape');

  // Esc in the list folds the open card.
  await page.keyboard.press('e');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('First details');
  await page.keyboard.press('Escape');
  await expect(feedItem(page, `${s.shortCode}-0001`)).not.toContainText('First details');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toHaveAttribute('aria-selected', 'true');

  await toggle.click();
  await expect(toggle).toHaveText('Multi card');
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  await page.keyboard.press('k');
  await page.keyboard.press('e');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('First details');
  await expect(feedItem(page, `${s.shortCode}-0002`)).toContainText('Second details');
  // Esc folds the selected one, then a second Esc folds the rest.
  await page.keyboard.press('Escape');
  await expect(feedItem(page, `${s.shortCode}-0001`)).not.toContainText('First details');
  await expect(feedItem(page, `${s.shortCode}-0002`)).toContainText('Second details');
  await page.keyboard.press('Escape');
  await expect(feedItem(page, `${s.shortCode}-0002`)).not.toContainText('Second details');
});

test('leaving a card saves it, with Undo; Esc and Cmd+Enter close it back to the list', async ({ page }) => {
  const s = await seedSeries('Undo Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Undo sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Upgrade firmware' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Book the window' } });
  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);

  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  const editor = page.getByRole('region', { name: `${s.shortCode}-0001 editor` });
  // Delete lives at the bottom, away from Done; Done is at the top and bottom.
  await expect(editor.getByRole('button', { name: /Done/ })).toHaveCount(2);
  await expect(editor.getByRole('button', { name: 'Delete' })).toHaveCount(1);
  const title = editor.getByLabel('Title');
  await title.fill('Upgrade firmware to 7.4.5 (fat-fingered)');

  // Esc saves, closes, and leaves this task selected in the list.
  await page.keyboard.press('Escape');
  await expect(editor).toBeHidden();
  await expect(feed(page)).toBeFocused();
  await expect(feedItem(page, `${s.shortCode}-0001`)).toHaveAttribute('aria-selected', 'true');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('(fat-fingered)');

  // Undo puts it back as it was when opened.
  await page.getByRole('status').filter({ hasText: `Saved ${s.shortCode}-0001` }).getByRole('button', { name: 'Undo' }).click();
  await expect(feedItem(page, `${s.shortCode}-0001`)).not.toContainText('(fat-fingered)');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('Upgrade firmware');

  // Cmd+Enter is Done too; nothing changed, so no Undo is offered.
  await feed(page).focus();
  await page.keyboard.press('Enter');
  await expect(editor).toBeVisible();
  await page.keyboard.press('Meta+Enter');
  await expect(editor).toBeHidden();
  await expect(page.getByRole('status').filter({ hasText: `Saved ${s.shortCode}-0001` })).toHaveCount(0);
});

test('task keys in text link to the task, here or in another meeting', async ({ page }) => {
  const s = await seedSeries('Links Series');
  const older = await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'Older sync');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Links sync');
  await invoke('create_task', { meetingId: older.id, input: { title: 'Rollback plan', description: 'Mirror of the runbook' } });
  // A task in another customer's series.
  const other = await seedSeries('Other Series');
  const otherMeeting = await meeting(other.series.id, '2026-10-20T14:00:00.000Z', 'Other sync');
  await invoke('create_task', { meetingId: otherMeeting.id, input: { title: 'Partner licences' } });
  await invoke('create_note', { meetingId: m.id, body: `Depends on ${s.shortCode}-0001 and ${other.shortCode}-0001.` });

  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);
  const note = feedItem(page, 'Depends on');
  await note.getByRole('button', { name: `${s.shortCode}-0001` }).click();
  const task = feedItem(page, 'Rollback plan');
  await expect(task).toHaveAttribute('aria-selected', 'true');
  await expect(task).toContainText('Mirror of the runbook'); // opened

  // The other customer's key opens that series' meeting with the task shown.
  await note.getByRole('button', { name: `${other.shortCode}-0001` }).click();
  await expect(page.getByText('Other sync').first()).toBeVisible();
  await expect(feedItem(page, `${other.shortCode}-0001`)).toHaveAttribute('aria-selected', 'true');
});

test('a meeting left running asks "Still in the meeting?", then stops when it went idle', async ({ page }) => {
  const s = await seedSeries('Idle Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Idle sync');
  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Start' }).click();
  await page.keyboard.press('r');
  // Fake time from here (installing it earlier also freezes page animations);
  // the guard's once-a-second check reads the clock, so jumps reach it.
  await page.clock.install();

  // "Keep going" resets it.
  await page.clock.fastForward('01:01:00');
  const ask = page.getByRole('dialog', { name: 'Still in the meeting?' });
  await expect(ask).toBeVisible();
  await expect(ask).toContainText('stops by itself in');
  await ask.getByRole('button', { name: 'Keep going' }).click();
  await expect(ask).toBeHidden();

  // A lid closed for 21 hours: on waking it asks, then stops by itself.
  await page.clock.fastForward('21:00:00');
  await expect(ask).toBeVisible();
  await page.clock.fastForward('05:01');
  await expect(ask).toBeHidden();
  await expect(page.getByText(/Stopped “Idle sync”: nothing had happened since/)).toBeVisible();
  const stopped = await invoke<{ status: string; started_at: string; ended_at: string }>('get_meeting', { id: m.id });
  expect(stopped.status).toBe('Completed');
  // It ended when it went idle (right after Keep going), not 21 hours later.
  const minutes = (Date.parse(stopped.ended_at) - Date.parse(stopped.started_at)) / 60_000;
  expect(minutes).toBeLessThan(70);
  // The open page shows it stopped, ready to resume.
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
});

test('a due date gets the default time from Settings, and the time can be changed', async ({ page }) => {
  await resetSettings({ tasks: { default_due_time: '08:30' } });
  const s = await seedSeries('Due Times');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Due sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Ship the configs' } });
  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);

  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  const time = page.getByLabel('Due time');
  await expect(time).toBeDisabled();
  await page.getByLabel('Due', { exact: true }).fill('2099-03-04');
  await expect(time).toHaveValue('08:30');
  await time.fill('14:15');
  await time.blur();
  await expect
    .poll(async () => {
      const ws = await invoke<{ tasks: { due_date: string | null; due_time: string | null }[] }>('get_workspace', { meetingId: m.id });
      return [ws.tasks[0]?.due_date, ws.tasks[0]?.due_time];
    })
    .toEqual(['2099-03-04', '14:15']);
  await page.keyboard.press('Escape');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText(/Due Mar 4, 2099.*2:15\sPM/);
});

test('next steps: add, tick, edit, and make one a task of its own', async ({ page }) => {
  const s = await seedSeries('Next Steps');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Steps sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Replace core switches' } });
  await page.goto('/');
  await open(page, `${s.seriesName} Meetings 2026-10-29`);

  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  const steps = page.getByTestId('next-steps');
  const box = steps.getByLabel('Add a next step');
  await box.fill('Get two quotes');
  await box.press('Enter');
  await box.fill('Order the optics');
  await box.press('Enter');
  await expect(box).toHaveValue('');
  await expect(steps).toContainText('Next steps (2 to do)');

  await steps.getByLabel('Done: Get two quotes').check();
  await expect(steps).toContainText('Next steps (1 to do)');

  await steps.getByRole('button', { name: 'Edit: Order the optics' }).click();
  await steps.getByLabel('Edit next step').fill('Order the SFP optics');
  await steps.getByLabel('Edit next step').press('Enter');
  await expect(steps).toContainText('Order the SFP optics');

  await steps.getByRole('button', { name: 'Make it a task: Order the SFP optics' }).click();
  await expect(page.getByText(`Made ${s.shortCode}-0002`)).toBeVisible();
  await expect(steps.getByRole('button', { name: `→ ${s.shortCode}-0002` })).toBeVisible();
  await expect(steps).toContainText('Next steps (0 to do)');
  // The new task is in the feed (the first card links to it too, so leave that one out).
  const created = feedItem(page, `${s.shortCode}-0002`).filter({ hasNotText: 'Replace core switches' });
  await expect(created).toContainText('Order the SFP optics');

  // Following the link opens the new task.
  await steps.getByRole('button', { name: `→ ${s.shortCode}-0002` }).click();
  await expect(feed(page).getByRole('option', { selected: true })).toContainText(`Next step from ${s.shortCode}-0001`);
});
