import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

// A stand-in for Ollama: the first request of a question asks for search
// words, the second for the answer, which cites a passage that exists and
// one that doesn't.
let server: Server;
let received: { messages: { role: string; content: string }[] }[] = [];
let ollamaUrl = '';

test.beforeAll(async () => {
  server = createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    if (req.url === '/api/tags') {
      res.end(JSON.stringify({ models: [{ name: 'llama-test', size: 1 }] }));
      return;
    }
    let body = '';
    req.on('data', (c) => (body += c));
    req.on('end', () => {
      const json = JSON.parse(body);
      received.push(json);
      const prompt: string = json.messages[1].content;
      const content = prompt.startsWith('I search my customer meeting notes')
        ? 'appliances firewalls'
        : 'They run "340 appliances" across twelve sites [1][9].';
      res.end(JSON.stringify({ model: json.model, message: { role: 'assistant', content } }));
    });
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
  ollamaUrl = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => server.close());

test.beforeEach(async () => {
  received = [];
  await stopRunningMeetings();
  await resetSettings({ ai: { default_provider: 'Ollama', ollama_url: ollamaUrl, ollama_model: 'llama-test' } });
});

async function go(page: Page, query: string) {
  await page.keyboard.press('Meta+K');
  await page.keyboard.type(query);
  await page.keyboard.press('Enter');
}

test('help: opens at the page for this screen, searches the manual and follows links', async ({ page }) => {
  await page.goto('/');
  await go(page, 'Settings');
  await expect(page.getByRole('heading', { name: 'Settings', level: 1 }).first()).toBeVisible();

  await page.keyboard.press('F1');
  const panel = page.getByTestId('help-panel');
  await expect(panel.getByLabel('Manual page')).toHaveValue('settings');
  await expect(panel.getByRole('searchbox', { name: 'Search the manual' })).toBeFocused();

  // Search, then open the best match with Enter.
  await page.keyboard.type('resend minutes');
  await expect(panel.getByRole('list', { name: 'Manual results' }).getByRole('button').first()).toContainText('Minutes and sending');
  await page.keyboard.press('Enter');
  await expect(panel.getByLabel('Manual page')).toHaveValue('minutes-and-sending');
  await expect(panel.getByRole('heading', { name: 'Minutes and sending', level: 1 })).toBeVisible();

  // A link to another page opens it in the panel; Back returns.
  await panel.getByLabel('Manual page').selectOption('tasks-notes-decisions');
  await panel.locator('article a[data-page="minutes-and-sending"]').first().click();
  await expect(panel.getByLabel('Manual page')).toHaveValue('minutes-and-sending');
  await panel.getByRole('button', { name: 'Back' }).click();
  await expect(panel.getByLabel('Manual page')).toHaveValue('tasks-notes-decisions');

  // Going to another screen moves Help to its page; Esc closes it.
  await go(page, 'Home');
  await expect(panel.getByLabel('Manual page')).toHaveValue('getting-started');
  await panel.getByRole('searchbox', { name: 'Search the manual' }).focus();
  await page.keyboard.press('Escape');
  await expect(panel).toHaveCount(0);

  // The sidebar button opens it too.
  await page.getByRole('button', { name: 'Help', exact: true }).click();
  await expect(panel.getByLabel('Manual page')).toHaveValue('getting-started');
});

test('chat: ask a question with a local model and open its source', async ({ page }) => {
  const s = await seedSeries('Ask Series');
  const word = `kappa${s.shortCode.toLowerCase()}`;
  const past = await meeting(s.series.id, '2026-09-01T14:00:00.000Z', 'Kickoff');
  await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'Follow-up');
  await invoke('create_note', { meetingId: past.id, body: `They run 340 appliances at ${word} across twelve sites` });

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-01`);
  await expect(page.getByRole('heading', { name: 'Follow-up' })).toBeVisible();
  await page.keyboard.press('/');

  // Ollama is set up, so it answers; it runs on this Mac.
  await expect(page.getByLabel('Answer with')).toHaveValue('Ollama');
  await expect(page.getByTestId('ask-where')).toContainText('nothing leaves your computer');

  await page.keyboard.type(`How many devices does ${word} have?`);
  await page.keyboard.press('Enter');
  const answer = page.getByTestId('chat-answer');
  // The citation of a passage that doesn't exist is dropped.
  await expect(answer).toHaveText('They run "340 appliances" across twelve sites 1.');
  await expect(page.getByTestId('chat-turn')).toContainText('Ollama (llama-test)');

  // The model added search words, and saw only the passages found.
  expect(received).toHaveLength(2);
  const prompt = received[1]!.messages[1]!.content;
  expect(prompt).toContain(`[1] Note · `);
  expect(prompt).toContain(`340 appliances at ${word}`);

  // The source opens the note in its meeting.
  await page.getByRole('list', { name: 'Sources' }).getByRole('button').first().click();
  await expect(page.getByRole('heading', { name: 'Kickoff' })).toBeVisible();
  await expect(page.getByText(`They run 340 appliances at ${word}`)).toBeVisible();
});

test('chat: app questions find the manual, and the prompt can be seen before asking', async ({ page }) => {
  const s = await seedSeries('Ask Manual');
  await meeting(s.series.id, '2026-10-01T14:00:00.000Z', 'Planning');

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-01`);
  await expect(page.getByRole('heading', { name: 'Planning' })).toBeVisible();
  await page.keyboard.press('/');
  await page.getByLabel('Answer with').selectOption('search');
  await page.getByRole('searchbox', { name: 'Search meetings' }).fill('resend the minutes');
  const manual = page.getByRole('list', { name: 'From the manual' });
  await expect(manual.getByRole('button').first()).toContainText('Minutes and sending');
  await manual.getByRole('button').first().click();
  await expect(page.getByTestId('help-panel').getByLabel('Manual page')).toHaveValue('minutes-and-sending');

  // See what will be sent, before anything is.
  await page.getByLabel('Answer with').selectOption('Ollama');
  await page.getByRole('button', { name: 'See what will be sent' }).click();
  const dialog = page.getByRole('dialog', { name: /^What will be sent to Ollama/ });
  await expect(dialog.getByLabel('Prompt')).toContainText('Question: resend the minutes');
  await expect(dialog.getByLabel('Prompt')).toContainText('Cadenze manual, Minutes and sending');
  // Previewing only asked for search words.
  expect(received).toHaveLength(1);
});
