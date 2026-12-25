/** Typed bridge to the Rust core. Outside the desktop runtime (plain browser
 *  preview) calls resolve to `null` so the UI can say so instead of faking data. */

import { Channel, invoke } from "@tauri-apps/api/core";

export interface SystemInfo {
  chip: string;
  cpuCores: number;
  memoryBytes: number;
  osName: string;
  osVersion: string;
  arch: string;
  appVersion: string;
}

export interface PermissionsView {
  /** They stay switched on after a restart. */
  keep?: boolean;
  stopped: boolean;
  items: { capability: Capability; granted: boolean }[];
}

export interface MemorySummary {
  userVisible: number;
  encrypted: boolean;
  persistent: boolean;
  /** Why the encrypted on-disk store could not open (app then runs on a temporary store). */
  storage_error?: string | null;
}

export interface MemoryView {
  id: number;
  domain: "nexo" | "collective";
  kind: string;
  text: string;
  source: string;
  confidence: number;
  neverShareWith: string[];
  createdAt: number;
}

/** A newer signed release found by the in-app updater. */
export interface UpdateOffer {
  version: string;
  current: string;
  notes: string | null;
  date: string | null;
}

export interface UpdateStatus {
  currentVersion: string;
  latestVersion: string | null;
  updateAvailable: boolean;
  releaseUrl: string;
  websiteUrl: string;
  message: string;
}

export interface ModelEntry {
  id: string;
  name: string;
  isFree: boolean;
  contextLength: number;
}

export interface ProviderStatus {
  provider: string;
  hasKey: boolean;
  keyHint: string | null;
  allowPaid: boolean;
  preferredModel: string | null;
  freeCount: number;
  totalCount: number;
  cooldownCount: number;
  models: ModelEntry[];
}

export interface CompletionResult {
  model: string;
  content: string;
  attempts: number;
}

export interface Skill {
  id: string;
  name: string;
  agent: string;
  triggers: string[];
  steps: string;
  source: string;
  enabled: boolean;
  createdAt: number;
}

export interface SkillProposal {
  id: string;
  name: string;
  agent: string;
  triggers: string[];
  steps: string;
  createdAt: number;
}

export interface SkillsState {
  active: Skill[];
  pending: SkillProposal[];
}

export interface WorkflowStep {
  kind: "app" | "url" | "file" | "folder" | "reveal" | "settings" | "type" | "keys" | "press" | "click" | "double" | "right" | "scroll" | "wait";
  target: string;
}

export interface WorkflowPreset {
  id: string;
  name: string;
  steps: WorkflowStep[];
  createdAt: number;
}

export interface WorkflowStepResult {
  index: number;
  kind: string;
  target: string;
  ok: boolean;
  detail: string;
}

export interface WorkflowReport {
  completed: number;
  total: number;
  stoppedOnError: boolean;
  steps: WorkflowStepResult[];
  /** The step that waits for your OK (only when Nexo works on its own). */
  needsOk?: number | null;
  /** You took the mouse: the remaining steps wait. */
  paused?: boolean;
  after?: AfterLook | null;
}

/** The app as it looks after Nexo's steps. */
export interface AfterLook {
  title: string;
  text: string;
  changed: boolean;
  /** The app names few of its controls: a picture says more. */
  sparse: boolean;
}

/** What Nexo's hands are doing: "working" | "paused" | "stopping" | "stopped" | "idle". */
export interface HandsEvent {
  state: "working" | "paused" | "stopping" | "stopped" | "idle";
  reason: string;
}

/** The shortcut that calls the small window. */
export interface ShortcutView {
  shortcut: string;
  isDefault: boolean;
  works: boolean;
}

export interface DatasetBreakdown {
  styles: number;
  facts: number;
  skills: number;
  memories: number;
  total: number;
  skippedConfidential: number;
}

export interface TrainingExample {
  source: string;
  system: string;
  user: string;
  assistant: string;
}

export interface FineTuneStatus {
  baseModelInstalled: boolean;
  baseModelPath?: string;
  trainerAvailable: boolean;
  trainerPath?: string;
  trainerNote: string;
  datasetReady: boolean;
  datasetPath?: string;
  datasetJsonlPath?: string;
  breakdown: DatasetBreakdown;
  preview: TrainingExample[];
  adapterExists: boolean;
  activeModelLabel?: string;
  adapterSizeBytes: number;
  adapterEnabled: boolean;
  runState: string;
  lastTrainedAt?: number;
  lastError?: string;
  lastLogTail?: string;
}

export type AccentPalette = "classic" | "cyan" | "aurora" | "cobalt" | "violet";

export interface Personalization {
  userName: string;
  /** What the user calls their assistant (default "Nexo"). */
  assistantName: string;
  workspaceTitle: string;
  accent: AccentPalette;
  defaultMode: "world" | "collaborate" | "analyze" | "create" | "automate";
}

export type LicenseTier = "community" | "pro" | "team" | "enterprise";

export interface VerifiedLicenseView {
  keyId: string;
  tier: LicenseTier;
  holder: string;
  organization: string;
  email: string;
  seats: number;
  issuedAt: number;
  expiresAt?: number | null;
  expired: boolean;
  features: string[];
}

export interface AccountProfile {
  organization: string;
  email: string;
}

export interface PlanFeature {
  id: string;
  label: string;
  unlocked: boolean;
}

export interface LicensingStatus {
  installId: string;
  activeTier: LicenseTier;
  sourceLicense: string;
  state: "community" | "active" | "expired" | "invalid";
  license?: VerifiedLicenseView | null;
  account: AccountProfile;
  seats: number;
  features: PlanFeature[];
  verifyError?: string | null;
}

export interface ReleaseCheck {
  id: string;
  label: string;
  passed: boolean;
  detail: string;
}

export interface ReleaseAudit {
  platform: string;
  version: string;
  signingMacosReady: boolean;
  signingWindowsReady: boolean;
  signingAndroidReady: boolean;
  checks: ReleaseCheck[];
}

export interface HardeningStatus {
  dbEncrypted: boolean;
  dbPermissionsPrivate: boolean;
  ipcKvScoped: boolean;
  ssrfGuardActive: boolean;
  cspHardened: boolean;
  helperBounded: boolean;
  storageNote: string;
}

export interface ProactiveAdvice {
  id: string;
  agent: string;
  kind: string;
  title: string;
  body: string;
  createdAt: number;
  seen: boolean;
  /** What Nexo does when you say yes (only for ideas). */
  task?: string;
}

export interface ProactiveState {
  items: ProactiveAdvice[];
  lastChecked?: number;
}

export interface ProactiveCheckResult {
  status: "added" | "none" | "no_context" | "no_brain";
  advice?: ProactiveAdvice;
  state: ProactiveState;
}

export type Capability =
  | "Camera"
  | "Microphone"
  | "Screen"
  | "Applications"
  | "WebsiteContext"
  | "FilesAndFolders"
  | "ComputerAutomation"
  | "BackgroundReasoning"
  | "ProactiveVoice"
  | "AutomaticMemoryLearning"
  | "AutomaticSkillAcquisition"
  | "CloudContextSharing"
  | "RawRecordingRetention";

export interface LocalBrain {
  name: string;
  licence: string;
  sizeBytes: number;
  installed: boolean;
  supported: boolean;
  loaded: boolean;
  contextTokens: number | null;
  /** The embedding model for memory recall by meaning is in this build. */
  embeddings: boolean;
  memoryTier?: string;
  recommendedLocal?: boolean;
  memoryNote?: string;
}

export interface ModelPreset {
  id: string;
  label: string;
}

export interface BrainProvider {
  id: string;
  name: string;
  free: boolean;
  note: string;
  keyUrl: string;
  defaultModel: string;
  model: string;
  presets: ModelPreset[];
  seesPictures: boolean;
  hasKey: boolean;
}

/** Download progress for the on-device model (Windows, Linux, development builds). */
export interface ModelProgress {
  stage: "downloading" | "verifying" | "ready";
  doneBytes: number;
  totalBytes: number;
}

export interface LocalRuntimeView {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
}

export interface LocalRuntimeProbe {
  id: string;
  name: string;
  baseUrl: string;
  online: boolean;
  models: string[];
  error?: string;
}

export interface BrainStatus {
  /** "local", "ollama", "lmstudio", or a provider id. */
  active: string;
  ready: boolean;
  local: LocalBrain;
  localRuntimes?: LocalRuntimeView[];
  providers: BrainProvider[];
  /** If the chosen brain fails, also try other connected cloud providers. */
  fallbackAny: boolean;
  /** The active brain can look at pictures too. */
  pictures: boolean;
  /** OpenRouter cost guard state (`false` blocks paid OpenRouter models). */
  openrouterAllowPaid: boolean;
  /** Show step-by-step reasoning and self-check steps on complex asks. */
  showReasoning: boolean;
  /** M107: quick asks on this computer, complex or picture asks on the cloud brain. */
  autoRoute: boolean;
}

/** Speech recognition on this Mac (services/listen). */
export interface ListenLocale {
  id: string;
  name: string;
  onDevice: boolean;
}
export interface ListenStatus {
  available: boolean;
  reason: string | null;
  /** What you should know about how it listens (Windows uses an online service). */
  note?: string | null;
  /** macOS permission states: authorized, denied, restricted, notDetermined. */
  speech: string;
  microphone: string;
  locales: ListenLocale[];
  preferred: string[];
}
export type ListenEvent =
  | { type: "ready"; locale: string }
  | { type: "level"; value: number }
  | { type: "partial"; text: string }
  | { type: "final"; text: string }
  | { type: "error"; message: string; code: string | null }
  | { type: "end" };

/** What was on screen (services/see): the window the user worked in, read on the Mac. */
/** "Hey Nexo" wake word (M98). */
export interface WakeStatus {
  enabled: boolean;
  locale: string;
  active: boolean;
  available: boolean;
  reason: string | null;
}

/** M102: an app connected through MCP. */
export interface McpTool { name: string; description: string; inputSchema: unknown }
export interface McpServer {
  id: string;
  name: string;
  transport: "stdio" | "http";
  command: string;
  args: string[];
  url: string;
  secretName: string;
  hasSecret: boolean;
  /** "token" or "oauth" (sign in with the browser). */
  auth: string;
  /** OAuth: your own client ID (e.g. Google); its secret goes in the token field. */
  clientId: string;
  signedIn: boolean;
  enabled: boolean;
  tools: McpTool[];
  status: string;
  checkedAt: number;
}

/** M104: briefings and heads-ups. */
export interface BriefingPrefs {
  morning: boolean;
  morningTime: string;
  morningDays: "weekdays" | "daily";
  headsUp: boolean;
  headsUpMinutes: number;
  weekly: boolean;
  weeklyDay: number;
  weeklyTime: string;
  morningLast: string;
  weeklyLast: string;
}

/** M105: private file index and people & projects. */
export interface KnowledgePrefs {
  enabled: boolean;
  folders: string[];
  lastScan: number;
  files: number;
  passages: number;
  status: string;
}
export interface PersonOrProject { kind: "person" | "project"; name: string; note: string; seen: number }

/** M109: one pulse of real work on a faculty (Perception … Learning). */
export interface CognitionPulse { faculty: string; label: string; at: number; stored: boolean }
export interface CognitionState { counts: number[]; recent: CognitionPulse[]; coreMemories: number }
export interface UndoEntry { id: string; at: number; title: string; kind: string; target: string; undone: boolean }

/** M108: phone → computer tasks. */
export interface RemoteDevice { id: string; name: string; pairedAt: number; lastSeen: number }
export interface RemoteStatus {
  enabled: boolean;
  running: boolean;
  addresses: string[];
  port: number;
  devices: RemoteDevice[];
  code: string | null;
  codeSecondsLeft: number;
  note: string;
  /** M115: the relay for when phone and computer are in different places. */
  relay: string;
  relayLink: string;
  relayOn: boolean;
  relayNote: string;
}
export interface RemoteClientInfo { paired: boolean; host: string; computer: string }
export interface RemoteTaskView { id?: string; text?: string; state: string; steps?: string[]; outcome?: string; ask?: string | null }

export interface Seen {
  app: string;
  title: string;
  text: string;
  lines: number;
  truncated: boolean;
  /** Small JPEG for the user to check; never stored. */
  preview: string;
}

/** Text the user handed over: a selection, a document or a web page. */
export interface ContextText {
  label: string;
  text: string;
  truncated: boolean;
  /** Camera only: a small JPEG for the user's eyes; never stored or sent. */
  preview?: string;
}
export interface FoundFile {
  path: string;
  name: string;
  folder: string;
}
/** Voices: on-device Supertonic 3 plus the user's own ElevenLabs / OpenAI key. */
export interface VoiceOption {
  id: string;
  label: string;
}
export interface VoiceEngineStatus {
  available: boolean;
  reason: string | null;
  voices: VoiceOption[];
}
export interface LocalEngineStatus extends VoiceEngineStatus {
  downloaded: boolean;
  downloading: boolean;
  estimatedBytes: number;
}
export interface LocalVoiceProgress {
  stage: string;
  file: string;
  doneBytes: number;
  totalBytes: number;
}
export interface VoiceStatus {
  local: LocalEngineStatus;
  elevenlabs: VoiceEngineStatus;
  openai: VoiceEngineStatus;
}

export type ChatRole = "user" | "assistant";
export interface ChatTurn {
  role: ChatRole;
  content: string;
  /** A picture sent with this message (data URL), for brains that can see. */
  images?: string[];
}
export type ReplyEvent =
  | { kind: "start"; brain: string; remembered: number; note: string | null }
  | { kind: "token"; text: string }
  | { kind: "cut" };

/** A saved conversation (chats.rs). */
export interface SavedChat {
  id: string;
  title: string;
  at: number;
  count: number;
  found?: string;
}

export interface TelegramStatus {
  bot: string;
  who: string;
  linked: boolean;
  news: boolean;
  on: boolean;
  note: string;
  link: string | null;
  code: string | null;
}

export const inDesktop = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface Learned { id: string; text: string; at: number }
export interface RoutineProposal {
  kind: "remind" | "ask";
  repeat: "daily" | "weekdays" | "weekly";
  time: string;
  text: string;
}
export interface StyleProposal {
  agent: "Nexo";
  formality?: "casual" | "balanced" | "formal";
  humour?: "none" | "little" | "lots";
  length?: "shorter" | "normal" | "longer";
  language?: "auto" | "english" | "urdu" | "roman";
}
export interface LearnedSuggestion {
  id: string;
  kind: "routine" | "style";
  title: string;
  detail: string;
  at: number;
  routine?: RoutineProposal;
  style?: StyleProposal;
}

export interface BackgroundSettings { keepRunning: boolean; openAtLogin: boolean }

export type MascotScreenAccess = "off" | "ask" | "read_only";
export type MascotSide = "left" | "right";
export interface MascotPrefs {
  enabled: boolean;
  autoOnMinimize: boolean;
  alwaysOnTop: boolean;
  screenAccess: MascotScreenAccess;
  cameraGaze: boolean;
  proactiveTips: boolean;
  funActivities: boolean;
  soundFx: boolean;
  side: MascotSide;
}

export type TriggerKind = "new_mail" | "folder_watch" | "web_diff" | "before_meeting" | "countdown";
export type TimelineCategory = "trigger" | "routine" | "tool" | "proactive" | "rule" | "sensor";
export type MotionSensitivity = "low" | "medium" | "high";
export type MotionSource = "camera" | "camera_move" | "hand" | "expression" | "device" | "screen";
export interface SensorPrefs {
  cameraMotionEnabled: boolean;
  motionSensitivity: MotionSensitivity;
  motionCooldownSecs: number;
  deviceMotionEnabled: boolean;
  screenAutoReadEnabled: boolean;
  visionDetectEnabled: boolean;
}
export interface MotionEvent {
  id: string;
  at: number;
  source: MotionSource;
  level: number;
  zone: string;
  summary: string;
}
export interface CameraDevice {
  id: string;
  name: string;
  position: string;
  connected: boolean;
}
export interface CameraInventory {
  authorized: boolean;
  status: string;
  platformSupport: string;
  devices: CameraDevice[];
}
export interface BarcodeHit {
  symbology: string;
  payload: string;
}
export interface HeadPose {
  yaw: number;
  pitch: number;
  roll: number;
}
export interface HandDetection {
  side: string;
  gesture: string;
  fingers: number;
  x: number;
  y: number;
  confidence: number;
}
export interface CameraDetection {
  text: string;
  lines: number;
  truncated: boolean;
  faces: number;
  humans: number;
  expression?: string;
  eyes?: string;
  headPose?: HeadPose;
  hands?: HandDetection[];
  barcodes: BarcodeHit[];
  luma: number;
  preview: string;
}
export interface ScreenUiElement {
  role: string;
  label: string;
  value: string;
}
export interface ScreenUiSnapshot {
  app: string;
  title: string;
  elementCount: number;
  elements: ScreenUiElement[];
  summary: string;
  truncated: boolean;
}
export interface SensorState {
  prefs: SensorPrefs;
  events: MotionEvent[];
  cameraGranted: boolean;
  screenGranted: boolean;
  stopped: boolean;
}
export type TimelineStatus = "done" | "running" | "waiting" | "paused" | "blocked";
export interface EventTrigger {
  id: string;
  title: string;
  kind: TriggerKind;
  target: string;
  actionPrompt: string;
  enabled: boolean;
  paused: boolean;
  lastFingerprint?: string;
  lastChecked?: number;
  lastTriggered?: number;
  fireCount: number;
  /** Why the last look did not work. */
  problem?: string;
}
export interface TimelineEvent {
  id: string;
  at: number;
  category: TimelineCategory;
  title: string;
  detail: string;
  status: TimelineStatus;
  trace?: string;
}
export interface TriggersState {
  triggers: EventTrigger[];
  timeline: TimelineEvent[];
  stopped: boolean;
  watcherPaused: boolean;
}

export interface SpaceNote {
  id: string;
  at: number;
  text: string;
  source: string;
}
export interface ProjectSpace {
  id: string;
  name: string;
  description: string;
  notes: SpaceNote[];
  updatedAt: number;
}
export interface StreamObservation {
  id: string;
  at: number;
  title: string;
  note: string;
  source: string;
  edited: boolean;
}
export interface SpacesState {
  spaces: ProjectSpace[];
  activeSpaceId: string | null;
  stream: StreamObservation[];
}

export type ParallelWorkerKind = "read_file" | "list_folder" | "fetch_web";
export interface ParallelStepInput { kind: ParallelWorkerKind; target: string }
export interface ParallelSubTask {
  id: string;
  kind: string;
  target: string;
  status: string;
  summary: string;
  elapsedMs: number;
}
export interface ParallelGoalRun {
  id: string;
  goal: string;
  startedAt: number;
  completedAt?: number;
  status: string;
  consolidated: string;
  tasks: ParallelSubTask[];
}

/** M114: Nexo's own browser and the sign-ins it may fill in there. */
export interface WebState { open: boolean; visible: boolean; url: string; title: string }
export interface SignIn { id: string; label: string; domain: string; username: string }

/** M114: a private calendar link; the address itself never comes back. */
export interface CalendarLink { id: string; name: string; host: string }

/** M113: long goals Nexo works on by itself. */
export interface GoalAsk { id: string; kind: string; target: string; state: "open" | "yes" | "no"; answer: string; at: number }
export interface Goal {
  id: string;
  title: string;
  detail: string;
  state: "active" | "waiting" | "paused" | "done";
  everyMinutes: number;
  nextAt: number;
  until: number | null;
  maxRuns: number;
  runs: number;
  plan: { text: string; done: boolean }[];
  notes: { at: number; text: string }[];
  asks: GoalAsk[];
  result: string;
  why: string;
  /** Belongs to something it watches (an older computer does not say). */
  watcher?: string;
  events?: { at: number; text: string }[];
}
export interface GoalsView { goals: Goal[]; working: string | null; off: boolean }
export type GoalStep = "pause" | "resume" | "now" | "delete";

/** M88: the user's own SMTP account for really sending email. */
export interface MailAccount {
  host: string;
  port: number;
  security: "starttls" | "tls";
  username: string;
  fromAddress: string;
  fromName: string;
  sendDirect: boolean;
  /** Nexo may look into the inbox (M114). */
  readInbox: boolean;
  /** Server for reading; empty follows from `host`. */
  imapHost: string;
}

export interface MailAccountView {
  account: MailAccount | null;
  hasPassword: boolean;
}

export interface SentMail {
  to: string;
  subject: string;
  at: number;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
  if (!inDesktop()) return null;
  return invoke<T>(cmd, args);
}

export interface ToolOutput {
  kind: string;
  target: string;
  title: string;
  content: string;
  truncated: boolean;
}

export interface OutcomeEntry {
  kind: string;
  target: string;
  status: string;
  detail: string;
  at: number;
}

export type AuthorityTier = "auto" | "preauthorized" | "ask" | "never";
export type RuleTargetKind =
  | "all"
  | "read_file"
  | "list_folder"
  | "find_file"
  | "fetch_web"
  | "web_search"
  | "web_find"
  | "browse_web"
  | "file_op"
  | "clipboard"
  | "calendar"
  | "see_screen"
  | "screen_ui"
  | "camera_detect"
  | "send_email"
  | "system_setting"
  | "action"
  | "search_files"
  | "research"
  | "browser"
  | "document"
  | "sheet"
  | "mcp"
  | "undo"
  | "show"
  | "email"
  | "page"
  | "goal"
  | "remind"
  | "watch"
  | "schedule"
  | "reminders"
  | "background";

export interface CustomRule {
  id: string;
  title: string;
  targetKind: RuleTargetKind;
  pattern: string;
  tier: AuthorityTier;
  enabled: boolean;
  createdAt: number;
}

export interface CustomRulesState {
  rules: CustomRule[];
  notes: string;
}

export interface AutoReviewVerdict {
  verdict: "allow" | "ask" | "deny";
  tier: AuthorityTier;
  readOnly: boolean;
  ruleId?: string;
  ruleTitle?: string;
  reason: string;
  /** Payments, deletion, credentials, permission changes or outside messages (M91). */
  highImpact?: boolean;
}

export type AccessProfile = "read_write" | "read_only" | "off" | "custom";

export const ALL_CAPABILITIES: Capability[] = [
  "Camera",
  "Microphone",
  "Screen",
  "Applications",
  "WebsiteContext",
  "FilesAndFolders",
  "ComputerAutomation",
  "BackgroundReasoning",
  "ProactiveVoice",
  "AutomaticMemoryLearning",
  "AutomaticSkillAcquisition",
  "CloudContextSharing",
  "RawRecordingRetention",
];

export const READ_ONLY_CAPABILITIES: Capability[] = [
  "Camera",
  "Microphone",
  "Screen",
  "Applications",
  "WebsiteContext",
  "FilesAndFolders",
];

export function createPreviewPerms(profile: "read_write" | "read_only" | "off"): PermissionsView {
  return {
    stopped: false,
    items: ALL_CAPABILITIES.map((capability) => ({
      capability,
      granted:
        profile === "read_write"
          ? true
          : profile === "read_only"
            ? READ_ONLY_CAPABILITIES.includes(capability)
            : false,
    })),
  };
}

export function applyPreviewCapability(
  perms: PermissionsView | null,
  capability: Capability,
  granted: boolean,
): PermissionsView {
  const base = perms ?? createPreviewPerms("off");
  return {
    stopped: base.stopped,
    keep: base.keep,
    items: ALL_CAPABILITIES.map((c) => {
      if (c === capability) return { capability: c, granted };
      const existing = base.items.find((i) => i.capability === c);
      return { capability: c, granted: existing?.granted ?? false };
    }),
  };
}

export function detectAccessProfile(perms: PermissionsView | null): AccessProfile {
  if (!perms || perms.stopped) return "off";
  const map = new Map(perms.items.map((i) => [i.capability, i.granted]));
  const allGranted = ALL_CAPABILITIES.every((c) => map.get(c) === true);
  if (allGranted) return "read_write";
  const noneGranted = ALL_CAPABILITIES.every((c) => map.get(c) !== true);
  if (noneGranted) return "off";
  const readOnlyExact =
    READ_ONLY_CAPABILITIES.every((c) => map.get(c) === true) &&
    ALL_CAPABILITIES.filter((c) => !READ_ONLY_CAPABILITIES.includes(c)).every((c) => map.get(c) !== true);
  return readOnlyExact ? "read_only" : "custom";
}

export const ipc = {
  systemInfo: () => call<SystemInfo>("system_info"),
  permissions: () => call<PermissionsView>("permissions"),
  setPermission: (capability: Capability, granted: boolean) =>
    call<PermissionsView>("set_permission", { capability, granted }),
  permissionsKeep: (on: boolean) => call<PermissionsView>("permissions_keep", { on }),
  setPermissionProfile: (profile: "read_write" | "read_only" | "off") =>
    call<PermissionsView>("set_permission_profile", { profile }),
  emergencyStop: () => call<PermissionsView>("emergency_stop"),
  resume: () => call<PermissionsView>("resume"),
  memorySummary: () => call<MemorySummary>("memory_summary"),
  memoriesRecent: (limit = 20) => call<MemoryView[]>("memories_recent", { limit }),
  rememberNote: (
    text: string,
    domain: "nexo" | "collective" = "collective",
    kind = "semantic",
    neverShareWith: string[] = [],
  ) => call<MemoryView>("remember_note", { text, domain, kind, neverShareWith }),
  forgetMemory: (id: number) => call<void>("forget_memory", { id }),
  /** Every word of `query` (any part, any case); area "all", "collective", or "nexo". */
  memorySearch: (query: string, area = "all", limit = 500) => call<MemoryView[]>("memory_search", { query, area, limit }),
  /** The user corrects a memory's text. */
  memoryCorrect: (id: number, text: string) => call<MemoryView>("memory_correct", { id, text }),
  /** Writes every memory as readable JSON to Downloads; returns the file's path. */
  memoryExport: () => call<string>("memory_export"),
  /** Whether conversations are remembered (on unless the user turned it off). */
  memoryConsent: () => call<boolean>("memory_consent"),
  memorySetConsent: (on: boolean) => call<boolean>("memory_set_consent", { on }),
  /** Keeps "remember that …" facts, and the exchange itself when allowed. */
  rememberExchange: (userText: string, replies: { agent: "Nexo"; text: string }[]) =>
    call<number>("remember_exchange", { userText, replies }),
  /** Folds old conversation notes into a few short notes, on this Mac. */
  memoryConsolidate: () => call<number>("memory_consolidate"),
  /** Installed apps (Computer Control). */
  computerApps: () => call<string[]>("computer_apps"),
  /** Opens an app, web link, file or folder, or shows a file in Finder; needs Computer automation. */
  computerOpen: (kind: "app" | "url" | "file" | "folder" | "reveal" | "settings", target: string) =>
    call<string>("computer_open", { kind, target }),
  /** Types text, presses keys or clicks a named button in the app the user was using; needs Computer automation. */
  /** M32: Runs a confirmed sequence of up to 8 Computer Control steps. */
  computerWorkflow: (steps: WorkflowStep[], opts: { alone?: boolean; look?: boolean } = {}) =>
    call<WorkflowReport>("computer_workflow", { steps, ...opts }),
  /** M112: Nexo starts or ends working in your apps (mouse pauses, Esc twice stops). */
  handsSession: (on: boolean) => call<void>("hands_session", { on }),
  handsHold: (asking: boolean, resume: boolean) => call<void>("hands_hold", { asking, resume }),
  pointerPrefs: () => call<{ enabled: boolean }>("pointer_prefs"),
  pointerSet: (on: boolean) => call<{ enabled: boolean }>("pointer_set", { on }),
  pointerReady: <T,>() => call<T[]>("pointer_ready"),
  computerWorkflowsList: () => call<WorkflowPreset[]>("computer_workflows_list"),
  computerWorkflowsSave: (name: string, steps: WorkflowStep[]) =>
    call<WorkflowPreset[]>("computer_workflows_save", { name, steps }),
  computerWorkflowsDelete: (id: string) => call<WorkflowPreset[]>("computer_workflows_delete", { id }),
  /** The floating Ambient Assistant window. */
  ambientToggle: () => call<boolean>("ambient_toggle"),
  ambientHide: () => call<void>("ambient_hide"),
  ambientOpenMain: () => call<void>("ambient_open_main"),
  ambientShortcut: (what: "window" | "talk") => call<ShortcutView>("ambient_shortcut", { what }),
  ambientShortcutSet: (shortcut: string, what: "window" | "talk") => call<ShortcutView>("ambient_shortcut_set", { shortcut, what }),
  /** Menu-bar running and Open at login (background reminders). */
  backgroundSettings: () => call<BackgroundSettings>("background_settings"),
  backgroundSet: (p: { keepRunning?: boolean; openAtLogin?: boolean }) => call<BackgroundSettings>("background_set", p),
  /** M41: Local workspace & Nexo personalization stored in encrypted SQLite. */
  personalizationGet: () => call<Personalization>("personalization_get"),
  personalizationSave: (settings: Personalization) => call<Personalization>("personalization_save", { settings }),
  personalizationReset: () => call<Personalization>("personalization_reset"),
  /** M42: Offline Ed25519 commercial licensing and local account profile. */
  licensingStatus: () => call<LicensingStatus>("licensing_status"),
  licensingSaveAccount: (account: AccountProfile) => call<LicensingStatus>("licensing_save_account", { account }),
  licensingActivate: (key: string) => call<LicensingStatus>("licensing_activate", { key }),
  licensingClear: () => call<LicensingStatus>("licensing_clear"),
  licensingExportBundle: () => call<string>("licensing_export_bundle"),
  /** M43: Live runtime security & hardening posture. */
  hardeningStatus: () => call<HardeningStatus>("hardening_status"),
  releaseAudit: () => call<ReleaseAudit>("release_audit"),
  /** M34: On-device proactive advice notes gated by BackgroundReasoning. */
  proactiveList: () => call<ProactiveState>("proactive_list"),
  /** M119: ideas Nexo finds by looking around. */
  ideasState: () => call<{ on: boolean; looking: boolean }>("ideas_state"),
  ideasSet: (on: boolean) => call<{ on: boolean; looking: boolean }>("ideas_set", { on }),
  ideasLook: () => call<number>("ideas_look"),
  ideasTake: (id: string) => call<string>("ideas_take", { id }),
  proactiveCheck: () => call<ProactiveCheckResult>("proactive_check"),
  proactiveDismiss: (id: string) => call<ProactiveState>("proactive_dismiss", { id }),
  proactiveMarkSeen: (id: string) => call<ProactiveState>("proactive_mark_seen", { id }),
  proactiveClear: () => call<ProactiveState>("proactive_clear"),
  /** With "Learn from our conversations" on: the brain on this Mac notes lasting things about the user. */
  learnNote: (text: string) => call<number>("learn_note", { text }),
  learnedList: () => call<Learned[]>("learned_list"),
  learnedSuggestions: () => call<LearnedSuggestion[]>("learned_suggestions"),
  learnedAcceptSuggestion: (id: string) => call<LearnedSuggestion[]>("learned_accept_suggestion", { id }),
  learnedDismissSuggestion: (id: string) => call<LearnedSuggestion[]>("learned_dismiss_suggestion", { id }),
  /** Forgets one item, or everything with no id. */
  learnedForget: (id?: string) => call<Learned[]>("learned_forget", { id: id ?? null }),
  /** M37: Acquired skills and pending skill proposals. */
  skillsState: () => call<SkillsState>("skills_state"),
  skillsCreate: (agent: "Nexo", name: string, triggers: string, steps: string) =>
    call<SkillsState>("skills_create", { agent, name, triggers, steps }),
  skillsApprove: (id: string) => call<SkillsState>("skills_approve", { id }),
  skillsDismiss: (id: string) => call<SkillsState>("skills_dismiss", { id }),
  skillsToggle: (id: string, enabled: boolean) => call<SkillsState>("skills_toggle", { id, enabled }),
  skillsDelete: (id: string) => call<SkillsState>("skills_delete", { id }),
  /** M39: Local dataset curation, GGUF tuning, and LoRA adapter loading. */
  finetuneStatus: () => call<FineTuneStatus>("finetune_status"),
  finetuneBuildDataset: () => call<FineTuneStatus>("finetune_build_dataset"),
  finetuneRun: () => call<FineTuneStatus>("finetune_run"),
  finetuneSetActive: (enabled: boolean) => call<FineTuneStatus>("finetune_set_active", { enabled }),
  finetuneAttachAdapter: (path: string) => call<FineTuneStatus>("finetune_attach_adapter", { path }),
  finetuneClear: () => call<FineTuneStatus>("finetune_clear"),
  kvGet: (key: string) => call<string | null>("kv_get", { key }),
  kvSet: (key: string, value: string) => call<void>("kv_set", { key, value }),
  checkUpdates: () => call<UpdateStatus>("check_updates"),
  /** Signed in-app updater: the newer release, or null when up to date. */
  updateOffer: () => call<UpdateOffer | null>("update_offer"),
  /** Downloads, verifies and installs the offered update, then restarts. */
  updateInstall: () => call<void>("update_install"),
  providerStatus: () => call<ProviderStatus>("provider_status"),
  saveProviderKey: (apiKey: string) => call<ProviderStatus>("save_provider_key", { apiKey }),
  clearProviderKey: () => call<ProviderStatus>("clear_provider_key"),
  setRouterPolicy: (allowPaid: boolean, preferredModel: string | null) =>
    call<ProviderStatus>("set_router_policy", { allowPaid, preferredModel }),
  refreshModels: () => call<ProviderStatus>("refresh_models"),
  testCompletion: (prompt: string) => call<CompletionResult>("test_completion", { prompt }),
  brainStatus: () => call<BrainStatus>("brain_status"),
  brainSetActive: (id: string) => call<BrainStatus>("brain_set_active", { id }),
  brainProbeLocalEngines: () => call<LocalRuntimeProbe[]>("brain_probe_local_engines"),
  brainSetLocalRuntime: (id: string, baseUrl: string, model: string, activate: boolean) =>
    call<BrainStatus>("brain_set_local_runtime", { id, baseUrl, model, activate }),
  brainSetModel: (id: string, model: string) => call<BrainStatus>("brain_set_model", { id, model }),
  brainSaveKey: (id: string, key: string) => call<BrainStatus>("brain_save_key", { id, key }),
  brainClearKey: (id: string) => call<BrainStatus>("brain_clear_key", { id }),
  brainTestProvider: (id: string) => call<string>("brain_test_provider", { id }),
  brainStop: () => call<void>("brain_stop"),
  brainSetFallback: (any: boolean) => call<BrainStatus>("brain_set_fallback", { any }),
  brainSetAutoRoute: (auto: boolean) => call<BrainStatus>("brain_set_auto_route", { auto }),
  /** M107: changes Nexo made that can be put back (newest first). */
  undoList: () => call<UndoEntry[]>("undo_list"),
  /** M109: the six faculties at work, and how much the core holds. */
  cognitionState: () => call<CognitionState>("cognition_state"),
  cognitionPulse: (faculty: string, label: string) => call<null>("cognition_pulse", { faculty, label }),
  /** A link you clicked, in your own browser. */
  openLink: (url: string) => call<void>("open_link", { url }),
  chatsList: (query = "") => call<SavedChat[]>("chats_list", { query }),
  chatsSave: (id: string, title: string, turns: unknown) => call<void>("chats_save", { id, title, turns }),
  chatsOpen: (id: string) => call<unknown>("chats_open", { id }),
  chatsForget: (id: string) => call<SavedChat[]>("chats_forget", { id }),
  telegramStatus: () => call<TelegramStatus>("telegram_status"),
  telegramSetup: (token: string) => call<TelegramStatus>("telegram_setup", { token }),
  telegramChange: (what: "link" | "forget" | "news on" | "news off") => call<TelegramStatus>("telegram_change", { what }),
  remoteStatus: () => call<RemoteStatus>("remote_status"),
  remoteSet: (enabled: boolean) => call<RemoteStatus>("remote_set", { enabled }),
  remotePairStart: () => call<RemoteStatus>("remote_pair_start"),
  remoteForget: (id: string) => call<RemoteStatus>("remote_forget", { id }),
  /** The orb tells the phone how its task is going. */
  remoteReport: (id: string, state: "running" | "waiting" | "done" | "failed", steps: string[], outcome: string, ask?: string) =>
    call<void>("remote_report", { id, state, steps, outcome, ask: ask ?? null }),
  remoteRelay: (address: string, password: string) => call<RemoteStatus>("remote_relay", { address, password }),
  remoteClientPair: (host: string, code: string, deviceName?: string) => call<RemoteClientInfo>("remote_client_pair", { host, code, deviceName: deviceName ?? null }),
  remoteClientInfo: () => call<RemoteClientInfo>("remote_client_info"),
  remoteClientForget: () => call<void>("remote_client_forget"),
  remoteClientSend: (text: string) => call<string>("remote_client_send", { text }),
  remoteClientStatus: (id: string) => call<RemoteTaskView>("remote_client_status", { id }),
  remoteClientAnswer: (id: string, ask: string, ok: boolean) => call<void>("remote_client_answer", { id, ask, ok }),
  remoteClientGoals: () => call<GoalsView>("remote_client_goals"),
  remoteClientGoal: (what: GoalStep | "create", id: string, title = "", detail = "") => call<void>("remote_client_goal", { what, id, title, detail }),
  remoteClientDecide: (goal: string, ask: string, ok: boolean, text: string) => call<void>("remote_client_decide", { goal, ask, ok, text }),
  undoRun: (id: string) => call<string>("undo_run", { id }),
  brainSetReasoning: (enabled: boolean) => call<BrainStatus>("brain_set_reasoning", { enabled }),
  /** Captures the window the user was working in once and reads its text (Screen permission). */
  seeScreen: () => call<Seen>("see_screen"),
  /** M106: the picture from the last look at the screen, for a brain that can see. */
  seeLastPicture: () => call<string | null>("see_last_picture"),
  /** Structured Accessibility / UI Automation screen reader snapshot (Screen permission). */
  seeScreenUi: () => call<ScreenUiSnapshot>("see_screen_ui"),
  /** Perception & Motion sensors state, preferences, and motion timeline events. */
  sensorsState: () => call<SensorState>("sensors_state"),
  sensorsPrefsSet: (prefs: SensorPrefs) => call<SensorState>("sensors_prefs_set", { prefs }),
  sensorsRecordMotion: (source: MotionSource, level: number, zone: string, summary: string) =>
    call<SensorState>("sensors_record_motion", { source, level, zone, summary }),
  sensorsClearEvents: () => call<SensorState>("sensors_clear_events"),
  cameraDevicesList: () => call<CameraInventory>("camera_devices_list"),
  cameraDetect: (deviceId?: string) => call<CameraDetection>("camera_detect", { deviceId }),
  /** The text selected in the app the user was working in (Applications permission). */
  contextSelection: () => call<ContextText>("context_selection"),
  /** A document the user picked; read on the Mac, copy deleted (Files & Folders). */
  contextFile: async (file: File) => {
    if (!inDesktop()) return null;
    const bytes = new Uint8Array(await file.arrayBuffer());
    return invoke<ContextText>("context_file", bytes, { headers: { "x-name": encodeURIComponent(file.name) } });
  },
  contextSearch: (query: string) => call<FoundFile[]>("context_search", { query }),
  contextOpenFound: (path: string) => call<ContextText>("context_open_found", { path }),
  /** One photo when the user asks; its text read on the Mac (Camera). */
  contextCamera: () => call<ContextText>("context_camera"),
  /** One web page the user pasted (Website context). */
  contextWebsite: (url: string) => call<ContextText>("context_website", { url }),
  voiceStatus: () => call<VoiceStatus>("voice_status"),
  /** Downloads the compact (~404 MB) Supertonic 3 ONNX files into app data. */
  voiceSetupLocal: (onEvent: (e: LocalVoiceProgress) => void) => {
    const channel = new Channel<LocalVoiceProgress>();
    channel.onmessage = onEvent;
    return call<VoiceStatus>("voice_setup_local", { onEvent: channel });
  },
  voiceRemoveLocal: () => call<VoiceStatus>("voice_remove_local"),
  /** Downloads and verifies the on-device model, then returns the brain status. */
  brainDownloadLocal: (onEvent: (e: ModelProgress) => void) => {
    const channel = new Channel<ModelProgress>();
    channel.onmessage = onEvent;
    return call<BrainStatus>("brain_download_local", { onEvent: channel });
  },
  /** One sentence as WAV (on-device) or MP3 (cloud) audio from the chosen engine. */
  voiceSay: (engine: string, voice: string, agent: string, text: string, speed: number) =>
    call<ArrayBuffer>("voice_say", { engine, voice, agent, text, speed }),
  voiceElevenlabsVoices: () => call<VoiceOption[]>("voice_elevenlabs_voices"),
  voiceSaveKey: (provider: "elevenlabs" | "openai", key: string) => call<VoiceStatus>("voice_save_key", { provider, key }),
  voiceClearKey: (provider: "elevenlabs") => call<VoiceStatus>("voice_clear_key", { provider }),
  listenStatus: () => call<ListenStatus>("listen_status"),
  /** Listens in `locale` until the phrase ends; events stream to `onEvent`. */
  listenStart: (locale: string, onEvent: (e: ListenEvent) => void) => {
    const channel = new Channel<ListenEvent>();
    channel.onmessage = onEvent;
    return call<void>("listen_start", { locale, onEvent: channel });
  },
  /** The user finished talking; the final text follows. */
  listenStop: () => call<void>("listen_stop"),
  listenCancel: () => call<void>("listen_cancel"),
  /** Streams one reply from Nexo; resolves with the full text. */
  /** `working`: a step in an app while you watch, so the brain thinks briefly. */
  agentReply: (agent: "Nexo", history: ChatTurn[], onEvent: (e: ReplyEvent) => void, working = false) => {
    const channel = new Channel<ReplyEvent>();
    channel.onmessage = onEvent;
    return call<string>("agent_reply", { agent, history, working, onEvent: channel });
  },
  /** M88: email account for sending (password goes to the OS secret store). */
  mailAccountGet: () => call<MailAccountView>("mail_account_get"),
  mailAccountSet: (account: MailAccount, password?: string) =>
    call<MailAccountView>("mail_account_set", { account, password: password ?? null }),
  mailAccountClear: () => call<MailAccountView>("mail_account_clear"),
  mailAccountTest: () => call<string>("mail_account_test"),
  mailSentList: () => call<SentMail[]>("mail_sent_list"),
  toolRun: (kind: string, target: string, confirmed = true) =>
    call<ToolOutput>("tool_run", { kind, target, confirmed }),
  outcomeRecord: (kind: string, target: string, status: string, detail: string) =>
    call<void>("outcome_record", { kind, target, status, detail }),
  outcomeList: () => call<OutcomeEntry[]>("outcome_list"),
  /** M68: Custom Rules & Preflight Auto-Review (4 authority tiers + read-only background guard). */
  rulesState: () => call<CustomRulesState>("rules_state"),
  rulesAdd: (title: string, targetKind: RuleTargetKind, pattern: string, tier: AuthorityTier) =>
    call<CustomRulesState>("rules_add", { title, targetKind, pattern, tier }),
  rulesToggle: (id: string, enabled: boolean) => call<CustomRulesState>("rules_toggle", { id, enabled }),
  rulesSetTier: (id: string, tier: AuthorityTier) => call<CustomRulesState>("rules_set_tier", { id, tier }),
  rulesDelete: (id: string) => call<CustomRulesState>("rules_delete", { id }),
  rulesSetNotes: (notes: string) => call<CustomRulesState>("rules_set_notes", { notes }),
  rulesPreflight: (mode: "interactive" | "background", kind: string, target: string, prompt = "") =>
    call<AutoReviewVerdict>("rules_preflight", { mode, kind, target, prompt }),
  /** M69: Persistent Interactive Nexo Desktop Mascot. */
  mascotPrefsGet: () => call<MascotPrefs>("mascot_prefs_get"),
  mascotPrefsSet: (prefs: MascotPrefs) => call<MascotPrefs>("mascot_prefs_set", { prefs }),
  mascotToggle: () => call<boolean>("mascot_toggle"),
  mascotHide: () => call<void>("mascot_hide"),
  /** Grow the floating orb window for the chat, or shrink it back to just the orb. */
  mascotSetExpanded: (expanded: boolean) => call<void>("mascot_set_expanded", { expanded }),
  /** Signal from the standalone floating orb that its wake/briefing/remote listeners are mounted. */
  mascotReady: () => call<void>("mascot_ready"),
  wakeStatus: () => call<WakeStatus>("wake_status"),
  briefingGet: () => call<BriefingPrefs>("briefing_get"),
  knowledgeGet: () => call<KnowledgePrefs>("knowledge_get"),
  /** Turning it off deletes the index from this computer. */
  knowledgeSet: (enabled: boolean, folders: string[]) => call<KnowledgePrefs>("knowledge_set", { enabled, folders }),
  knowledgeScan: () => call<KnowledgePrefs>("knowledge_scan"),
  peopleProjects: () => call<PersonOrProject[]>("people_projects"),
  peopleProjectsForget: (kind: string, name: string) => call<PersonOrProject[]>("people_projects_forget", { kind, name }),
  briefingSet: (prefs: BriefingPrefs) => call<BriefingPrefs>("briefing_set", { prefs }),
  /** "Brief me now" (morning) or "Summarise my week now" (weekly). */
  briefingNow: (kind: "morning" | "weekly") => call<void>("briefing_now", { kind }),
  mcpServers: () => call<McpServer[]>("mcp_servers"),
  /** `secret`: a new token, "" to remove it, or undefined to keep it. */
  mcpSave: (server: McpServer, secret?: string) => call<McpServer[]>("mcp_save", { server, secret: secret ?? null }),
  mcpRemove: (id: string) => call<McpServer[]>("mcp_remove", { id }),
  mcpRefresh: (id: string) => call<McpServer[]>("mcp_refresh", { id }),
  /** Opens the browser to sign in, then lists the tools. */
  mcpSignIn: (id: string) => call<McpServer[]>("mcp_sign_in", { id }),
  mcpSignOut: (id: string) => call<McpServer[]>("mcp_sign_out", { id }),
  /** Turn "Hey Nexo" on or off; `locale` is the on-device listening language. */
  wakeSet: (enabled: boolean, locale?: string | null) => call<WakeStatus>("wake_set", { enabled, locale: locale ?? null }),
  /** The conversation a wake started is over: listen for "Hey Nexo" again now. */
  wakeResume: () => call<void>("wake_resume"),
  /** M70: Event-Driven Triggers, Background Watcher & Activity View Timeline. */
  triggersState: () => call<TriggersState>("triggers_state"),
  triggersAdd: (title: string, kind: TriggerKind, target: string, actionPrompt: string) =>
    call<TriggersState>("triggers_add", { title, kind, target, actionPrompt }),
  triggersToggle: (id: string, enabled: boolean) => call<TriggersState>("triggers_toggle", { id, enabled }),
  triggersPause: (id: string, paused: boolean) => call<TriggersState>("triggers_pause", { id, paused }),
  triggersDelete: (id: string) => call<TriggersState>("triggers_delete", { id }),
  triggersRunNow: () => call<TriggersState>("triggers_run_now"),
  activityTimelineClear: () => call<TriggersState>("activity_timeline_clear"),
  /** M71: Scoped Project Memory Spaces, Proactive Stream & Bounded Parallel Nexo Tasks. */
  spacesState: () => call<SpacesState>("spaces_state"),
  spacesCreate: (name: string, description: string) => call<SpacesState>("spaces_create", { name, description }),
  spacesSelect: (id: string | null) => call<SpacesState>("spaces_select", { id }),
  spacesAddNote: (spaceId: string, text: string, source?: string) =>
    call<SpacesState>("spaces_add_note", { spaceId, text, source }),
  spacesReset: (spaceId: string) => call<SpacesState>("spaces_reset", { spaceId }),
  spacesDelete: (spaceId: string) => call<SpacesState>("spaces_delete", { spaceId }),
  streamEditNote: (id: string, note: string) => call<SpacesState>("stream_edit_note", { id, note }),
  streamDeleteNote: (id: string) => call<SpacesState>("stream_delete_note", { id }),
  parallelList: () => call<ParallelGoalRun[]>("parallel_list"),
  parallelRun: (goal: string, steps: ParallelStepInput[], saveToSpace: boolean) =>
    call<ParallelGoalRun>("parallel_run", { goal, steps, saveToSpace }),
  /** M113: long goals. */
  goalsState: () => call<GoalsView>("goals_state"),
  goalsCreate: (title: string, detail: string, everyMinutes: number, until: number | null, maxRuns: number) =>
    call<GoalsView>("goals_create", { title, detail, everyMinutes, until, maxRuns }),
  goalsControl: (id: string, what: GoalStep) => call<GoalsView>("goals_control", { id, what }),
  goalsDecide: (goal: string, ask: string, ok: boolean, text: string) => call<GoalsView>("goals_decide", { goal, ask, ok, text }),
  /** M114: Nexo's own browser, saved sign-ins and calendar links. */
  webState: () => call<WebState>("web_state"),
  webControl: (what: "open" | "show" | "hide" | "clear", url?: string) => call<WebState>("web_control", { what, url: url ?? null }),
  vaultList: () => call<SignIn[]>("vault_list"),
  vaultSave: (label: string, domain: string, username: string, secret: string) => call<SignIn[]>("vault_save", { label, domain, username, secret }),
  vaultDelete: (id: string) => call<SignIn[]>("vault_delete", { id }),
  calendarLinks: () => call<CalendarLink[]>("calendar_links"),
  calendarLinkAdd: (name: string, url: string) => call<CalendarLink[]>("calendar_link_add", { name, url }),
  calendarLinkRemove: (id: string) => call<CalendarLink[]>("calendar_link_remove", { id }),
  /** M115: Nexo Home. */
  homeState: () => call<boolean>("home_state"),
  homeSet: (on: boolean) => call<boolean>("home_set", { on }),
};

export const capabilityLabel: Record<Capability, string> = {
  Camera: "Camera",
  Microphone: "Microphone",
  Screen: "Screen",
  Applications: "Applications",
  WebsiteContext: "Website context",
  FilesAndFolders: "Files & Folders",
  ComputerAutomation: "Computer automation",
  BackgroundReasoning: "Background reasoning",
  ProactiveVoice: "Proactive voice",
  AutomaticMemoryLearning: "Memory learning",
  AutomaticSkillAcquisition: "Skill acquisition",
  CloudContextSharing: "Cloud context sharing",
  RawRecordingRetention: "Keep raw recordings",
};

export function formatBytes(n: number): string {
  const gb = n / 1024 ** 3;
  return gb >= 1 ? `${Math.round(gb)} GB` : `${Math.round(n / 1024 ** 2)} MB`;
}
