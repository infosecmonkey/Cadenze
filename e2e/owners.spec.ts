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

test('shared contacts lead the owner pickers; series and meeting owners', async ({ page }) => {
  const s = await seedSeries('Owners Series');
  // Enough customer people that, before, shared ones fell past the first 8.
  for (let i = 1; i <= 8; i++) {
    await invoke('create_contact', {
      customerId: s.customer.id,
      input: { team: 'Customer', full_name: `Aaron Person ${i}`, organization: '', title: '', email: '', phone: '', notes: '' },
    });
  }
  const me = `Sam Owner ${s.shortCode}`;
  await invoke('create_contact', {
    customerId: null,
    input: { team: 'Internal', full_name: me, organization: 'Northwind Security', title: 'SE', email: '', phone: '', notes: '' },
  });
  await meeting(s.series.id, '2026-10-15T14:00:00.000Z', 'Owners sync');

  // Task owner: the shared contact is offered first, marked as shared.
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-15`);
  await expect(page.getByRole('button', { name: 'Start' })).toBeVisible();
  await page.keyboard.press('t');
  await expect(page.getByRole('textbox', { name: 'Task entry' })).toBeFocused();
  await page.keyboard.type('Review SD-WAN policy');
  await page.keyboard.press('Enter');
  const editor = page.getByRole('region', { name: `${s.shortCode}-0001 editor` });
  await editor.getByRole('combobox', { name: 'Assignees' }).focus();
  const options = editor.getByRole('listbox').getByRole('option');
  await expect(options.first()).toContainText('Shared ·');
  const labels = await options.allTextContents();
  const mine = labels.findIndex((l) => l.includes(me));
  expect(mine).toBeGreaterThanOrEqual(0);
  expect(mine).toBeLessThan(labels.findIndex((l) => l.includes('Aaron Person')));
  expect(labels[mine]).toContain('Shared · Internal');
  // All of the customer's people are there too, not just the first 8.
  expect(labels.filter((l) => l.includes('Aaron Person'))).toHaveLength(8);
  await page.keyboard.type(me);
  await page.keyboard.press('Enter');
  await expect(editor.locator('span', { hasText: '(primary)' }).first()).toContainText(me);

  // The feed filter always offers shared contacts, under a clearer label.
  const filter = page.getByLabel('Show tasks for');
  await expect(filter.locator('optgroup[label="Shared with all customers"] option', { hasText: me })).toHaveCount(1);
  await filter.selectOption({ label: me });
  await expect(page.getByText('Review SD-WAN policy').first()).toBeVisible();
  await filter.selectOption('any');

  // Series owner.
  await go(page, s.seriesName);
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const seriesForm = page.getByRole('dialog', { name: 'Edit series' });
  await seriesForm.getByLabel('Owner (who runs this series)').selectOption({ label: me });
  await seriesForm.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText(`Owner: ${me}`)).toBeVisible();

  // The meetings list shows it; a meeting covered by someone else says so.
  await go(page, `${s.seriesName} Meetings`);
  await expect(page.getByRole('row', { name: /Owners sync/ })).toContainText(me);
  await go(page, `${s.seriesName} Meetings 2026-10-15`);
  await go(page, 'Edit meeting title, time or owner');
  const meetingForm = page.getByRole('dialog', { name: 'Edit meeting' });
  const owner = meetingForm.getByLabel('Owner (who runs this meeting)');
  await expect(owner.locator('option').first()).toHaveText(`Series owner (${me})`);
  await owner.selectOption({ label: 'Ravi Menon' });
  await meetingForm.getByRole('button', { name: 'Save' }).click();
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByRole('article', { name: 'Minutes preview' })).toContainText('Owner: Ravi Menon');
});

test('inside a customer, ⌘K shows only that customer, and can widen', async ({ page }) => {
  const a = await seedSeries('Palette Alpha');
  const b = await seedSeries('Palette Beta');
  await meeting(a.series.id, '2026-10-29T14:00:00.000Z', 'Alpha sync');
  await meeting(b.series.id, '2026-10-29T14:00:00.000Z', 'Beta sync');
  await page.goto('/');
  await go(page, `${a.seriesName} Meetings 2026-10-29`);
  await expect(page.getByRole('button', { name: 'Start' })).toBeVisible();

  await page.keyboard.press('Meta+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const chip = palette.getByRole('button', { name: new RegExp(`${a.customer.name} only`) });
  await expect(chip).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.type('Palette');
  const options = palette.getByRole('option');
  await expect(options.filter({ hasText: a.seriesName }).first()).toBeVisible();
  await expect(options.filter({ hasText: b.seriesName })).toHaveCount(0);

  // Option+A widens to every customer, and back.
  await page.keyboard.press('Alt+a');
  await expect(palette.getByRole('button', { name: /All customers/ })).toBeVisible();
  await expect(options.filter({ hasText: b.seriesName }).first()).toBeVisible();
  await page.keyboard.press('Alt+a');
  await expect(options.filter({ hasText: b.seriesName })).toHaveCount(0);

  // Nothing here matches: other customers are offered, not a dead end.
  await palette.getByRole('combobox').fill(b.seriesName);
  const elsewhere = options.filter({ hasText: b.seriesName }).first();
  await expect(elsewhere).toContainText('Elsewhere');
  await page.keyboard.press('Escape');
  // On the home page there's no customer, so nothing is narrowed.
  await go(page, 'Home');
  await page.keyboard.press('Meta+K');
  await expect(palette.getByRole('button', { name: /only|All customers/ })).toHaveCount(0);
});
