import { expect, test } from '@playwright/test';
import { meeting, seedSeries } from './seed';

test('older meetings fold into year groups; series have a color', async ({ page }) => {
  const s = await seedSeries('Fold Series');
  // Newest first after sorting: one upcoming, three recent, three older this year, two last year.
  for (const d of ['2027-01-07', '2026-10-15', '2026-10-01', '2026-09-17', '2026-09-03', '2026-08-20', '2026-03-05', '2025-12-11', '2025-11-27']) {
    await meeting(s.series.id, `${d}T15:00:00.000Z`, 'Sync');
  }
  // Folding depends on today, so pin it: these dates must stay "recent".
  await page.clock.setFixedTime(new Date('2026-10-29T12:00:00'));
  await page.goto('/');
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2026-10-15`);
  await page.keyboard.press('Enter');

  const tree = page.getByRole('tree', { name: 'Customers' });
  const row = (name: string) => tree.getByRole('treeitem', { name, exact: true });
  await expect(row('2026-09-17')).toBeVisible();
  const earlier = tree.getByRole('treeitem', { name: /Earlier in 2026/ });
  await expect(earlier).toHaveAttribute('aria-expanded', 'false');
  await expect(row('2026-09-03')).toHaveCount(0);
  await expect(tree.getByRole('treeitem', { name: /\b2025 2$/ })).toHaveAttribute('aria-expanded', 'false');

  // Keyboard: Enter on a group opens it without leaving the meeting.
  await earlier.focus();
  await page.keyboard.press('Enter');
  await expect(earlier).toHaveAttribute('aria-expanded', 'true');
  await expect(row('2026-03-05')).toBeVisible();
  await expect(row('2026-10-15')).toHaveAttribute('aria-selected', 'true');

  // Going to an older meeting (palette) reveals its folded group.
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${s.seriesName} Meetings 2025-11-27`);
  await page.keyboard.press('Enter');
  await expect(row('2025-11-27')).toHaveAttribute('aria-selected', 'true');

  // Series color: red by default, changeable from the series page.
  const seriesIcon = tree.getByRole('treeitem', { name: s.seriesName }).locator('svg').nth(1);
  await expect(seriesIcon).toHaveAttribute('style', /--sc-red/);
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(s.seriesName);
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('radio', { name: 'Red (default)' })).toBeChecked();
  await dialog.getByTitle('Blue').click();
  await expect(dialog.getByRole('radio', { name: 'Blue' })).toBeChecked();
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(seriesIcon).toHaveAttribute('style', /--sc-blue/);
});
