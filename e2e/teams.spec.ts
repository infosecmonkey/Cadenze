import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

const feed = (page: Page) => page.getByRole('listbox', { name: 'Meeting feed' });
const feedItem = (page: Page, text: string) => feed(page).getByRole('option').filter({ hasText: text });

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

async function palette(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

test('a team made on the series page owns a task: feed, filter, minutes and action items', async ({ page }) => {
  const s = await seedSeries('Teams Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Teams sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Patch the core switches' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Renew the support contract' } });

  await page.goto('/');
  // Another series of the same customer has its own, unrelated team.
  const other = await invoke<{ id: string }>('create_series', {
    customerId: s.customer.id,
    input: { name: `Other Series ${s.shortCode}`, cadence: 'Monthly', goals: '', intent: '' },
  });
  await invoke('create_team', { seriesId: other.id, name: 'Storage Team' });

  await page.goto('/');
  await palette(page, s.seriesName);
  await expect(page.getByRole('heading', { name: s.seriesName, level: 1 })).toBeVisible();
  const teams = page.getByRole('region', { name: 'Teams' });
  await teams.getByRole('button', { name: 'New team' }).click();
  const form = page.getByRole('dialog', { name: 'New team' });
  await form.getByLabel('Name').fill('Networking Team');
  const members = form.getByRole('combobox', { name: 'Members' });
  await members.focus();
  // People from any side: a customer contact and an Internal one.
  await page.keyboard.type('Dana');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Ravi');
  await page.keyboard.press('Enter');
  await form.getByRole('button', { name: 'Create team' }).click();
  await expect(teams.getByText('Dana Whitfield, Ravi Menon')).toBeVisible();
  await expect(teams.getByText('Storage Team')).toHaveCount(0);

  // Give the first task to the team, with no person.
  await palette(page, `${s.seriesName} Meetings 2026-10-29`);
  await feedItem(page, 'Patch the core switches').click();
  await page.keyboard.press('Enter');
  const editor = page.getByRole('region', { name: `${s.shortCode}-0001 editor` });
  const owners = editor.getByRole('combobox', { name: 'Assignees' });
  await owners.focus();
  // Only this series' teams are offered.
  await page.keyboard.type('Storage');
  await expect(editor.getByRole('option', { name: /Storage Team/ })).toHaveCount(0);
  await page.keyboard.press('Meta+A');
  await page.keyboard.press('Backspace');
  await page.keyboard.type('Networking');
  await page.keyboard.press('Enter');
  // A team is never the primary owner.
  await expect(editor.getByText('(primary)')).toHaveCount(0);
  await expect(editor.getByRole('button', { name: 'Remove Networking Team' })).toBeVisible();
  await expect(editor.getByText('Saved')).toBeVisible();
  await editor.getByRole('button', { name: 'Done' }).last().click();
  await expect(feedItem(page, 'Patch the core switches')).toContainText('Networking Team');
  await expect(feedItem(page, 'Patch the core switches')).not.toContainText('Unassigned');

  // Filter by the team, and by a member of it.
  const who = page.getByLabel('Show tasks for');
  await who.selectOption({ label: 'Networking Team' });
  await expect(feedItem(page, 'Patch the core switches')).toBeVisible();
  await expect(feedItem(page, 'Renew the support contract')).toHaveCount(0);
  await who.selectOption({ label: 'Dana Whitfield' });
  await expect(feedItem(page, 'Patch the core switches')).toBeVisible();
  await expect(feedItem(page, 'Renew the support contract')).toHaveCount(0);

  // Minutes name the team; each member gets it in action items.
  const minutes = await invoke<{ new_tasks: { title: string; teams: string[]; primary: string | null }[] }>(
    'get_minutes',
    { meetingId: m.id },
  );
  const line = minutes.new_tasks.find((t) => t.title === 'Patch the core switches')!;
  expect(line.teams).toEqual(['Networking Team']);
  const people = await invoke<{ name: string; body: string }[]>('action_items', {
    meetingId: m.id,
    scope: 'ThisMeeting',
  });
  expect(people.find((p) => p.name === 'Ravi Menon')!.body).toContain('Patch the core switches  (via Networking Team)');
});
