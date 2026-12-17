import { mkdtempSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

const dir = () => mkdtempSync(join(tmpdir(), 'fm-e2e-'));

/** The path the next native file dialog "returns". */
async function nextDialog(page: Page, path: string | null) {
  await page.evaluate((p) => ((window as unknown as { __E2E_DIALOG__: string | null }).__E2E_DIALOG__ = p), path);
}

async function go(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

test('CSV import: template, problems by line, mapping an unknown email, import', async ({ page }) => {
  const s = await seedSeries('CSV Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'CSV sync');
  const d = dir();
  const file = join(d, 'tasks.csv');
  writeFileSync(
    file,
    'title,severity,due_date,primary_assignee_email,secondary_assignee_emails\n' +
      'Upgrade firewall firmware,High,2026-11-15,dana@acme.example,newbie@partner.example\n' +
      ',urgent,soon,,\n',
  );

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Import tasks or notes from CSV');
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Import from CSV' });

  // The template is written where the user chooses.
  const tpl = join(d, 'template.csv');
  await nextDialog(page, tpl);
  await dialog.getByRole('button', { name: 'Download template' }).click();
  await expect(page.getByText(`Template saved to ${tpl}`)).toBeVisible();
  expect(existsSync(tpl)).toBe(true);

  await nextDialog(page, file);
  await dialog.getByRole('button', { name: 'Choose CSV file…' }).click();
  const problems = dialog.getByRole('list', { name: 'Problems' });
  await expect(problems).toContainText('Line 3');
  await expect(problems).toContainText('Title is required');
  await expect(problems).toContainText('"urgent" is not Low, Medium, High or Critical');
  await dialog.getByRole('button', { name: 'Import 1' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Resolve the problems');

  // Fix the file and choose it again; now only the unknown email remains.
  writeFileSync(
    file,
    'title,severity,due_date,primary_assignee_email,secondary_assignee_emails\n' +
      'Upgrade firewall firmware,High,2026-11-15,dana@acme.example,newbie@partner.example\n' +
      'Book maintenance window,,,,\n',
  );
  await dialog.getByRole('button', { name: 'Choose another file' }).click();
  await expect(problems).toHaveCount(0);
  await expect(dialog.getByText('Matched by email: Dana Whitfield')).toBeVisible();
  await dialog.getByLabel('Contact for newbie@partner.example').selectOption('new');
  await expect(dialog.getByLabel('Name for newbie@partner.example')).toHaveValue('Newbie');
  await dialog.getByLabel('Name for newbie@partner.example').fill('Nia Newbie');
  await dialog.getByLabel('Team for newbie@partner.example').selectOption('Partner');
  await dialog.getByRole('button', { name: 'Import 2' }).click();
  await expect(page.getByText(/Imported 2 tasks and 1 new contact/)).toBeVisible();

  const feed = page.getByRole('listbox', { name: 'Meeting feed' });
  await expect(feed).toContainText('Upgrade firewall firmware');
  await expect(feed).toContainText('Book maintenance window');
  await expect(feed.getByRole('option').filter({ hasText: 'Upgrade firewall firmware' })).toContainText('★ Dana Whitfield +1');
});

test('export a series, then review a conflict when importing it back', async ({ page }) => {
  const s = await seedSeries('Bundle Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Bundle sync');
  const t = await invoke<{ id: string }>('create_task', { meetingId: m.id, input: { title: 'Original title' } });
  const d = dir();
  const file = join(d, 'series.cadenze');

  await page.goto('/');
  await go(page, s.seriesName);
  await nextDialog(page, file);
  await page.getByRole('button', { name: 'Export…' }).click();
  await expect(page.getByText(new RegExp(`Exported \\d+ records and 0 PDFs to ${file}`))).toBeVisible();
  expect(existsSync(file)).toBe(true);

  // Change the task here after the export, so the bundle is now older.
  await invoke('update_task', {
    id: t.id,
    input: { title: 'Changed here', description: '', severity: 'Medium', criticality: 'Medium', status: 'Open', due_date: null },
  });

  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Import a Cadenze bundle');
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Import a Cadenze bundle' });
  await nextDialog(page, file);
  await dialog.getByRole('button', { name: 'Choose a bundle file…' }).click();
  await expect(dialog.getByRole('region', { name: 'Bundle' })).toContainText(`Series ${s.seriesName}`);
  const conflict = dialog.getByRole('listitem').filter({ hasText: 'Original title' });
  await expect(conflict).toContainText('Changed here');
  // Mine is newer, so it's the default; take theirs instead.
  await expect(conflict.getByRole('radio', { name: /Keep mine \(newer\)/ })).toBeChecked();
  await conflict.getByText('Take theirs').click();
  await expect(conflict.getByRole('radio', { name: /Take theirs/ })).toBeChecked();
  await dialog.getByRole('button', { name: 'Import' }).click();
  await expect(page.getByText(/Imported: 0 added, 1 updated/)).toBeVisible();
  const view = await invoke<{ title: string }[]>('get_workspace', { meetingId: m.id }).then(
    (w) => (w as unknown as { tasks: { title: string }[] }).tasks,
  );
  expect(view[0]!.title).toBe('Original title');
});

test('backups: add a folder, back up now, restore', async ({ page }) => {
  const target = dir();
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await nextDialog(page, target);
  await page.getByRole('button', { name: 'Add folder…' }).click();
  await expect(page.getByRole('button', { name: `Remove ${target}` })).toBeVisible();
  await page.getByRole('button', { name: 'Back up now' }).click();
  await expect(page.getByText(/Backed up to 1 folder/)).toBeVisible();
  const list = page.getByRole('list', { name: 'Backups' });
  await expect(list.getByRole('listitem').first()).toContainText('Manual');

  // Settings were saved along the way: the folder survives a reload.
  await page.reload();
  await page.getByRole('button', { name: 'Settings' }).click();
  await expect(page.getByRole('button', { name: `Remove ${target}` })).toBeVisible();

  await list.getByRole('listitem').first().getByRole('button', { name: 'Restore…' }).click();
  const confirm = page.getByRole('dialog', { name: 'Restore this backup?' });
  await expect(confirm).toContainText('Your current data is backed up first');
  await confirm.getByRole('button', { name: 'Restore and restart' }).click();
  await expect(page.getByText('Restore staged')).toBeVisible();
});
