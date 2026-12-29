import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, seedSeries, stopRunningMeetings } from './seed';

test.beforeEach(async () => {
  await stopRunningMeetings();
});

async function go(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

test('chat: search earlier meetings with the keyboard and jump to the transcript', async ({ page }) => {
  const s = await seedSeries('Search Series');
  // A word only this test uses, since every test shares one database.
  const word = `zeta${s.shortCode.toLowerCase()}`;
  const past = await meeting(s.series.id, '2026-09-01T14:00:00.000Z', 'Kickoff');
  const now = await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'Follow-up');
  const recorded = await meeting(s.series.id, '2026-09-15T14:00:00.000Z', 'Recorded one');
  await invoke('create_note', { meetingId: past.id, body: `They run 340 ${word}devices across twelve sites` });
  await invoke('create_decision', { meetingId: past.id, input: { title: `Freeze ${word} changes in December` } });
  await invoke('create_task', { meetingId: now.id, input: { title: `Inventory the ${word}devices` } });
  await invoke('set_transcript', {
    id: past.id,
    text: `[00:00] Speaker 1: Welcome.\n[01:10] Speaker 2: We counted 340 ${word}units last week.`,
  });
  await invoke('set_audio_path_for_test', { id: recorded.id, path: 'media/recorded.m4a' });

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-01`);
  await expect(page.getByRole('heading', { name: 'Follow-up' })).toBeVisible();

  // "/" opens the panel with the cursor in the box.
  await page.keyboard.press('/');
  const box = page.getByRole('searchbox', { name: 'Search meetings' });
  await expect(box).toBeFocused();
  await page.keyboard.type(`${word}device`);
  const results = page.getByRole('list', { name: 'Search results' });
  // Prefix matching: "device" finds "devices", in this meeting and the earlier one.
  await expect(results.getByRole('button')).toHaveCount(2);
  await expect(results.getByRole('button').first()).toContainText('Task');
  await expect(results.getByRole('button').nth(1)).toContainText('Note');
  await expect(page.getByTestId('untranscribed')).toContainText('Recorded one');

  // Scope: only this meeting.
  await page.getByLabel('Where to look').selectOption('meeting');
  await expect(results.getByRole('button')).toHaveCount(1);
  await page.getByLabel('Where to look').selectOption('series');

  // Filters.
  await box.fill(word);
  await expect(results.getByRole('button')).toHaveCount(4);
  await page.getByRole('button', { name: 'Decisions', exact: true }).click();
  await expect(results.getByRole('button')).toHaveCount(1);
  await expect(results.getByRole('button')).toContainText('Freeze');
  await page.getByRole('button', { name: 'Decisions', exact: true }).click();
  await page.getByRole('button', { name: 'Transcripts', exact: true }).click();
  await expect(results.getByRole('button')).toHaveCount(1);
  await expect(results.getByRole('button')).toContainText('1:10');

  // Keyboard: down into the results, Enter opens the transcript at that line.
  await box.focus();
  await page.keyboard.press('ArrowDown');
  await expect(results.getByRole('button').first()).toBeFocused();
  await page.keyboard.press('Enter');
  const transcript = page.getByRole('textbox', { name: 'Transcript' });
  await expect(transcript).toBeFocused();
  const selected = await transcript.evaluate((t: HTMLTextAreaElement) => t.value.slice(t.selectionStart, t.selectionEnd));
  expect(selected).toBe(`[01:10] Speaker 2: We counted 340 ${word}units last week.`);
});

test('chat: a result in another meeting opens it there, and Esc closes the panel', async ({ page }) => {
  const s = await seedSeries('Search Jump');
  const word = `omega${s.shortCode.toLowerCase()}`;
  const past = await meeting(s.series.id, '2026-08-01T14:00:00.000Z', 'Earlier');
  await meeting(s.series.id, '2026-08-15T14:00:00.000Z', 'Later');
  await invoke('create_note', { meetingId: past.id, body: `Budget for ${word} approved` });

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-08-15`);
  await page.getByRole('button', { name: 'Chat' }).click();
  await page.getByRole('searchbox', { name: 'Search meetings' }).fill(`${word} budget`);
  await page.getByRole('list', { name: 'Search results' }).getByRole('button').click();
  await expect(page.getByRole('heading', { name: 'Earlier' })).toBeVisible();

  await page.keyboard.press('/');
  await expect(page.getByTestId('chat-panel')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('chat-panel')).toBeHidden();
  await expect(page.getByLabel('Meeting feed')).toBeFocused();

  // No passage has every word: it says so and shows the ones with some.
  await page.keyboard.press('/');
  await page.getByRole('searchbox', { name: 'Search meetings' }).fill(`what was the ${word} figure`);
  await expect(page.getByText('No passage has all of those words')).toBeVisible();
  await expect(page.getByRole('list', { name: 'Search results' }).getByRole('button')).toHaveCount(1);
});
