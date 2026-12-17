import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';
import { invoke, meeting, resetSettings, seedSeries, stopRunningMeetings } from './seed';

// A stand-in for Ollama's /api/chat that records what it was sent.
let server: Server;
let received: { model: string; messages: { role: string; content: string }[] }[] = [];
let ollamaUrl = '';

test.beforeAll(async () => {
  server = createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    if (req.url === '/api/tags') {
      res.end(JSON.stringify({ models: [{ name: 'llama-test', size: 4_700_000_000 }, { name: 'mistral-test', size: 2_000_000_000 }] }));
      return;
    }
    let body = '';
    req.on('data', (c) => (body += c));
    req.on('end', () => {
      const json = JSON.parse(body);
      received.push(json);
      res.setHeader('content-type', 'application/json');
      res.end(JSON.stringify({ model: json.model, message: { role: 'assistant', content: 'The team agreed to upgrade in the December window. Dana owns the change request.' } }));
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

test('summary: review exactly what is sent, then summarize with a local model', async ({ page }) => {
  const s = await seedSeries('AI Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'AI sync');
  await invoke('create_task', { meetingId: m.id, input: { title: 'Upgrade firewall firmware' } });
  await invoke('set_transcript', { id: m.id, text: '[00:03] Let us upgrade in the December window.' });

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();

  // The transcript is shown and editable.
  await expect(page.getByRole('textbox', { name: 'Transcript' })).toHaveValue('[00:03] Let us upgrade in the December window.');

  // Ollama is preselected and stays on this machine.
  await expect(page.getByLabel('Summarize with')).toHaveValue('Ollama');
  await expect(page.getByText('Runs on this Mac through Ollama (llama-test)')).toBeVisible();

  // Cloud providers need a key first; nothing can be sent without one.
  await page.getByLabel('Summarize with').selectOption('Anthropic');
  await expect(page.getByText('Add your Claude API key in Settings')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Summarize', exact: true })).toBeDisabled();
  await page.getByLabel('Summarize with').selectOption('Ollama');

  // Preview the exact prompt, then run from there.
  await page.getByRole('button', { name: 'See what will be sent' }).click();
  const dialog = page.getByRole('dialog', { name: 'What will be sent to Ollama (on this Mac)' });
  const prompt = dialog.getByLabel('Prompt');
  await expect(prompt).toContainText(`${s.shortCode}-0001 Upgrade firewall firmware`);
  await expect(prompt).toContainText('[00:03] Let us upgrade in the December window.');
  expect(received).toHaveLength(0); // previewing sends nothing
  await dialog.getByRole('button', { name: 'Summarize with Ollama (on this Mac)' }).click();

  await expect(page.getByRole('textbox', { name: 'Summary' })).toHaveValue(/agreed to upgrade in the December window/);
  await expect(page.getByText('AI-generated · Ollama (llama-test)')).toBeVisible();
  await expect(page.getByRole('article', { name: 'Minutes preview' })).toContainText('Summary (AI-generated)');
  expect(received).toHaveLength(1);
  expect(received[0]!.model).toBe('llama-test');
  expect(received[0]!.messages[1]!.content).toContain('[00:03] Let us upgrade in the December window.');
});

test('recording: consent reminder once per series, live indicator, stop', async ({ page }) => {
  const s = await seedSeries('Rec Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Rec sync');
  await meeting(s.series.id, '2026-10-30T14:00:00.000Z', 'Rec sync two');

  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await expect(page.getByRole('button', { name: 'Record' })).toBeDisabled(); // not started yet
  await page.getByRole('button', { name: 'Start' }).click();
  await page.keyboard.press('r'); // close roll call

  await page.getByRole('button', { name: 'Record' }).click();
  const notice = page.getByRole('dialog', { name: 'Tell everyone this meeting is recorded' });
  await expect(notice).toContainText('Florida');
  await notice.getByRole('button', { name: 'Everyone knows. Start recording' }).click();
  const rec = page.getByRole('button', { name: /Recording .* Stop recording/ });
  await expect(rec).toContainText('REC');
  // Mic and call (system audio) are both recording: two meters.
  await expect(rec).toHaveAccessibleName(/you and the call/);
  await expect(rec).toContainText('You');
  await expect(rec).toContainText('Call');
  await rec.click();
  await expect(page.getByRole('button', { name: 'Record' })).toBeVisible();
  await page.getByRole('button', { name: 'Stop', exact: true }).click();

  // The next meeting in the same series doesn't ask again.
  await go(page, `${s.seriesName} Meetings 2026-10-30`);
  await page.getByRole('button', { name: 'Start' }).click();
  await page.keyboard.press('r');
  await page.getByRole('button', { name: 'Record' }).click();
  await expect(page.getByRole('button', { name: /Recording .* Stop recording/ })).toBeVisible();
  await expect(notice).toBeHidden();
  // Stopping the meeting ends the recording too.
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('button', { name: /Stop recording/ })).toHaveCount(0);
});

test('settings: AI models, keys and transcription model', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await expect(page.getByLabel('Model', { exact: false }).first()).toBeVisible();
  await expect(page.locator('#model-Anthropic')).toHaveValue('claude-opus-5-5');
  await page.locator('#model-OpenAI').fill('my-openai-model');
  await expect(page.getByRole('radio', { name: /small\.en\b/ }).first()).toBeChecked();
  await page.getByRole('radio', { name: /small\.en-tdrz/ }).check();
  const callAudio = page.getByRole('checkbox', { name: /Also record the call/ });
  await expect(callAudio).toBeChecked();
  await callAudio.uncheck();
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  const saved = await invoke<{ ai: { openai_model: string }; transcription: { model: string; capture_system_audio: boolean } }>('get_settings');
  expect(saved.transcription.capture_system_audio).toBe(false);
  expect(saved.ai.openai_model).toBe('my-openai-model');
  expect(saved.transcription.model).toBe('small.en-tdrz');
});

test('settings: Ollama models are picked from what is installed', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  const picker = page.locator('#model-Ollama');
  await expect(picker).toHaveValue('llama-test');
  await expect(picker.locator('option')).toHaveText(['llama-test · 4.4 GB', 'mistral-test · 1.9 GB']);
  await picker.selectOption('mistral-test');
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  expect((await invoke<{ ai: { ollama_model: string } }>('get_settings')).ai.ollama_model).toBe('mistral-test');
});

test('settings: explains when Ollama is not installed or running', async ({ page }) => {
  // Nothing listens on port 9 (discard) locally.
  await resetSettings({ ai: { default_provider: 'Ollama', ollama_url: 'http://127.0.0.1:9', ollama_model: '' } });
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await expect(page.getByRole('alert').filter({ hasText: "Ollama isn't installed or isn't running" })).toBeVisible();
  await expect(page.locator('#model-Ollama')).toBeDisabled();
});

test('minutes: Ollama with no saved model uses an installed one', async ({ page }) => {
  await resetSettings({ ai: { default_provider: 'Ollama', ollama_url: ollamaUrl, ollama_model: '' } });
  const s = await seedSeries('No Model');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Sync');
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByText('Runs on this Mac through Ollama (llama-test)')).toBeVisible();
  await page.getByRole('button', { name: 'Summarize', exact: true }).click();
  await expect(page.getByText('AI-generated · Ollama (llama-test)')).toBeVisible();
  expect(received.at(-1)!.model).toBe('llama-test');
});

test('minutes: Summarize explains when Ollama is unavailable', async ({ page }) => {
  await resetSettings({ ai: { default_provider: 'Ollama', ollama_url: 'http://127.0.0.1:9', ollama_model: '' } });
  const s = await seedSeries('No Ollama');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Sync');
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByText("Ollama isn't running or has no models yet. See Settings → AI.")).toBeVisible();
  await expect(page.getByRole('button', { name: 'Summarize', exact: true })).toBeDisabled();
});

test('settings: MacWhisper engine shows its status and saves', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await expect(page.getByRole('radio', { name: /Built in/ })).toBeChecked();
  await expect(page.getByRole('radio', { name: /small\.en\b/ }).first()).toBeVisible();
  await page.getByRole('radio', { name: /MacWhisper/ }).check();
  await expect(page.getByText('MacWhisper 15.9 (1590)')).toBeVisible();
  await expect(page.getByText('model: Test model')).toBeVisible();
  await expect(page.getByRole('radio', { name: /small\.en\b/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  const saved = await invoke<{ transcription: { engine: string; macwhisper_path: string } }>('get_settings');
  expect(saved.transcription.engine).toBe('MacWhisper');
  expect(saved.transcription.macwhisper_path).toContain('/mw');
});

test('minutes: MacWhisper needs no speech model download', async ({ page }) => {
  await resetSettings({ transcription: { engine: 'MacWhisper' } });
  const s = await seedSeries('MW Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Sync');
  await invoke('set_audio_path_for_test', { id: m.id });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByText('Recorded', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Transcribe', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Download model' })).toHaveCount(0);
});

test('azure: settings save, and Summarize waits for the endpoint', async ({ page }) => {
  const s = await seedSeries('Azure Series');
  await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Sync');
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.locator('#model-AzureOpenAI').fill('cadenze-summaries');
  await page.locator('#set-azure-endpoint').fill('https://co.openai.azure.com');
  await expect(page.locator('#key-AzureOpenAI')).toHaveAttribute('type', 'password');
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  const saved = await invoke<{ ai: { azure_endpoint: string; azure_deployment: string } }>('get_settings');
  expect(saved.ai.azure_deployment).toBe('cadenze-summaries');
  expect(saved.ai.azure_endpoint).toBe('https://co.openai.azure.com');

  await resetSettings({ ai: { default_provider: 'AzureOpenAI', azure_endpoint: '', azure_deployment: '' } });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByLabel('Summarize with')).toHaveValue('AzureOpenAI');
  await expect(page.getByRole('button', { name: 'Summarize', exact: true })).toBeDisabled();
});

test("who's who: match voices to people, then summarize with the names", async ({ page }) => {
  const s = await seedSeries('Voices Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Voices sync');
  await invoke('set_transcript', {
    id: m.id,
    text: '[00:01] Manny: Thanks for joining.\n[00:05] Speaker 1: We finished lab testing yesterday.\n[00:09] Speaker 2: I will book the change window.\n[00:12] Speaker 3: The window works for me too.',
  });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();

  const whos = page.locator('details', { hasText: "Who's who" });
  await expect(whos).toContainText('3 of 4 still to match');
  await expect(whos).toContainText('I will book the change window.');
  await expect(whos.getByRole('button', { name: 'Apply names' })).toBeDisabled();

  await whos.getByLabel('Name for Speaker 1').fill('Dana Whitfield');
  await whos.getByLabel('Name for Speaker 2').fill('Ravi Menon');
  await whos.getByLabel('Name for Speaker 3').fill('Dana Whitfield'); // the same person, split in two
  await whos.getByRole('button', { name: 'Apply names' }).click();

  const transcript = page.getByRole('textbox', { name: 'Transcript' });
  await expect(transcript).toHaveValue(/\[00:05\] Dana Whitfield: We finished/);
  await expect(transcript).toHaveValue(/\[00:09\] Ravi Menon: I will book/);
  await expect(transcript).toHaveValue(/\[00:12\] Dana Whitfield: The window works/);
  await expect(whos).toContainText('all matched');
  // It folds away once everyone is matched, and reopens to correct a name.
  await expect(whos.getByLabel('Name for Dana Whitfield')).toBeHidden();
  await whos.getByText("Who's who").click();
  await expect(whos.getByLabel('Name for Dana Whitfield')).toBeVisible();

  // The names, not the placeholders, reach the summary.
  await page.getByRole('button', { name: 'Summarize', exact: true }).click();
  await expect(page.getByText('AI-generated · Ollama (llama-test)')).toBeVisible();
  const sent = received.at(-1)!.messages;
  expect(sent[1]!.content).toContain('[00:09] Ravi Menon: I will book the change window.');
  expect(sent[1]!.content).not.toContain('Speaker 2');
  expect(sent[0]!.content).toContain('never guess who that is');
});

test("who's who stays out of the way without speakers", async ({ page }) => {
  const s = await seedSeries('Plain Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Plain sync');
  await invoke('set_transcript', { id: m.id, text: '[00:01] Let us begin.\n[00:04] One note: the window moved.' });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByRole('textbox', { name: 'Transcript' })).toHaveValue(/One note/);
  await expect(page.getByText("Who's who")).toHaveCount(0);
});

test("who's who: hear a voice to recognize it", async ({ page }) => {
  const s = await seedSeries('Listen Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Listen sync');
  await invoke('write_test_recording', { id: m.id });
  await invoke('set_transcript', { id: m.id, text: '[00:01] Speaker 1: We finished lab testing yesterday.\n[00:09] Speaker 2: I will book the window.' });
  await page.addInitScript(() => {
    // Headless browsers have no audio output: record what would play.
    const w = window as unknown as { played: string[] };
    w.played = [];
    HTMLMediaElement.prototype.play = function () {
      w.played.push(this.src);
      return Promise.resolve();
    };
  });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();

  const play = page.getByRole('button', { name: 'Play Speaker 2 at 0:09' });
  await play.focus();
  await page.keyboard.press('Enter');
  const stop = page.getByRole('button', { name: 'Stop Speaker 2 at 0:09' });
  await expect(stop).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => page.evaluate(() => (window as unknown as { played: string[] }).played.length)).toBe(1);
  // The clip is a real, decodable WAV.
  const header = await page.evaluate(async () => {
    const src = (window as unknown as { played: string[] }).played[0]!;
    const bytes = new Uint8Array(await (await fetch(src)).arrayBuffer());
    return { riff: String.fromCharCode(...bytes.slice(0, 4)), size: bytes.length };
  });
  expect(header.riff).toBe('RIFF');
  expect(header.size).toBeGreaterThan(100_000);

  // A second press stops it, and another sample takes over.
  await stop.click();
  await expect(play).toBeVisible();
  await page.getByRole('button', { name: 'Play Speaker 1 at 0:01' }).click();
  await expect(page.getByRole('button', { name: 'Stop Speaker 1 at 0:01' })).toBeVisible();
});

test("who's who: no play button for a pasted transcript", async ({ page }) => {
  const s = await seedSeries('Pasted Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Pasted sync');
  await invoke('set_transcript', { id: m.id, text: '[00:01] Speaker 1: Hello there.\n[00:09] Speaker 2: Hi.' });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await expect(page.getByLabel('Name for Speaker 1')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Play / })).toHaveCount(0);
});

test("who's who: a single unknown voice can be named with Enter", async ({ page }) => {
  const s = await seedSeries('Unknown Series');
  const m = await meeting(s.series.id, '2026-11-03T16:00:00.000Z', 'Unknown sync');
  await invoke('set_transcript', { id: m.id, text: '[00:02] Unknown: Testing one.\n[00:04] Unknown: Testing two.' });
  await page.goto('/');
  await go(page, `${s.seriesName} Meetings 2026-11-03`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  await page.getByLabel('Name for Unknown').fill('Manny Fernandez');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('textbox', { name: 'Transcript' })).toHaveValue(/\[00:04\] Manny Fernandez: Testing two/);
});

test('remote Ollama: its own name, address and model, side by side with this Mac', async ({ page }) => {
  // This Mac's Ollama is off; the remote one (the stand-in server) answers.
  await resetSettings({ ai: { default_provider: 'Ollama', ollama_url: 'http://127.0.0.1:9', ollama_model: '' } });
  const s = await seedSeries('Remote Series');
  const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Remote sync');
  await invoke('set_transcript', { id: m.id, text: '[00:01] Speaker 1: Lab testing is done.' });

  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.locator('#set-ollama-remote-url').fill(ollamaUrl);
  await page.locator('#set-ollama-remote-url').press('Tab'); // change → asks it for models
  await expect(page.locator('#model-OllamaRemote')).toHaveValue('llama-test');
  await page.locator('#set-ollama-remote-url-name').fill('Lab box');
  await page.getByRole('button', { name: 'Save settings' }).click();
  await expect(page.getByText('Settings saved')).toBeVisible();

  await go(page, `${s.seriesName} Meetings 2026-10-29`);
  await page.getByRole('button', { name: 'Minutes', exact: true }).click();
  const picker = page.getByLabel('Summarize with');
  await expect(picker.locator('option[value="OllamaRemote"]')).toHaveText('Ollama on Lab box');
  // This Mac's Ollama is down: it says so and won't run.
  await expect(page.getByText("Ollama isn't running or has no models yet")).toBeVisible();
  await picker.selectOption('OllamaRemote');
  const host = ollamaUrl.replace('http://', '');
  await expect(page.getByText(`Runs on Lab box (${host}) through Ollama (llama-test)`)).toBeVisible();
  await page.getByRole('button', { name: 'Summarize', exact: true }).click();
  await expect(page.getByText('AI-generated · Ollama on Lab box (llama-test)')).toBeVisible();
  expect(received.at(-1)!.model).toBe('llama-test');
});

test('fluidvoice: import a FluidMeet transcript with its speakers', async ({ page }) => {
  // A stand-in for FluidVoice's Local API.
  const fluid = createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    if (req.headers.origin) {
      res.statusCode = 403;
      res.end(JSON.stringify({ error: 'Browser requests are not allowed.' }));
    } else if (req.url === '/v1/health') {
      res.end(JSON.stringify({ status: 'ok', version: '1.6.15' }));
    } else if (req.url?.startsWith('/v1/meetings?')) {
      res.end(JSON.stringify({ count: 1, items: [{ id: '9A33F8FE-B936-47DD-9D1A-1BC05A4B845E', title: 'Engineering sync', startedAt: '2026-10-29T14:00:05Z', endedAt: '2026-10-29T14:30:00Z', durationSeconds: 1795, state: 'completed', transcriptIsComplete: true }] }));
    } else if (req.url?.startsWith('/v1/meetings/transcript?')) {
      res.end(JSON.stringify({
        startedAt: '2026-10-29T14:00:05Z',
        speakers: [
          { id: 'a', displayName: 'Manny', isLocalUser: true },
          { id: 'b', displayName: 'Dana Whitfield', isLocalUser: false },
          { id: 'c', displayName: 'Speaker 3', isLocalUser: false },
        ],
        segments: [
          { startSeconds: 1, speakerID: 'a', text: 'Thanks for joining.', isLikelyEcho: false },
          { startSeconds: 4, speakerID: 'b', text: 'The failover worked.', isLikelyEcho: false },
          { startSeconds: 9, speakerID: 'c', text: 'I will book the window.', isLikelyEcho: false },
        ],
      }));
    } else {
      res.statusCode = 404;
      res.end(JSON.stringify({ error: 'Route not found.' }));
    }
  });
  await new Promise<void>((r) => fluid.listen(0, '127.0.0.1', r));
  try {
    await resetSettings({ sender_name: 'Manny Fernandez', transcription: { fluidvoice_port: (fluid.address() as AddressInfo).port } });
    const s = await seedSeries('Fluid Series');
    const m = await meeting(s.series.id, '2026-10-29T14:00:00.000Z', 'Sync');
    await invoke('set_transcript', { id: m.id, text: '[00:01] Old text.' });

    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).click();
    await expect(page.getByText('FluidVoice 1.6.15 is answering')).toBeVisible();

    await go(page, `${s.seriesName} Meetings 2026-10-29`);
    await page.getByRole('button', { name: 'Minutes', exact: true }).click();
    await page.getByRole('button', { name: 'From FluidVoice' }).click();
    await page.getByRole('radio', { name: /Engineering sync/ }).check();
    await page.getByRole('button', { name: 'Replace transcript' }).click();
    await expect(page.getByText('Transcript imported from FluidVoice')).toBeVisible();

    // The meeting was never started, so FluidVoice's own times; you get your first name.
    const box = page.getByRole('textbox', { name: 'Transcript' });
    await expect(box).toHaveValue('[00:01] Manny: Thanks for joining.\n[00:04] Dana Whitfield: The failover worked.\n[00:09] Speaker 3: I will book the window.');
    // The voice FluidVoice couldn't name is offered in Who's who.
    await expect(page.getByText('1 of 3 still to match')).toBeVisible();
  } finally {
    fluid.close();
  }
});
