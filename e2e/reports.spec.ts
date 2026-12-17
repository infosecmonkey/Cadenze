import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

async function go(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

test('dashboard shows status gauges, trend and meeting report status', async ({ page }) => {
  const s = await seedSeries('Dash Series');
  const m = await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'October sync');
  await invoke('start_meeting', { id: m.id });
  await invoke('set_attendance', { meetingId: m.id, contactId: s.dana.id, present: true });
  const mk = (title: string, extra: Record<string, unknown> = {}) =>
    invoke<{ id: string }>('create_task', { meetingId: m.id, input: { title, ...extra } });
  await mk('Open one');
  await mk('Overdue one', { due_date: '2020-01-01' });
  const done = await mk('Done one');
  await invoke('update_task', {
    id: done.id,
    input: { title: 'Done one', description: '', severity: 'Medium', criticality: 'Medium', status: 'Closed', due_date: null },
  });
  await invoke('stop_meeting', { id: m.id });

  await page.goto('/');
  await go(page, `${s.seriesName} Dashboard`);
  const tiles = page.getByRole('list', { name: 'Tasks by status' });
  await expect(tiles.getByRole('listitem', { name: 'Open: 1 of 3 tasks' })).toBeVisible();
  await expect(tiles.getByRole('listitem', { name: 'Delayed: 1 of 3 tasks' })).toBeVisible();
  await expect(tiles.getByRole('listitem', { name: 'Closed: 1 of 3 tasks' })).toBeVisible();

  // The trend's table view has the exact numbers (2 open, 1 closed when it ended).
  await page.getByRole('button', { name: 'Show table' }).click();
  await expect(page.getByRole('row').filter({ hasText: '2026-10-' }).first()).toContainText(/2\s*1/);

  const row = page.getByRole('row').filter({ hasText: 'October sync' });
  await expect(row).toContainText('1 of 2');
  await expect(row).toContainText('Not generated');
});

test('minutes: preview, summary, PDF versions, send and history', async ({ page }) => {
  const s = await seedSeries('Minutes Series');
  await invoke('set_distribution', { seriesId: s.series.id, contactIds: [s.dana.id] });
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Engineering sync');
  await invoke('start_meeting', { id: m.id });
  await invoke('set_attendance', { meetingId: m.id, contactId: s.dana.id, present: true });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Upgrade firewall firmware' } });
  await invoke('create_note', { meetingId: m.id, body: 'Change freeze starts Dec 12' });
  await invoke('stop_meeting', { id: m.id });

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  // After Stop, Minutes is the highlighted next step.
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Minutes', level: 1 })).toBeVisible();

  const preview = page.getByRole('article', { name: 'Minutes preview' });
  await expect(preview).toContainText('Engineering sync');
  await expect(preview).toContainText('Dana Whitfield');
  await expect(preview).toContainText('Ravi Menon'); // absent stakeholder
  await expect(preview).toContainText(`${s.shortCode}-0001`);
  await expect(preview).toContainText('Change freeze starts Dec 12');

  // The summary autosaves and flows into the preview.
  await page.getByLabel('Summary').fill('Agreed to upgrade during the December window.');
  await expect(preview).toContainText('Agreed to upgrade during the December window.');

  // Generate two versions; newest is listed first.
  await page.getByRole('button', { name: 'Generate PDF' }).click();
  await expect(page.getByRole('article', { name: 'Version 1' })).toContainText(
    `${s.shortCode}_Minutes-Series-${s.shortCode}_`,
  );
  await page.getByRole('button', { name: 'Generate v2' }).click();
  const v2 = page.getByRole('article', { name: 'Version 2' });
  await expect(v2).toContainText('_Minutes_v2.pdf');

  // Send v2 "another way": the series' default list (Dana) is pre-checked.
  await v2.getByRole('button', { name: 'Send' }).click();
  const dialog = page.getByRole('dialog', { name: 'Send minutes v2' });
  await expect(dialog.getByRole('checkbox', { name: /Dana Whitfield/ })).toBeChecked();
  await expect(dialog.getByRole('checkbox', { name: /Ravi Menon/ })).not.toBeChecked();
  await expect(dialog.getByRole('checkbox', { name: /Lena Ortiz/ })).toBeDisabled(); // no email
  await dialog.getByRole('radio', { name: /Already sent another way/ }).check();
  await dialog.getByRole('button', { name: 'Record 1' }).click();
  await expect(v2).toContainText('Reached 1 person');
  await expect(v2).toContainText('✓ Sent');

  // Resend to someone who says they never got it. With no sender saved yet,
  // the dialog asks for it inline; ticking yourself as a recipient is not enough.
  await v2.getByRole('button', { name: 'Send again' }).click();
  await expect(dialog.getByText('History for this meeting')).toBeVisible();
  await expect(dialog.getByRole('listitem').filter({ hasText: 'Dana Whitfield' })).toContainText('v2');
  await dialog.getByRole('checkbox', { name: /Dana Whitfield/ }).uncheck();
  await dialog.getByRole('checkbox', { name: /Ravi Menon/ }).check();
  await dialog.getByRole('radio', { name: /Open a draft/ }).check();
  await expect(dialog.getByText('From')).toBeVisible();
  await dialog.getByRole('button', { name: 'Draft for 1' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Enter your name and email in From');
  // "That's me" fills it from an Internal contact.
  await dialog.getByRole('button', { name: 'Ravi Menon', exact: true }).click();
  await expect(dialog.getByLabel('Your email')).toHaveValue('ravi@yourco.example');
  // The minutes are dated the day the meeting was held: today, in this test.
  const held = new Date().toLocaleDateString('en-US', { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' });
  await expect(dialog.getByLabel('Subject')).toHaveValue(`Minutes: ${s.seriesName} – ${held}`);
  await dialog.getByRole('button', { name: 'Draft for 1' }).click();
  await expect(page.getByRole('article', { name: 'Version 2' })).toContainText('Reached 2 people');
  await expect(page.getByRole('article', { name: 'Version 2' })).toContainText('✎ Drafted');
  // It was saved: the next send doesn't ask again, and Settings shows it.
  await page.getByRole('article', { name: 'Version 2' }).getByRole('button', { name: 'Send again' }).click();
  await expect(dialog.getByLabel('Your email')).toHaveCount(0);
  await page.keyboard.press('Escape');
  const settings = await invoke<{ sender_email: string }>('get_settings');
  expect(settings.sender_email).toBe('ravi@yourco.example');

  // The dashboard reflects it.
  await go(page, `${s.seriesName} Dashboard`);
  await expect(page.getByRole('row').filter({ hasText: 'Engineering sync' })).toContainText('v2 sent to 2');
});

test('settings persist', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Sam Rivera');
  await page.getByLabel('Email').fill('sam@yourco.example');
  await page.getByLabel('Server').fill('smtp.example.com');
  await page.getByLabel('Security').selectOption('Tls');
  await expect(page.getByLabel('Port', { exact: true })).toHaveValue('465');
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  await page.reload();
  await page.getByRole('button', { name: 'Settings' }).click();
  await expect(page.getByLabel('Server')).toHaveValue('smtp.example.com');
  await expect(page.getByLabel('Port', { exact: true })).toHaveValue('465');
  await page.getByLabel('Email').fill('not-an-email');
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('not-an-email is not a valid email')).toBeVisible();
});
