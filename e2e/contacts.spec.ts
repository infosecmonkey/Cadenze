import { expect, test, type Page } from '@playwright/test';
import { invoke, resetSettings, seedSeries, stopRunningMeetings } from './seed';

test.beforeEach(async () => {
  await stopRunningMeetings();
  await resetSettings();
});

async function contactsOf(page: Page, customerName: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(`${customerName} Contacts`);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Contacts', level: 1 })).toBeVisible();
}

const sharedSection = (page: Page) => page.getByRole('region', { name: /Shared with all customers/ });

test('a shared contact is created once and shows for every customer', async ({ page }) => {
  const a = await seedSeries('Shared A');
  const b = await seedSeries('Shared B');
  const am = `am-${a.shortCode.toLowerCase()}@yourco.example`;

  await page.goto('/');
  await contactsOf(page, a.customer.name);
  await sharedSection(page).getByRole('button', { name: 'New shared contact' }).click();
  const form = page.getByRole('dialog', { name: 'New shared contact' });
  // Customer-team people can't be shared.
  await expect(form.getByRole('radio', { name: 'Customer' })).toHaveCount(0);
  await form.getByLabel('Full name').fill(`Alex Account Manager ${a.shortCode}`);
  await form.getByLabel('Email').fill(am);
  await form.getByRole('button', { name: 'Add contact' }).click();
  await expect(sharedSection(page)).toContainText(`Alex Account Manager ${a.shortCode}`);

  // Customer B sees it without recreating it, and can use it in a series.
  await contactsOf(page, b.customer.name);
  await expect(sharedSection(page)).toContainText(`Alex Account Manager ${a.shortCode}`);
  const contacts = await invoke<{ id: string; email: string }[]>('list_contacts', { customerId: b.customer.id });
  const shared = contacts.find((c) => c.email === am)!;
  await invoke('set_distribution', { seriesId: b.series.id, contactIds: [shared.id] });

  // Shared contacts also count in the sidebar for each customer.
  await expect(page.getByRole('treeitem', { name: /Contacts/ }).first()).toBeVisible();
});

test('sharing an existing contact merges copies under other customers', async ({ page }) => {
  const a = await seedSeries('Merge A');
  const b = await seedSeries('Merge B');
  const email = `sam-${a.shortCode.toLowerCase()}@yourco.example`;
  const copy = (customerId: string, name: string) =>
    invoke<{ id: string }>('create_contact', {
      customerId,
      input: { team: 'Internal', full_name: name, organization: '', title: '', email, phone: '', notes: '' },
    });
  await copy(a.customer.id, `Sam Rivera ${a.shortCode}`);
  const inB = await copy(b.customer.id, `Sam R ${a.shortCode}`);
  await invoke('set_distribution', { seriesId: b.series.id, contactIds: [inB.id] });

  await page.goto('/');
  await contactsOf(page, a.customer.name);
  await page.getByRole('button', { name: `Share Sam Rivera ${a.shortCode} with all customers` }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Share' }).click();
  await expect(sharedSection(page)).toContainText(`Sam Rivera ${a.shortCode}`);
  // It left Customer A's own Internal list.
  await expect(page.getByRole('button', { name: `Share Sam Rivera ${a.shortCode} with all customers` })).toHaveCount(0);

  // Customer B's copy is merged away; B's series now sends to the shared contact.
  await contactsOf(page, b.customer.name);
  await expect(sharedSection(page)).toContainText(`Sam Rivera ${a.shortCode}`);
  await expect(page.getByText(`Sam R ${a.shortCode}`, { exact: true })).toHaveCount(0);
  const dist = await invoke<{ contact_id: string }[]>('list_distribution', { seriesId: b.series.id });
  const contacts = await invoke<{ id: string; email: string; customer_id: string | null }[]>('list_contacts', {
    customerId: b.customer.id,
  });
  const shared = contacts.find((c) => c.email === email)!;
  expect(shared.customer_id).toBeNull();
  expect(dist.map((d) => d.contact_id)).toEqual([shared.id]);
});

test('your company names the Internal side and fills in its organization', async ({ page }) => {
  const a = await seedSeries('Company');
  await resetSettings({ company_name: 'Northwind Security' });
  const name = `Jo Internal ${a.shortCode}`;

  await page.goto('/');
  await contactsOf(page, a.customer.name);
  await sharedSection(page).getByRole('button', { name: 'New shared contact' }).click();
  const form = page.getByRole('dialog', { name: 'New shared contact' });
  await expect(form.getByRole('radio', { name: 'Northwind Security' })).toBeChecked();
  await expect(form.getByRole('radio', { name: 'Internal' })).toHaveCount(0);
  await form.getByLabel('Full name').fill(name);
  await form.getByRole('button', { name: 'Add contact' }).click();
  await expect(sharedSection(page)).toContainText(name);

  const contacts = await invoke<{ full_name: string; team: string; organization: string }[]>('list_contacts', {
    customerId: a.customer.id,
  });
  const jo = contacts.find((c) => c.full_name === name)!;
  expect([jo.team, jo.organization]).toEqual(['Internal', 'Northwind Security']);

  // The setting is on Settings → You.
  await page.keyboard.press('Meta+K');
  await page.keyboard.type('Settings');
  await page.keyboard.press('Enter');
  await expect(page.getByLabel('Your company')).toHaveValue('Northwind Security');
});
