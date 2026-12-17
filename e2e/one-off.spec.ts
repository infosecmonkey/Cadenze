import { expect, test } from '@playwright/test';
import { invoke, seedSeries } from './seed';

test('a one-off meeting stands alone under the customer and can become a series', async ({ page }) => {
  const s = await seedSeries('Oneoff');
  const title = `Firewall workshop ${s.shortCode}`;

  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(s.customer.name);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'One-off meeting' }).click();

  const form = page.getByRole('dialog', { name: 'New one-off meeting' });
  // A title is needed: there's no series name to fall back on.
  await form.getByRole('button', { name: 'Schedule meeting' }).click();
  await expect(form.getByRole('alert')).toContainText('title');
  await form.getByLabel('Title').fill(title);
  await form.getByRole('button', { name: 'Schedule meeting' }).click();

  // The meeting opens; it says one-off where the series name would be.
  await expect(page.getByRole('heading', { level: 1, name: title })).toBeVisible();
  await expect(page.getByRole('button', { name: 'One-off meeting' })).toBeVisible();

  // The sidebar lists it by title in the customer's folder, not as a series.
  const tree = page.getByRole('tree', { name: 'Customers' });
  await expect(tree.getByRole('treeitem', { name: /One-off meetings 1/ })).toHaveAttribute('aria-expanded', 'true');
  await expect(tree.getByRole('treeitem', { name: title })).toHaveAttribute('aria-selected', 'true');
  await expect(tree.getByRole('treeitem', { name: title })).toHaveCount(1);

  // People are picked right from the meeting, as for any meeting.
  await page.getByRole('button', { name: 'People', exact: true }).click();
  const people = page.getByRole('dialog', { name: 'Meeting people' });
  await people.getByLabel('Role for Dana Whitfield').selectOption('Attendee');
  await people.getByRole('button', { name: 'Save' }).click();
  await expect(people).toBeHidden();
  const oneOff = (await invoke<{ id: string; one_off: boolean }[]>('list_series', { customerId: s.customer.id })).find((x) => x.one_off)!;
  const stakeholders = await invoke<{ contact_id: string }[]>('list_stakeholders', { seriesId: oneOff.id });
  expect(stakeholders.map((x) => x.contact_id)).toEqual([s.dana.id]);

  // Its page: people and teams, no cadence or "New meeting".
  await page.getByRole('button', { name: 'One-off meeting' }).click();
  await expect(page.getByRole('heading', { level: 1, name: title })).toBeVisible();
  await expect(page.getByRole('button', { name: 'New meeting' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Manage people' })).toBeVisible();

  // Made a series: it gets a cadence, a name and room for more meetings.
  await page.getByRole('button', { name: 'Make it a series' }).click();
  const convert = page.getByRole('dialog', { name: 'Make it a series' });
  await convert.getByLabel('Name').fill(`Firewall project ${s.shortCode}`);
  await convert.getByRole('button', { name: 'Make it a series' }).click();
  await expect(page.getByRole('heading', { level: 1, name: `Firewall project ${s.shortCode}` })).toBeVisible();
  await expect(page.getByRole('button', { name: 'New meeting' })).toBeVisible();
  await expect(tree.getByRole('treeitem', { name: `Firewall project ${s.shortCode}` })).toBeVisible();
  await expect(tree.getByRole('treeitem', { name: /One-off meetings/ })).toHaveCount(0);
});
