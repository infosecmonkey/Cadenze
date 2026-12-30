// Mirrors the Rust structs in src-tauri/src/domain. Field names are snake_case
// on purpose: they match the database and the .cadenze export format.

/** Internal is your own side; Settings → Your company names it (see sideLabel). */
export type Team = 'Customer' | 'Internal' | 'Partner';
export const TEAMS: Team[] = ['Customer', 'Internal', 'Partner'];

export type Cadence = 'OneOff' | 'Weekly' | 'BiWeekly' | 'Monthly' | 'Quarterly' | 'Custom';
export const CADENCES: { value: Cadence; label: string }[] = [
  { value: 'OneOff', label: 'One-off' },
  { value: 'Weekly', label: 'Weekly' },
  { value: 'BiWeekly', label: 'Bi-weekly' },
  { value: 'Monthly', label: 'Monthly' },
  { value: 'Quarterly', label: 'Quarterly' },
  { value: 'Custom', label: 'Custom' },
];

export type StakeholderRole = 'Stakeholder' | 'PointOfContact' | 'Attendee';
export const ROLES: { value: StakeholderRole; label: string }[] = [
  { value: 'Stakeholder', label: 'Stakeholder' },
  { value: 'PointOfContact', label: 'Point of contact' },
  { value: 'Attendee', label: 'Attendee' },
];

export type MeetingStatus = 'Planned' | 'InProgress' | 'Completed';

interface Row {
  id: string;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

export interface Customer extends Row {
  name: string;
  short_code: string;
  notes: string;
}
export type CustomerInput = Pick<Customer, 'name' | 'short_code' | 'notes'>;

export interface Contact extends Row {
  /** null = shared with every customer (Internal and Partner only). */
  customer_id: string | null;
  team: Team;
  organization: string;
  full_name: string;
  title: string;
  email: string;
  phone: string;
  notes: string;
}
export type ContactInput = Pick<
  Contact,
  'team' | 'organization' | 'full_name' | 'title' | 'email' | 'phone' | 'notes'
>;

export interface MeetingSeries extends Row {
  customer_id: string;
  name: string;
  cadence: Cadence;
  goals: string;
  intent: string;
  recording_notice_at: string | null;
  /** null shows the default, red. */
  color: SeriesColor | null;
  /** Who runs the series; its meetings have this owner unless one says otherwise. */
  owner_contact_id: string | null;
  /** How people usually join; check-ins start with it. null = web meeting. */
  default_join_mode: JoinMode | null;
  /** A one-off meeting's own series: one meeting, not shown as a series. */
  one_off: boolean;
}
export type SeriesInput = Pick<MeetingSeries, 'name' | 'cadence' | 'goals' | 'intent' | 'color' | 'owner_contact_id' | 'default_join_mode'>;

export type SeriesColor = 'red' | 'orange' | 'yellow' | 'green' | 'aqua' | 'blue' | 'violet' | 'magenta';
/** In the validated palette order, so neighbouring swatches stay distinct. Red is the default. */
export const SERIES_COLORS: { value: SeriesColor; label: string }[] = [
  { value: 'blue', label: 'Blue' },
  { value: 'orange', label: 'Orange' },
  { value: 'aqua', label: 'Aqua' },
  { value: 'yellow', label: 'Yellow' },
  { value: 'magenta', label: 'Magenta' },
  { value: 'green', label: 'Green' },
  { value: 'violet', label: 'Violet' },
  { value: 'red', label: 'Red (default)' },
];
/** CSS color for a series; meetings use a softer mix of it. */
export function seriesColor(c: SeriesColor | null | undefined): string {
  return `var(--sc-${c ?? 'red'})`;
}

export interface SeriesContact extends Row {
  series_id: string;
  contact_id: string;
  role: StakeholderRole;
}

export interface SeriesDistribution extends Row {
  series_id: string;
  contact_id: string;
}

export interface StakeholderInput {
  contact_id: string;
  role: StakeholderRole;
}

export interface Meeting extends Row {
  series_id: string;
  title: string;
  scheduled_at: string;
  started_at: string | null;
  ended_at: string | null;
  audio_path: string | null;
  transcript: string | null;
  ai_summary: string | null;
  summary_provider: string | null;
  status: MeetingStatus;
  /** Who ran this one, when it wasn't the series owner. */
  owner_contact_id: string | null;
  auto_stopped: boolean;
}
export interface MeetingInput {
  title: string;
  scheduled_at: string;
  owner_contact_id?: string | null;
}

export interface NavMeeting {
  id: string;
  title: string;
  scheduled_at: string;
  status: MeetingStatus;
  /** Running on another device (seen through sync). */
  elsewhere: boolean;
}
export interface NavSeries {
  id: string;
  name: string;
  cadence: Cadence;
  color: SeriesColor | null;
  /** A one-off meeting's hidden series: listed under "One-off meetings". */
  one_off: boolean;
  meetings: NavMeeting[];
}
export interface NavCustomer {
  id: string;
  name: string;
  short_code: string;
  contact_count: number;
  series: NavSeries[];
}

export type Level = 'Low' | 'Medium' | 'High' | 'Critical';
export const LEVELS: Level[] = ['Low', 'Medium', 'High', 'Critical'];

export type TaskStatus = 'Open' | 'InProgress' | 'Pending' | 'Delayed' | 'Closed';
export const TASK_STATUSES: { value: TaskStatus; label: string }[] = [
  { value: 'Open', label: 'Open' },
  { value: 'InProgress', label: 'In progress' },
  { value: 'Pending', label: 'Pending' },
  { value: 'Delayed', label: 'Delayed' },
  { value: 'Closed', label: 'Closed' },
];

export interface Task extends Row {
  customer_id: string;
  series_id: string;
  created_in_meeting_id: string | null;
  task_seq: number;
  task_key: string;
  title: string;
  description: string;
  severity: Level;
  criticality: Level;
  status: TaskStatus;
  due_date: string | null;
  /** Local "HH:MM"; null on tasks from before due times (due at the end of the day). */
  due_time: string | null;
  percent_complete: number;
  closed_at: string | null;
  /** Merged into this task (and closed). */
  merged_into_id: string | null;
}

export interface TaskAssignee extends Row {
  task_id: string;
  contact_id: string;
  is_primary: boolean;
}

export interface TaskUpdate extends Row {
  task_id: string;
  meeting_id: string;
  body: string;
  percent_complete: number | null;
  /** Sent here from a merged item's history: that entry's id. */
  copied_from: string | null;
}

export interface TaskView extends Task {
  effective_status: TaskStatus;
  assignees: TaskAssignee[];
  /** Teams that own the task; their members get it in action items. */
  teams: string[];
  /** Tasks and notes merged into this one (its History tab). */
  merged_count: number;
  /** The key of the task this one was merged into. */
  merged_into_key: string | null;
  updates: TaskUpdate[];
  /** Next steps, oldest first. */
  steps: TaskStep[];
}

/** A next step on a task; it can be ticked off or made a task of its own. */
export interface TaskStep {
  id: string;
  task_id: string;
  body: string;
  done: boolean;
  converted_task_id: string | null;
  converted_key: string | null;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

/** One line of a merged item's history. */
export interface HistoryEntry {
  /** An update or note id, or `desc:<task id>`. */
  id: string;
  at: string;
  label: 'Description' | 'Update' | 'Note';
  body: string;
  percent_complete: number | null;
  /** Already sent to the main card. */
  sent: boolean;
}

export interface MergedItem {
  kind: 'Task' | 'Note';
  id: string;
  key: string | null;
  title: string;
  entries: HistoryEntry[];
}

/** A working group in one series (Server Team, Security Team); people from any side, in several teams. */
export interface TeamView extends Row {
  customer_id: string | null;
  series_id: string | null;
  name: string;
  /** Contact ids. */
  members: string[];
}

export type TaskInput = Pick<
  Task,
  'title' | 'description' | 'severity' | 'criticality' | 'status' | 'due_date' | 'due_time'
>;

export interface AssigneesInput {
  primary: string | null;
  secondaries: string[];
  /** Owning teams. */
  teams?: string[];
}

export interface Note extends Row {
  meeting_id: string;
  body: string;
  merged_into_task_id?: string | null;
}

export interface Decision extends Row {
  meeting_id: string;
  title: string;
  body: string;
}

export interface DecisionView extends Decision {
  decided_by: string[];
  task_ids: string[];
}

export interface DecisionInput {
  title: string;
  body: string;
  decided_by: string[];
  task_ids: string[];
}

export interface RollCallEntry {
  contact_id: string;
  role: StakeholderRole | null;
  present: boolean;
  checked_in_at: string | null;
  join_mode: JoinMode | null;
}

/** How someone joined a meeting. */
export type JoinMode = 'InPerson' | 'Web' | 'Phone';
export const JOIN_MODES: { value: JoinMode; label: string }[] = [
  { value: 'InPerson', label: 'In person' },
  { value: 'Web', label: 'Web meeting' },
  { value: 'Phone', label: 'Phone' },
];

export interface Workspace {
  meeting: Meeting;
  running_elsewhere: boolean;
  series: MeetingSeries;
  customer: Customer;
  contacts: Contact[];
  roll_call: RollCallEntry[];
  tasks: TaskView[];
  notes: Note[];
  decisions: DecisionView[];
  /** The series' teams. */
  teams: TeamView[];
}

export interface StatusCounts {
  open: number;
  in_progress: number;
  pending: number;
  delayed: number;
  closed: number;
}

export interface TrendPoint {
  meeting_id: string;
  scheduled_at: string;
  at: string;
  open: number;
  closed: number;
}

export interface DashboardMeeting {
  id: string;
  title: string;
  scheduled_at: string;
  status: MeetingStatus;
  present: number;
  roll_call: number;
  report_version: number | null;
  report_recipients: number;
}

export interface Dashboard {
  counts: StatusCounts;
  trend: TrendPoint[];
  meetings: DashboardMeeting[];
}

export interface MinutesPerson {
  name: string;
  title: string;
  organization: string;
  team: Team;
  /** "in person", "web meeting", "phone"; attendees only. */
  joined: string | null;
}

/** The summary laid out for reading. */
export interface SummaryBlock {
  kind: 'heading' | 'bullet' | 'text';
  text: string;
}

export interface Minutes {
  customer: string;
  short_code: string;
  series: string;
  title: string;
  date: string;
  date_iso: string;
  start: string | null;
  end: string | null;
  duration: string | null;
  /** Who ran it: the meeting's own owner, or the series owner. */
  owner: string | null;
  attendees: { team: Team; label: string; people: MinutesPerson[] }[];
  absent: MinutesPerson[];
  summary: { text: string; blocks: SummaryBlock[]; ai: boolean; provider: string | null } | null;
  decisions: { title: string; body: string; decided_by: string[]; tasks: string[] }[];
  new_tasks: {
    key: string;
    title: string;
    primary: string | null;
    secondary: string[];
    teams: string[];
    severity: Level;
    criticality: Level;
    due: string | null;
    status: string;
  }[];
  updated_tasks: {
    key: string;
    title: string;
    updates: { time: string; body: string; percent: number | null }[];
    percent: number;
    status: string;
  }[];
  notes: string[];
  snapshot: StatusCounts;
  generated_at: string;
}

export type SendMethod = 'SMTP' | 'MailClient' | 'Manual';

export type ActionScope = 'ThisMeeting' | 'AllOpen';

export interface ActionItem {
  key: string;
  title: string;
  status: string;
  percent: number;
  due: string | null;
  overdue: boolean;
  /** A secondary owner rather than the one responsible. */
  supporting: boolean;
  /** Theirs as a member of this team, not by name. */
  via_team: string | null;
  latest_update: string | null;
  /** Next steps still to do. */
  next_steps: string[];
}

/** One person's action-item email, as it would go out now. */
export interface ActionPerson {
  contact_id: string;
  name: string;
  email: string;
  team: Team;
  items: ActionItem[];
  subject: string;
  body: string;
  last_sent: string | null;
}

export interface ActionItemSent {
  id: string;
  contact_id: string;
  email: string;
  scope: ActionScope;
  item_count: number;
  sent_at: string;
  method: SendMethod;
  status: 'Sent' | 'Drafted' | 'Failed';
  error: string | null;
}
export type SendStatus = 'Sent' | 'Drafted' | 'Failed';

export interface Distribution extends Row {
  report_id: string;
  contact_id: string;
  email: string;
  sent_at: string;
  method: SendMethod;
  status: SendStatus;
  error: string | null;
}

export interface ReportView extends Row {
  meeting_id: string;
  version: number;
  pdf_path: string;
  generated_at: string;
  file_name: string;
  distributions: Distribution[];
  /** The PDF is on this Mac (with sync, it can still be on its way). */
  on_disk: boolean;
}

export interface SendRequest {
  contact_ids: string[];
  subject: string;
  body: string;
  method: SendMethod;
}

export type SmtpSecurity = 'StartTls' | 'Tls' | 'None';

export interface BackupSettings {
  targets: string[];
  keep: number;
  every_hours: number;
  on_stop: boolean;
  on_close: boolean;
}

export interface BackupInfo {
  path: string;
  file_name: string;
  target: string;
  created_at: string;
  reason: string;
  size: number;
}

export interface BackupOutcome {
  written: BackupInfo[];
  errors: string[];
}

export type CsvKind = 'Tasks' | 'Notes';
export interface CsvTarget {
  series_id: string;
  meeting_id: string | null;
}
export interface CsvPreview {
  kind: CsvKind;
  tasks: { line: number; title: string; primary_email: string | null; secondary_emails: string[]; status: TaskStatus; due_date: string | null }[];
  notes: { line: number; body: string }[];
  errors: { line: number; message: string }[];
  matched: Record<string, string>;
  unmatched: { email: string; lines: number[] }[];
}
export type EmailMapping =
  | { kind: 'Existing'; contact_id: string }
  | { kind: 'Create'; full_name: string; team: Team };
export interface CsvImportSummary {
  created: number;
  contacts_created: number;
  backup: string | null;
}

export type BundleScope = { kind: 'Series'; id: string } | { kind: 'Customer'; id: string };
export interface BundleManifest {
  format: string;
  format_version: number;
  schema_version: number;
  exported_by: string;
  exported_at: string;
  scope: { kind: string; id: string; name: string; customer: string };
  counts: Record<string, number>;
}
export type Choice = 'Mine' | 'Theirs';
export interface BundleConflict {
  key: string;
  table: string;
  label: string;
  fields: { field: string; mine: unknown; theirs: unknown }[];
  mine_updated_at: string;
  theirs_updated_at: string;
  default: Choice;
  choice: Choice;
}
export interface ImportPlan {
  manifest: BundleManifest;
  customer_clash: { short_code: string; local_name: string; incoming_name: string } | null;
  counts: Record<string, { insert: number; update: number; unchanged: number; keep: number; skip: number }>;
  conflicts: BundleConflict[];
  matched_contacts: string[];
  rekeyed: { old_key: string; new_key: string; title: string }[];
  warnings: string[];
}
export interface ImportOptions {
  merge_customer: boolean;
  choices: Record<string, Choice>;
  theirs_for_all: boolean;
}
export interface ImportResult {
  plan: ImportPlan;
  files: number;
  backup: string | null;
}
export interface ExportSummary {
  path: string;
  rows: number;
  files: number;
}

export type Provider = 'Anthropic' | 'OpenAI' | 'Gemini' | 'AzureOpenAI' | 'Ollama' | 'OllamaRemote';
export const PROVIDERS: { value: Provider; label: string; cloud: boolean; company: string }[] = [
  { value: 'Anthropic', label: 'Claude', cloud: true, company: 'Anthropic' },
  { value: 'OpenAI', label: 'OpenAI', cloud: true, company: 'OpenAI' },
  { value: 'Gemini', label: 'Gemini', cloud: true, company: 'Google' },
  { value: 'AzureOpenAI', label: 'Azure OpenAI', cloud: true, company: "your company's Azure OpenAI deployment" },
  { value: 'Ollama', label: 'Ollama (on this Mac)', cloud: false, company: 'Ollama' },
  { value: 'OllamaRemote', label: 'Ollama (remote)', cloud: false, company: 'your remote Ollama' },
];

/** The remote Ollama goes by the name you gave it: "Ollama on Home server". */
export function providerLabel(p: Provider, ai: AiSettings | undefined): string {
  if (p === 'OllamaRemote') return `Ollama on ${ai?.ollama_remote_name.trim() || 'remote'}`;
  return PROVIDERS.find((x) => x.value === p)!.label;
}

export interface AiSettings {
  default_provider: Provider;
  anthropic_model: string;
  openai_model: string;
  gemini_model: string;
  ollama_url: string;
  ollama_model: string;
  ollama_remote_name: string;
  ollama_remote_url: string;
  ollama_remote_model: string;
  azure_endpoint: string;
  azure_deployment: string;
  prompt_template: string;
  /** Asking in Chat. Placeholders: {question} {passages} {conversation} {today} */
  ask_template: string;
}

export type TranscriptionEngine = 'Whisper' | 'MacWhisper';

export interface MacWhisperStatus {
  installed: boolean;
  version: string | null;
  /** The model selected in MacWhisper. */
  model: string | null;
}

export interface FluidVoiceStatus {
  running: boolean;
  version: string | null;
}

/** A FluidMeet recording that can be imported as a transcript. */
export interface FluidVoiceRecording {
  id: string;
  title: string;
  startedAt: string | null;
  endedAt: string | null;
  durationSeconds: number;
  state: string;
  transcriptIsComplete: boolean;
  /** Seconds it overlaps this meeting; 0 for none. */
  overlapSeconds: number;
}

export interface TranscriptionSettings {
  engine: TranscriptionEngine;
  macwhisper_path: string;
  /** FluidVoice's Local API port on 127.0.0.1. */
  fluidvoice_port: number;
  model: string;
  auto_after_stop: boolean;
  /** Also record what the Mac plays (the remote side of a call). macOS only. */
  capture_system_audio: boolean;
}

/** One voice in a transcript. */
export interface Voice {
  label: string;
  /** Still a placeholder ("Speaker 2", "Remote") rather than a person. */
  unmatched: boolean;
  lines: number;
  samples: VoiceSample[];
}

export interface VoiceSample {
  text: string;
  /** Where it is in the recording, in seconds. */
  start: number | null;
  seconds: number;
}

export interface Job {
  key: string;
  progress: number;
  state: 'Running' | 'Done' | 'Failed' | 'Cancelled';
  message: string | null;
}

/** A model the local Ollama has downloaded. */
export interface OllamaModel {
  name: string;
  /** Bytes on disk. */
  size: number;
}

export interface RecordingStatus {
  meeting_id: string | null;
  level: number;
  seconds: number;
  device: string | null;
  /** The remote side (system audio) is being recorded too. */
  system: boolean;
  system_level: number;
  /** Why system audio isn't recorded, when it was wanted. */
  system_error: string | null;
}

export interface WhisperModel {
  id: string;
  file: string;
  size_mb: number;
  description: string;
  english: boolean;
  speaker_turns: boolean;
  downloaded: boolean;
  download: Job | null;
}

export interface Settings {
  /** Names the Internal side; empty shows "Internal". */
  company_name: string;
  sender_name: string;
  sender_email: string;
  smtp: { host: string; port: number; security: SmtpSecurity; username: string };
  mail_app: string;
  subject_template: string;
  body_template: string;
  backup: BackupSettings;
  ai: AiSettings;
  transcription: TranscriptionSettings;
  meeting: MeetingSettings;
  tasks: { /** "HH:MM" given to a due date set without a time. */ default_due_time: string };
  /** Look for a newer release on GitHub at launch. */
  check_updates: boolean;
}

/** When a running meeting counts as forgotten. */
export interface MeetingSettings {
  /** No typing, clicks or recorded sound for this long asks "Still in the meeting?"; 0 = off. */
  idle_minutes: number;
  /** How long that question waits before stopping the meeting. */
  countdown_minutes: number;
}

export function fillTemplate(t: string, v: { customer: string; series: string; title: string; date: string }) {
  return t
    .replaceAll('{customer}', v.customer)
    .replaceAll('{series}', v.series)
    .replaceAll('{title}', v.title)
    .replaceAll('{date}', v.date);
}

export function taskStatusLabel(s: TaskStatus): string {
  return TASK_STATUSES.find((x) => x.value === s)?.label ?? s;
}

export function taskInput(t: Task): TaskInput {
  const { title, description, severity, criticality, status, due_date, due_time } = t;
  return { title, description, severity, criticality, status, due_date, due_time };
}

export interface AppError {
  kind: 'db' | 'migrate' | 'not_found' | 'validation' | 'conflict' | 'io' | 'mail';
  message: string;
}

export function cadenceLabel(c: Cadence): string {
  return CADENCES.find((x) => x.value === c)?.label ?? c;
}

export function roleLabel(r: StakeholderRole): string {
  return ROLES.find((x) => x.value === r)?.label ?? r;
}

export function errorMessage(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e && typeof e === 'object' && 'message' in e) return String(e.message);
  return 'Something went wrong';
}

// ---- Sync (src-tauri/src/sync) ----

export interface SyncReport {
  applied: number;
  skipped: number;
  merged: number;
  held: number;
  rekeyed: { old_key: string; new_key: string }[];
  pushed: number;
  needs_update: boolean;
  files: { uploaded: number; downloaded: number; waiting: number };
  /** Rows too large to sync (a transcript of megabytes), left out. */
  too_large: string[];
}

export interface SyncStatus {
  device_id: string | null;
  enabled: boolean;
  cursor: number;
  last_sync_at: string | null;
  last_error: string | null;
  pending: number;
  server_url: string | null;
  device_name: string | null;
  held: number;
  running: boolean;
  /** Goes up whenever other devices' changes were written here. */
  changes: number;
  last_report: SyncReport | null;
  /** The last round couldn't reach the server; changes wait on this Mac. */
  offline: boolean;
  local_customers: number;
}

export interface HeldRow {
  table: string;
  row_id: string;
  reason: string;
  held_at: string;
  label: string | null;
}


// Search inside meetings (docs/design/meeting-chat.md).
export type SearchKind = 'task' | 'step' | 'update' | 'note' | 'decision' | 'summary' | 'transcript';
export type SearchScopeKind = 'meeting' | 'series' | 'customer' | 'all';
export interface SearchScope {
  kind: SearchScopeKind;
  id?: string | null;
}
export interface SearchHit {
  kind: SearchKind;
  row_id: string;
  meeting_id: string | null;
  meeting_title: string | null;
  meeting_at: string | null;
  task_id: string | null;
  task_key: string | null;
  task_title: string | null;
  series_id: string;
  series_name: string;
  one_off: boolean;
  customer_id: string;
  customer_name: string;
  /** A transcript passage's start, in seconds. */
  at_s: number | null;
  /** Matching words between \u0001 and \u0002. */
  snippet: string;
}
export interface SearchResults {
  hits: SearchHit[];
  /** No passage had every word; these have some of them. */
  loose: boolean;
  untranscribed: { meeting_id: string; title: string; scheduled_at: string }[];
  /** Manual sections that match. */
  help: HelpHit[];
}

/** What a search can be narrowed to: kinds of rows, and the manual. */
export type SearchFilterKind = SearchKind | 'help';

/** A section of the user manual that matched. */
export interface HelpHit {
  page: string;
  page_title: string;
  heading: string;
  /** Matching words between \u0001 and \u0002. */
  snippet: string;
}

export interface HelpPage {
  stem: string;
  title: string;
  group: string;
}

/** An earlier question in Chat, for follow-ups. */
export interface AskTurn {
  question: string;
  answer: string;
}

/** A numbered passage the model was given. */
export interface AskSource {
  n: number;
  hit: SearchHit | null;
  help: HelpHit | null;
}

export interface AskAnswer {
  /** Cites only passages that exist, as [n]. */
  text: string;
  not_found: boolean;
  sources: AskSource[];
  cited: number[];
  terms: string[];
  model: string;
}

export interface AskPrepared {
  prompt: string;
  terms: string[];
  sources: AskSource[];
}
