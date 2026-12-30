import { invoke } from '@tauri-apps/api/core';
import type {
  ActionItemSent,
  ActionPerson,
  ActionScope,
  AssigneesInput,
  BackupInfo,
  BackupOutcome,
  BundleScope,
  CsvImportSummary,
  CsvKind,
  CsvPreview,
  CsvTarget,
  EmailMapping,
  ExportSummary,
  ImportOptions,
  ImportPlan,
  ImportResult,
  Job,
  JoinMode,
  MacWhisperStatus,
  FluidVoiceRecording,
  FluidVoiceStatus,
  HeldRow,
  SyncReport,
  SyncStatus,
  OllamaModel,
  Provider,
  RecordingStatus,
  SearchFilterKind,
  AskAnswer,
  AskPrepared,
  AskTurn,
  HelpPage,
  SearchResults,
  SearchScope,
  WhisperModel,
  Contact,
  ContactInput,
  Customer,
  CustomerInput,
  Dashboard,
  DecisionInput,
  DecisionView,
  Meeting,
  MeetingInput,
  MeetingSeries,
  Minutes,
  NavCustomer,
  Note,
  ReportView,
  RollCallEntry,
  SendMethod,
  SendRequest,
  SeriesContact,
  SeriesDistribution,
  SeriesInput,
  Settings,
  StakeholderInput,
  TaskInput,
  TaskView,
  MergedItem,
  TeamView,
  Voice,
  Workspace,
} from './types';

// One typed wrapper per Tauri command in src-tauri/src/commands.rs.
// Tauri maps camelCase argument names here to snake_case in Rust.
export const api = {
  navTree: () => invoke<NavCustomer[]>('nav_tree'),

  listCustomers: () => invoke<Customer[]>('list_customers'),
  getCustomer: (id: string) => invoke<Customer>('get_customer', { id }),
  createCustomer: (input: CustomerInput) => invoke<Customer>('create_customer', { input }),
  updateCustomer: (id: string, input: CustomerInput) =>
    invoke<Customer>('update_customer', { id, input }),
  deleteCustomer: (id: string) => invoke<void>('delete_customer', { id }),

  listContacts: (customerId: string) => invoke<Contact[]>('list_contacts', { customerId }),
  /** `customerId` null creates a contact shared with every customer. */
  createContact: (customerId: string | null, input: ContactInput) =>
    invoke<Contact>('create_contact', { customerId, input }),
  shareContact: (id: string) => invoke<Contact>('share_contact', { id }),
  updateContact: (id: string, input: ContactInput) =>
    invoke<Contact>('update_contact', { id, input }),
  deleteContact: (id: string) => invoke<void>('delete_contact', { id }),

  listSeries: (customerId: string) => invoke<MeetingSeries[]>('list_series', { customerId }),
  getSeries: (id: string) => invoke<MeetingSeries>('get_series', { id }),
  createSeries: (customerId: string, input: SeriesInput) =>
    invoke<MeetingSeries>('create_series', { customerId, input }),
  updateSeries: (id: string, input: SeriesInput) =>
    invoke<MeetingSeries>('update_series', { id, input }),
  deleteSeries: (id: string) => invoke<void>('delete_series', { id }),
  /** Turns a one-off meeting into the first meeting of a real series. */
  makeSeries: (id: string, input: SeriesInput) => invoke<MeetingSeries>('make_series', { id, input }),
  listStakeholders: (seriesId: string) =>
    invoke<SeriesContact[]>('list_stakeholders', { seriesId }),
  setStakeholders: (seriesId: string, entries: StakeholderInput[]) =>
    invoke<SeriesContact[]>('set_stakeholders', { seriesId, entries }),
  listDistribution: (seriesId: string) =>
    invoke<SeriesDistribution[]>('list_distribution', { seriesId }),
  setDistribution: (seriesId: string, contactIds: string[]) =>
    invoke<SeriesDistribution[]>('set_distribution', { seriesId, contactIds }),

  listMeetings: (seriesId: string) => invoke<Meeting[]>('list_meetings', { seriesId }),
  getMeeting: (id: string) => invoke<Meeting>('get_meeting', { id }),
  createMeeting: (seriesId: string, input: MeetingInput) =>
    invoke<Meeting>('create_meeting', { seriesId, input }),
  /** A meeting that isn't part of a series. */
  createOneOff: (customerId: string, input: MeetingInput) =>
    invoke<Meeting>('create_one_off', { customerId, input }),
  updateMeeting: (id: string, input: MeetingInput) =>
    invoke<Meeting>('update_meeting', { id, input }),
  deleteMeeting: (id: string) => invoke<void>('delete_meeting', { id }),
  startMeeting: (id: string) => invoke<Meeting>('start_meeting', { id }),
  /** `endedAt` ends it earlier than now: when it went idle. */
  stopMeeting: (id: string, endedAt: string | null = null) => invoke<Meeting>('stop_meeting', { id, endedAt }),
  findTaskByKey: (key: string) =>
    invoke<{ task_id: string; task_key: string; series_id: string; meeting_id: string | null }>('find_task_by_key', { key }),
  listAutoStopped: () => invoke<Meeting[]>('list_auto_stopped'),
  dismissAutoStop: (id: string) => invoke<Meeting>('dismiss_auto_stop', { id }),

  getWorkspace: (meetingId: string) => invoke<Workspace>('get_workspace', { meetingId }),
  /** Merges tasks and notes into a task, which keeps its key; see its History. */
  mergeIntoTask: (meetingId: string, intoId: string, input: { tasks: string[]; notes: string[] }) =>
    invoke<TaskView>('merge_into_task', { meetingId, intoId, input }),
  taskHistory: (taskId: string) => invoke<MergedItem[]>('task_history', { taskId }),
  sendHistoryToTask: (taskId: string, entryId: string) => invoke<TaskView>('send_history_to_task', { taskId, entryId }),
  listTeams: (seriesId: string) => invoke<TeamView[]>('list_teams', { seriesId }),
  createTeam: (seriesId: string, name: string) => invoke<TeamView>('create_team', { seriesId, name }),
  renameTeam: (id: string, name: string) => invoke<TeamView>('rename_team', { id, name }),
  setTeamMembers: (id: string, contactIds: string[]) => invoke<TeamView>('set_team_members', { id, contactIds }),
  deleteTeam: (id: string) => invoke<void>('delete_team', { id }),
  setJoinMode: (meetingId: string, contactId: string, mode: JoinMode) =>
    invoke<RollCallEntry[]>('set_join_mode', { meetingId, contactId, mode }),
  setAttendance: (meetingId: string, contactId: string, present: boolean) =>
    invoke<RollCallEntry[]>('set_attendance', { meetingId, contactId, present }),
  addAttendee: (meetingId: string, contactId: string) =>
    invoke<RollCallEntry[]>('add_attendee', { meetingId, contactId }),

  createTask: (meetingId: string, input: Partial<TaskInput> & { title: string; assignees?: AssigneesInput }) =>
    invoke<TaskView>('create_task', { meetingId, input }),
  updateTask: (id: string, input: TaskInput) => invoke<TaskView>('update_task', { id, input }),
  setTaskAssignees: (id: string, input: AssigneesInput) =>
    invoke<TaskView>('set_task_assignees', { id, input }),
  deleteTask: (id: string) => invoke<void>('delete_task', { id }),
  addTaskUpdate: (taskId: string, meetingId: string, body: string, percentComplete: number | null) =>
    invoke<TaskView>('add_task_update', { taskId, meetingId, body, percentComplete }),
  editTaskUpdate: (id: string, body: string, percentComplete: number | null) =>
    invoke<TaskView>('edit_task_update', { id, body, percentComplete }),
  deleteTaskUpdate: (id: string) => invoke<TaskView>('delete_task_update', { id }),
  addTaskStep: (taskId: string, body: string) => invoke<TaskView>('add_task_step', { taskId, body }),
  editTaskStep: (id: string, body: string) => invoke<TaskView>('edit_task_step', { id, body }),
  setTaskStepDone: (id: string, done: boolean) => invoke<TaskView>('set_task_step_done', { id, done }),
  deleteTaskStep: (id: string) => invoke<TaskView>('delete_task_step', { id }),
  convertTaskStep: (id: string, meetingId: string) =>
    invoke<{ from: TaskView; created: TaskView }>('convert_task_step', { id, meetingId }),

  createNote: (meetingId: string, body: string) => invoke<Note>('create_note', { meetingId, body }),
  updateNote: (id: string, body: string) => invoke<Note>('update_note', { id, body }),
  deleteNote: (id: string) => invoke<void>('delete_note', { id }),

  createDecision: (meetingId: string, input: DecisionInput) =>
    invoke<DecisionView>('create_decision', { meetingId, input }),
  updateDecision: (id: string, input: DecisionInput) =>
    invoke<DecisionView>('update_decision', { id, input }),
  deleteDecision: (id: string) => invoke<void>('delete_decision', { id }),
  setTaskDecisions: (taskId: string, meetingId: string, decisionIds: string[]) =>
    invoke<DecisionView[]>('set_task_decisions', { taskId, meetingId, decisionIds }),

  getDashboard: (seriesId: string) => invoke<Dashboard>('get_dashboard', { seriesId }),
  getMinutes: (meetingId: string) => invoke<Minutes>('get_minutes', { meetingId }),
  setMeetingSummary: (id: string, text: string) => invoke<Meeting>('set_meeting_summary', { id, text }),
  listReports: (meetingId: string) => invoke<ReportView[]>('list_reports', { meetingId }),
  generateReport: (meetingId: string) => invoke<ReportView>('generate_report', { meetingId }),
  openReport: (id: string) => invoke<void>('open_report', { id }),
  revealReport: (id: string) => invoke<void>('reveal_report', { id }),
  sendReport: (id: string, request: SendRequest) => invoke<ReportView>('send_report', { id, request }),
  actionItems: (meetingId: string, scope: ActionScope) => invoke<ActionPerson[]>('action_items', { meetingId, scope }),
  openActionItemsPdf: (meetingId: string, scope: ActionScope) => invoke<void>('open_action_items_pdf', { meetingId, scope }),
  actionItemsHistory: (meetingId: string) => invoke<ActionItemSent[]>('action_items_history', { meetingId }),
  sendActionItems: (
    meetingId: string,
    request: { scope: ActionScope; contact_ids: string[]; note: string; method: SendMethod },
  ) => invoke<{ sent: number; failed: [string, string][] }>('send_action_items', { meetingId, request }),

  getSettings: () => invoke<Settings>('get_settings'),
  saveSettings: (settings: Settings) => invoke<Settings>('save_settings', { settings }),
  setSmtpPassword: (password: string) => invoke<void>('set_smtp_password', { password }),
  hasSmtpPassword: () => invoke<boolean>('has_smtp_password'),

  writeCsvTemplate: (kind: CsvKind, path: string) => invoke<void>('write_csv_template', { kind, path }),
  previewCsv: (kind: CsvKind, target: CsvTarget, path: string) =>
    invoke<CsvPreview>('preview_csv', { kind, target, path }),
  importCsv: (kind: CsvKind, target: CsvTarget, path: string, mappings: Record<string, EmailMapping>) =>
    invoke<CsvImportSummary>('import_csv', { kind, target, path, mappings }),
  exportBundle: (scope: BundleScope, path: string) => invoke<ExportSummary>('export_bundle', { scope, path }),
  previewBundle: (path: string, options: ImportOptions) => invoke<ImportPlan>('preview_bundle', { path, options }),
  importBundle: (path: string, options: ImportOptions) => invoke<ImportResult>('import_bundle', { path, options }),
  listBackups: () => invoke<BackupInfo[]>('list_backups'),
  backupNow: () => invoke<BackupOutcome>('backup_now'),
  restoreBackup: (path: string) => invoke<void>('restore_backup', { path }),

  startRecording: (meetingId: string, acknowledge: boolean) =>
    invoke<RecordingStatus>('start_recording', { meetingId, acknowledge }),
  stopRecording: () => invoke<RecordingStatus>('stop_recording'),
  recordingStatus: () => invoke<RecordingStatus>('recording_status'),
  revealRecording: (meetingId: string) => invoke<void>('reveal_recording', { meetingId }),
  transcribeMeeting: (meetingId: string) => invoke<void>('transcribe_meeting', { meetingId }),
  transcriptionStatus: (meetingId: string) => invoke<Job | null>('transcription_status', { meetingId }),
  cancelTranscription: (meetingId: string) => invoke<void>('cancel_transcription', { meetingId }),
  setTranscript: (id: string, text: string | null) => invoke<Meeting>('set_transcript', { id, text }),
  // Raw bytes from the app; a plain array under the E2E bridge.
  recordingClip: (meetingId: string, start: number, seconds: number) =>
    invoke<ArrayBuffer | number[]>('recording_clip', { meetingId, start, seconds }).then((b) => new Uint8Array(b)),
  transcriptVoices: (text: string) => invoke<Voice[]>('transcript_voices', { text }),
  renameSpeakers: (id: string, renames: { from: string; to: string }[]) =>
    invoke<Meeting>('rename_speakers', { id, renames }),
  listWhisperModels: () => invoke<WhisperModel[]>('list_whisper_models'),
  downloadWhisperModel: (id: string) => invoke<void>('download_whisper_model', { id }),
  cancelModelDownload: (id: string) => invoke<void>('cancel_model_download', { id }),
  summaryPrompt: (meetingId: string) => invoke<string>('summary_prompt', { meetingId }),
  summarizeMeeting: (meetingId: string, provider: Provider) =>
    invoke<Meeting>('summarize_meeting', { meetingId, provider }),
  setAiKey: (provider: Provider, key: string) => invoke<void>('set_ai_key', { provider, key }),
  aiKeyStatus: () => invoke<Record<Provider, boolean>>('ai_key_status'),
  macWhisperStatus: () => invoke<MacWhisperStatus>('macwhisper_status'),
  fluidVoiceStatus: () => invoke<FluidVoiceStatus>('fluidvoice_status'),
  fluidVoiceRecordings: (meetingId: string) => invoke<FluidVoiceRecording[]>('fluidvoice_recordings', { meetingId }),
  importFluidVoice: (meetingId: string, recording: FluidVoiceRecording) =>
    invoke<Meeting>('import_fluidvoice', { meetingId, recording }),
  ollamaModels: (url: string) => invoke<OllamaModel[]>('ollama_models', { url }),
  recordingHere: (meetingId: string) => invoke<boolean>('recording_here', { meetingId }),
  search: (query: string, scope: SearchScope, kinds: SearchFilterKind[] = []) => invoke<SearchResults>('search', { query, scope, kinds }),
  ask: (question: string, scope: SearchScope, provider: Provider, history: AskTurn[], terms: string[] | null = null) =>
    invoke<AskAnswer>('ask', { question, scope, provider, history, terms }),
  askPreview: (question: string, scope: SearchScope, provider: Provider, history: AskTurn[]) =>
    invoke<AskPrepared>('ask_preview', { question, scope, provider, history }),
  helpPages: () => invoke<HelpPage[]>('help_pages'),
  helpPage: (stem: string) => invoke<string>('help_page', { stem }),
  openLink: (url: string) => invoke<void>('open_link', { url }),
  syncStatus: () => invoke<SyncStatus>('sync_status'),
  syncSetUp: (server: string, code: string) => invoke<string>('sync_set_up', { server, code }),
  syncJoin: (server: string, code: string, phrase: string) => invoke<void>('sync_join', { server, code, phrase }),
  syncNow: () => invoke<SyncReport | null>('sync_now'),
  syncNudge: () => invoke<void>('sync_nudge'),
  syncPhrase: () => invoke<string>('sync_phrase'),
  syncTurnOff: () => invoke<void>('sync_turn_off'),
  syncHeld: () => invoke<HeldRow[]>('sync_held'),
  syncDiscardHeld: (table: string, rowId: string) => invoke<void>('sync_discard_held', { table, rowId }),
  generateSampleData: () => invoke<{ customers: number; meetings: number; tasks: number }>('generate_sample_data'),
};
