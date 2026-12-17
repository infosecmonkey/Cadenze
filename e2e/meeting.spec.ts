import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, seedSeries, stopRunningMeetings } from './seed';

const feed = (page: Page) => page.getByRole('listbox', { name: 'Meeting feed' });
const feedItem = (page: Page, text: string) => feed(page).getByRole('option').filter({ hasText: text });

/** Opens a meeting through the command palette, the way a keyboard user would. */
async function openViaPalette(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  const palette = page.getByRole('combobox', { name: '' }).and(page.getByPlaceholder(/Search customers/));
  await expect(palette).toBeFocused();
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

// A failed test must not leave a meeting running for the next one.
test.beforeEach(stopRunningMeetings);

async function paletteAction(page: Page, label: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(label);
  await expect(page.getByRole('option', { name: new RegExp(label, 'i') }).first()).toBeVisible();
  await page.keyboard.press('Enter');
}

test('runs a whole meeting from the keyboard', async ({ page }) => {
  const s = await seedSeries('Keyboard Run Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Engineering sync');

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  await expect(page.getByRole('heading', { name: 'Engineering sync' })).toBeVisible();

  // Start: roll call opens with focus on the first person.
  await paletteAction(page, 'Start meeting');
  await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible();
  await expect(page.getByRole('timer', { name: 'Elapsed time' })).toBeVisible();
  const rollCall = page.getByRole('region', { name: 'Roll call' });
  await expect(rollCall.getByRole('checkbox').first()).toBeFocused();
  await page.keyboard.press('Space');
  await expect(page.getByText('1 of 2 present')).toBeVisible();
  // Shortcuts keep working with a checkbox focused: R hides roll call.
  await page.keyboard.press('r');
  await expect(rollCall).toBeHidden();

  // T: Shift+Enter just adds the task and stays ready for the next one.
  await page.keyboard.press('t');
  const entry = page.getByRole('textbox', { name: 'Task entry' });
  await expect(entry).toBeFocused();
  await page.keyboard.type('Upgrade firewall firmware');
  await page.keyboard.press('Shift+Enter');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('Upgrade firewall firmware');
  await expect(entry).toHaveValue('');
  await expect(page.getByRole('region', { name: `${s.shortCode}-0001 editor` })).toHaveCount(0);

  // Enter, the default, adds it and opens its details right under the item.
  await page.keyboard.type('Review SD-WAN policy');
  await page.keyboard.press('Enter');
  const drawer = page.getByRole('region', { name: `${s.shortCode}-0002 editor` });
  await expect(drawer).toBeVisible();
  await expect(drawer.getByLabel('Title')).toBeFocused();

  // Assignee type-ahead: first Enter sets the primary, next one a secondary.
  const assignees = drawer.getByRole('combobox', { name: 'Assignees' });
  await assignees.focus();
  await page.keyboard.type('Dana');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Ravi');
  await page.keyboard.press('Enter');
  await expect(drawer.locator('span', { hasText: '(primary)' }).first()).toContainText('Dana Whitfield');
  await expect(drawer.getByRole('button', { name: 'Make Ravi Menon primary' })).toBeVisible();
  await drawer.getByLabel('Severity').selectOption('High');
  await expect(drawer.getByText('Saved')).toBeVisible();
  // Esc closes the picker list first, then the editor.
  await assignees.focus();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(drawer).toBeHidden();
  await expect(feedItem(page, `${s.shortCode}-0002`)).toContainText('★ Dana Whitfield +1');
  await expect(feedItem(page, `${s.shortCode}-0002`)).toContainText('Sev High');

  // J / K select; U adds an update with % complete to the selected task.
  await page.keyboard.press('k');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('u');
  await expect(page.getByRole('textbox', { name: 'Update entry' })).toBeFocused();
  await page.keyboard.type('Lab tested, waiting on change window');
  await page.keyboard.press('Tab');
  await expect(page.getByLabel('Percent complete')).toBeFocused();
  await page.keyboard.type('40');
  await page.keyboard.press('Enter');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('40%');
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('Updated');

  // N: note. Esc leaves the entry bar so shortcuts work again.
  await page.keyboard.press('Escape');
  await page.keyboard.press('n');
  await page.keyboard.type('Change freeze starts Dec 12');
  await page.keyboard.press('Enter');
  await expect(feedItem(page, 'Change freeze starts Dec 12')).toBeVisible();

  // D: decision, tagged to a task.
  await page.keyboard.press('Escape');
  await page.keyboard.press('d');
  await page.keyboard.type('Upgrade during the Dec 12 window');
  await page.keyboard.press('Shift+Enter');
  const decision = page.getByRole('region', { name: 'Decision editor' });
  await decision.getByRole('combobox', { name: 'Tagged tasks' }).focus();
  await page.keyboard.type('0001');
  await page.keyboard.press('Enter');
  await expect(decision.getByText('Saved')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(feedItem(page, 'Upgrade during the Dec 12 window')).toContainText(`${s.shortCode}-0001`);

  // Filters from the palette, then cleared.
  await paletteAction(page, 'Show only open tasks');
  await expect(feedItem(page, 'Change freeze')).toHaveCount(0);
  await expect(feed(page).getByRole('option')).toHaveCount(2);
  await paletteAction(page, 'Clear filters');
  await expect(feed(page).getByRole('option')).toHaveCount(4);

  // ? shows the shortcut overlay.
  await page.keyboard.press('?');
  await expect(page.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeHidden();

  await paletteAction(page, 'Stop meeting');
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();

  // Everything was autosaved: a reload shows the same feed.
  await page.reload();
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  await expect(feed(page).getByRole('option')).toHaveCount(4);
  await expect(page.getByText('Completed')).toBeVisible();
});

test('carries open tasks into the next meeting and shows overdue ones as delayed', async ({ page }) => {
  const s = await seedSeries('Carry Over Series');
  const first = await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'October 1');
  await invoke('start_meeting', { id: first.id });
  await invoke('create_task', { meetingId: first.id, input: { title: 'Renew support contracts', due_date: '2026-01-15' } });
  const done = await invoke<{ id: string }>('create_task', { meetingId: first.id, input: { title: 'Already finished' } });
  await invoke('update_task', {
    id: done.id,
    input: { title: 'Already finished', description: '', severity: 'Low', criticality: 'Low', status: 'Closed', due_date: null },
  });
  await invoke('stop_meeting', { id: first.id });
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'October 29');

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  const carried = feedItem(page, 'Renew support contracts');
  await expect(carried).toContainText('Carried over');
  await expect(carried).toContainText('Delayed');
  await expect(feedItem(page, 'Already finished')).toHaveCount(0);

  // Filters persist per series.
  await page.getByRole('button', { name: /Notes/ }).click();
  await expect(page.getByRole('button', { name: /Notes/ })).toHaveAttribute('aria-pressed', 'false');
  await page.reload();
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  await expect(page.getByRole('button', { name: /Notes/ })).toHaveAttribute('aria-pressed', 'false');
});

test('only one meeting can run at a time', async ({ page }) => {
  const s = await seedSeries('Single Run Series');
  const a = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Running one');
  await meeting(s.series.id, '2026-10-30T14:00:00.000Z', 'Second one');
  await invoke('start_meeting', { id: a.id });

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-30`);
  await page.getByRole('button', { name: 'Start' }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'before starting another meeting' })).toBeVisible();
  await invoke('stop_meeting', { id: a.id });
});

test('Tab reaches every control in a dialog, including buttons', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'New customer' }).first().focus();
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'New customer' });
  await expect(dialog.getByLabel('Name')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(dialog.getByLabel('Short code')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(dialog.getByLabel('Notes')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(dialog.getByRole('button', { name: 'Create customer' })).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
});

test('tasks expand in place with their updates indented underneath', async ({ page }) => {
  const s = await seedSeries('Expand Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Expand check');
  const t = await invoke<{ id: string }>('create_task', {
    meetingId: m.id,
    input: { title: 'Migrate VPN users to ZTNA', description: 'Phase 1 covers the sales team.' },
  });
  for (const [body, pct] of [['Pilot group of 10 users', 10], ['Posture checks tuned', 35], ['Sales team cut over', 60]] as const) {
    await invoke('add_task_update', { taskId: t.id, meetingId: m.id, body, percentComplete: pct });
  }
  await invoke('create_note', { meetingId: m.id, body: 'Line one\nLine two\nLine three\nLine four\nLine five' });

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  const task = feedItem(page, `${s.shortCode}-0001`);
  await expect(task).toContainText('3 updates');
  await expect(task.getByText('Posture checks tuned')).toHaveCount(0);

  // Keyboard: select with J, expand with E.
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  const body = page.getByTestId(`expanded-task:${t.id}`);
  await expect(body).toContainText('Phase 1 covers the sales team.');
  await expect(body).toContainText('Updates (3)');
  for (const text of ['Pilot group of 10 users', 'Posture checks tuned', 'Sales team cut over']) {
    await expect(body.getByText(text)).toBeVisible();
  }
  // Newest update first. The details hang under the task line (not the card
  // edge), and each update entry is indented further still.
  const lineStart = (await task.getByText(`${s.shortCode}-0001`).boundingBox())!.x;
  const bodyStart = (await body.boundingBox())!.x;
  const first = body.getByRole('listitem').first();
  await expect(first).toContainText('Sales team cut over');
  expect(bodyStart).toBeGreaterThanOrEqual(lineStart - 1);
  expect((await first.boundingBox())!.x).toBeGreaterThan(bodyStart + 10);

  // ← collapses while the feed has focus.
  await feed(page).focus();
  await page.keyboard.press('ArrowLeft');
  await expect(body).toBeHidden();

  // Shift+E expands everything, including the note in full.
  await page.keyboard.press('Shift+E');
  await expect(page.getByTestId(`expanded-task:${t.id}`)).toBeVisible();
  await expect(feedItem(page, 'Line one')).toContainText('Line five');
  await expect(page.getByRole('button', { name: /Collapse all/ })).toBeVisible();
  await page.keyboard.press('Shift+E');
  await expect(page.getByTestId(`expanded-task:${t.id}`)).toBeHidden();
});

test('decisions tag several tasks, from either side', async ({ page }) => {
  const s = await seedSeries('Decision Tag Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Decision check');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Upgrade firewall firmware' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Book maintenance window' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Notify the help desk' } });
  const k = (n: number) => `${s.shortCode}-000${n}`;

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);

  // 1. With task 1 selected, D pre-tags the new decision with it.
  await page.keyboard.press('j');
  await page.keyboard.press('d');
  await expect(page.getByText(`Will tag ${k(1)}`)).toBeVisible();
  await page.keyboard.type('Upgrade during the Dec 12 window');
  await page.keyboard.press('Shift+Enter');
  const panel = page.getByRole('region', { name: 'Decision editor' });
  await expect(panel.getByText(`${k(1)} Upgrade firewall firmware`)).toBeVisible();
  // ...and more tasks can be added there.
  await panel.getByRole('combobox', { name: 'Tagged tasks' }).focus();
  await page.keyboard.type('maintenance');
  await page.keyboard.press('Enter');
  await expect(panel.getByText('Saved')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  const decision = feedItem(page, 'Upgrade during the Dec 12 window');
  await expect(decision).toContainText(k(1));
  await expect(decision).toContainText(k(2));

  // A second decision, created with nothing selected, starts untagged.
  await invoke('create_decision', {
    meetingId: m.id,
    input: { title: 'Help desk gets a runbook', body: '', decided_by: [], task_ids: [] },
  });
  await page.reload();
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);

  // 2. From task 3's details, link it to both decisions.
  await feedItem(page, k(3)).dblclick();
  const task = page.getByRole('region', { name: `${k(3)} editor` });
  await task.getByRole('combobox', { name: 'Decisions (this meeting)' }).focus();
  await page.keyboard.type('Dec 12');
  await page.keyboard.press('Enter');
  await page.keyboard.type('runbook');
  await page.keyboard.press('Enter');
  await expect(task.getByText('Saved')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');

  await expect(feedItem(page, 'Upgrade during the Dec 12 window')).toContainText(k(3));
  await expect(feedItem(page, 'Help desk gets a runbook')).toContainText(k(3));
  // Expanding task 3 lists both decisions under it.
  await feedItem(page, k(3)).getByRole('button', { name: `Expand ${k(3)}` }).click();
  // (Its key now also appears on the decisions, so find the task by title.)
  const expanded = feedItem(page, 'Notify the help desk');
  await expect(expanded).toContainText('Upgrade during the Dec 12 window');
  await expect(expanded).toContainText('Help desk gets a runbook');
});

test('editing opens under the item and collapses again', async ({ page }) => {
  const s = await seedSeries('Inline Edit Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Inline edit');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Upgrade firewall firmware' } });
  await invoke('create_task', { meetingId: m.id, input: { title: 'Book maintenance window' } });
  await invoke('create_note', { meetingId: m.id, body: 'Change freeze starts Dec 12' });

  await page.goto('/');
  await openViaPalette(page, `${s.seriesName} Meetings 2026-10-29`);
  const first = feedItem(page, `${s.shortCode}-0001`);

  // Enter on the selected task opens its editor inside the item, below its line.
  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  const editor = first.getByRole('region', { name: `${s.shortCode}-0001 editor` });
  await expect(editor).toBeVisible();
  const line = (await first.getByText('Upgrade firewall firmware').first().boundingBox())!;
  const box = (await editor.boundingBox())!;
  expect(box.y).toBeGreaterThan(line.y + line.height);
  expect(box.width).toBeGreaterThan(700); // full feed width, not a side panel

  // Typing j / k inside the editor is text, not navigation.
  const description = editor.getByLabel('Description');
  await description.focus();
  await page.keyboard.type('Need a rollback plan; jk ok');
  await expect(first).toHaveAttribute('aria-selected', 'true');
  await expect(editor.getByText('Saved')).toBeVisible();

  // Done collapses it; the feed has the keyboard again.
  await editor.getByRole('button', { name: /Done/ }).last().click();
  await expect(editor).toBeHidden();
  await expect(feed(page)).toBeFocused();
  await page.keyboard.press('j');
  await expect(feedItem(page, `${s.shortCode}-0002`)).toHaveAttribute('aria-selected', 'true');

  // The saved text shows when the task is expanded.
  await page.keyboard.press('k');
  await page.keyboard.press('e');
  await expect(first).toContainText('Need a rollback plan; jk ok');

  // Notes edit inline too; Esc closes.
  await feedItem(page, 'Change freeze').dblclick();
  const noteEditor = page.getByRole('region', { name: 'Note editor' });
  await expect(noteEditor.getByRole('textbox')).toBeFocused();
  await page.keyboard.press('End');
  await page.keyboard.type(' (confirmed)');
  await expect(noteEditor.getByText('Saved')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(noteEditor).toBeHidden();
  await expect(feedItem(page, 'Change freeze')).toContainText('Dec 12 (confirmed)');
});

test('multi-task entry: Enter adds tasks one after another, and is remembered', async ({ page }) => {
  const s = await seedSeries('Multi Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Multi sync');
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Start' })).toBeVisible();

  const toggle = page.getByRole('button', { name: /Multi-task entry/ });
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  const entry = page.getByRole('textbox', { name: 'Task entry' });
  await expect(entry).toBeFocused();
  for (const title of ['Renew licences', 'Patch the lab', 'Book the window']) {
    await page.keyboard.type(title);
    await page.keyboard.press('Enter');
    await expect(entry).toHaveValue('');
  }
  await expect(feedItem(page, `${s.shortCode}-0003`)).toContainText('Book the window');
  await expect(page.getByRole('region', { name: /editor$/ })).toHaveCount(0);
  // Shift+Enter still opens one when its details are needed.
  await page.keyboard.type('Write the rollback plan');
  await page.keyboard.press('Shift+Enter');
  await expect(page.getByRole('region', { name: `${s.shortCode}-0004 editor` })).toBeVisible();

  // Remembered after reopening the app.
  await page.reload();
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: /Multi-task entry/ })).toHaveAttribute('aria-pressed', 'true');
});

test('an update with a missed % complete can be corrected', async ({ page }) => {
  const s = await seedSeries('Correct Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Correct sync');
  const t = await invoke<{ id: string }>('create_task', { meetingId: m.id, input: { title: 'Upgrade firmware' } });
  await invoke('add_task_update', { taskId: t.id, meetingId: m.id, body: 'Lab ready', percentComplete: 30 });
  await invoke('add_task_update', { taskId: t.id, meetingId: m.id, body: 'Tested failover', percentComplete: null });
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  const editor = page.getByRole('region', { name: `${s.shortCode}-0001 editor` });
  await expect(editor).toContainText('30%');

  // The newest update is listed first; fill in its missed %.
  await editor.getByRole('button', { name: 'Edit this update' }).first().click();
  await expect(editor.getByLabel('Update text')).toBeFocused();
  await expect(editor.getByLabel('Update text')).toHaveValue('Tested failover');
  await editor.getByLabel('Update percent complete').fill('60');
  await page.keyboard.press('Enter');
  await expect(editor.getByLabel('Update text')).toHaveCount(0);
  await expect(editor.locator('.chip', { hasText: '60%' })).toBeVisible();
  await expect(feedItem(page, `${s.shortCode}-0001`)).toContainText('60%');

  // Esc cancels a correction without closing the task editor.
  await editor.getByRole('button', { name: 'Edit this update' }).first().click();
  await page.keyboard.press('Escape');
  await expect(editor.getByLabel('Update text')).toHaveCount(0);
  await expect(editor).toBeVisible();
});

test('roll call: a suggested person can be clicked to add them', async ({ page }) => {
  const s = await seedSeries('Attendee Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Attendee sync');
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Start' }).click();
  const rollCall = page.getByRole('region', { name: /Roll call/ });
  await expect(rollCall).toBeVisible();
  // Lena (partner) isn't a stakeholder of this series, so she's not listed yet.
  await expect(rollCall.getByRole('checkbox', { name: /Lena Ortiz/ })).toHaveCount(0);

  // Clicking into the field lists everyone not on the roll call, no typing needed.
  await rollCall.getByLabel('Add attendee').click();
  const list = rollCall.getByRole('listbox');
  await expect(list.getByRole('option', { name: /Lena Ortiz/ })).toBeVisible();
  await expect(list.getByRole('option', { name: /Dana Whitfield/ })).toHaveCount(0); // already listed
  await expect(list.getByRole('option').last()).toContainText('Add as new contact');
  await list.getByRole('option', { name: /Lena Ortiz/ }).click();
  await expect(rollCall.getByRole('checkbox', { name: /Lena Ortiz/ })).toBeVisible();
  await expect(rollCall.getByLabel('Add attendee')).toHaveValue('');

  // Typing narrows it; Esc closes the list without leaving roll call.
  await rollCall.getByLabel('Add attendee').fill('Jor');
  await page.keyboard.press('Escape');
  await expect(rollCall.getByRole('listbox')).toHaveCount(0);
  await expect(rollCall).toBeVisible();

  // "Add as new" creates someone who isn't in the contacts yet.
  await rollCall.getByLabel('Add attendee').fill('Jordan Guest');
  await rollCall.getByRole('option', { name: /Add as new customer contact “Jordan Guest”/ }).click();
  await expect(rollCall.getByRole('checkbox', { name: /Jordan Guest/ })).toBeVisible();
});

test('roll call records how each person joined, starting from the series usual mode', async ({ page }) => {
  const s = await seedSeries('Join Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Join sync');
  await page.goto('/');
  // The series usually meets in person.
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(s.seriesName);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Edit series' });
  await expect(form.getByLabel('How people usually join')).toHaveValue('Web');
  await form.getByLabel('How people usually join').selectOption('InPerson');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form).toBeHidden();

  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Start' }).click();
  const rollCall = page.getByRole('region', { name: /Roll call/ });
  await rollCall.getByRole('checkbox', { name: /Dana Whitfield/ }).check();
  await rollCall.getByRole('checkbox', { name: /Ravi Menon/ }).check();
  // Check-ins start in person; Ravi dialled in.
  await expect(rollCall.getByLabel('How Dana Whitfield joined')).toHaveValue('InPerson');
  await rollCall.getByLabel('How Ravi Menon joined').selectOption('Phone');
  await expect(rollCall.getByLabel('How Ravi Menon joined')).toHaveValue('Phone');
  await rollCall.getByRole('button', { name: 'Done' }).click();

  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  const preview = page.getByRole('article', { name: 'Minutes preview' });
  await expect(preview).toContainText('Dana Whitfield (in person)');
  await expect(preview).toContainText('Ravi Menon (phone)');
});
