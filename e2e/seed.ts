// Seeds data straight through the bridge so each test starts at the screen it
// is about. All names are fictional.

const BRIDGE = 'http://127.0.0.1:1430';

export async function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const send = () =>
    fetch(`${BRIDGE}/invoke/${cmd}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(args),
    });
  // The bridge closes each connection after replying; very rarely Node writes
  // into one that is already closing (EPIPE). Retry transport errors once;
  // errors returned by the app are never retried.
  const res = await send().catch(() => send());
  const body = (await res.json()) as T;
  if (!res.ok) throw new Error(`${cmd} failed: ${JSON.stringify(body)}`);
  return body;
}

interface Row {
  id: string;
}

/** A unique short code per test, since the bridge database lives for the whole run. */
let counter = 0;
const code = () => `T${Date.now().toString(36).slice(-4).toUpperCase()}${counter++}`;

export async function seedSeries(seriesName = 'Bi-Weekly Engineering') {
  const shortCode = code();
  const customer = await invoke<Row & { name: string }>('create_customer', {
    input: { name: `Acme Logistics ${shortCode}`, short_code: shortCode, notes: '' },
  });
  const contact = (team: string, full_name: string, email: string, organization = '') =>
    invoke<Row>('create_contact', {
      customerId: customer.id,
      input: { team, full_name, organization, title: '', email, phone: '', notes: '' },
    });
  const dana = await contact('Customer', 'Dana Whitfield', 'dana@acme.example');
  const ravi = await contact('Internal', 'Ravi Menon', 'ravi@yourco.example');
  const lena = await contact('Partner', 'Lena Ortiz', '', 'Northwind Integrators');
  const series = await invoke<Row>('create_series', {
    customerId: customer.id,
    input: { name: `${seriesName} ${shortCode}`, cadence: 'BiWeekly', goals: '', intent: '' },
  });
  await invoke('set_stakeholders', {
    seriesId: series.id,
    entries: [
      { contact_id: dana.id, role: 'PointOfContact' },
      { contact_id: ravi.id, role: 'Stakeholder' },
    ],
  });
  // The name carries the short code so palette searches hit this run's series.
  return { shortCode, customer, series, seriesName: `${seriesName} ${shortCode}`, dana, ravi, lena };
}

export function meeting(seriesId: string, scheduledAt: string, title = '') {
  return invoke<Row>('create_meeting', { seriesId, input: { title, scheduled_at: scheduledAt } });
}

interface NavTree {
  series: { meetings: { id: string; status: string }[] }[];
}

export async function stopRunningMeetings() {
  const tree = await invoke<NavTree[]>('nav_tree');
  for (const m of tree.flatMap((c) => c.series.flatMap((s) => s.meetings))) {
    if (m.status === 'InProgress') await invoke('stop_meeting', { id: m.id });
  }
}

/** Settings live in the bridge's profile for the whole run; start each test clean. */
export function resetSettings(overrides: Record<string, unknown> = {}) {
  return invoke('save_settings', {
    settings: {
      sender_name: '',
      sender_email: '',
      smtp: { host: '', port: 587, security: 'StartTls', username: '' },
      mail_app: '',
      subject_template: 'Minutes: {series} – {date}',
      body_template: 'Attached.',
      ...overrides,
    },
  });
}
