import { expect, test } from '@playwright/test';
import { invoke, stopRunningMeetings } from './seed';

async function removeSample() {
  const customers = await invoke<{ id: string; short_code: string }[]>('list_customers');
  for (const c of customers.filter((c) => ['NWND', 'CTSO'].includes(c.short_code))) {
    await invoke('delete_customer', { id: c.id });
  }
}

test.beforeEach(async () => {
  await stopRunningMeetings();
  await removeSample();
});
test.afterEach(removeSample);

test('sample data from Settings fills a realistic workspace', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Add sample customers' }).click();
  await expect(page.getByText('Added 2 sample customers')).toBeVisible();

  const tree = page.getByRole('tree', { name: 'Customers' });
  await expect(tree.getByRole('treeitem', { name: /Northwind Logistics/ })).toBeVisible();
  await expect(tree.getByRole('treeitem', { name: /Contoso Health/ })).toBeVisible();

  // The rollout dashboard has history to show.
  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Bi-Weekly SD-WAN Rollout Dashboard');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Delayed').first()).toBeVisible();

  // Adding twice is refused with a clear message.
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Add sample customers' }).click();
  await expect(page.getByText('The sample customers are already here')).toBeVisible();
});
