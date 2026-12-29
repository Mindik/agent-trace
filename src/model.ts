import { computed, type ComputedRef, type InjectionKey } from 'vue'
import { ui, formats } from './i18n'

export interface Turn {
  status: string
  started: number
  ended: number | null
  duration: number | null
}

export interface Project {
  id: string
  name: string
  position: number | null
}

export interface Run {
  key: string
  title: string
  source: 'desktop' | 'cli' | 'exec' | 'agent' | 'unknown'
  profile: string
  profile_id: string
  project?: Project | null
  parent: string | null
  evidence: 'native' | 'id' | 'recorded' | 'probable' | null
  cwd: string
  mode: string
  branch: string | null
  created: number
  updated: number
  model: string | null
  effort: string | null
  role: string | null
  agent_path: string | null
  tokens: number | null
  archived: boolean
  turn: Turn | null
}

export type Status = 'future' | 'running' | 'done' | 'failed' | 'stopped' | 'idle'

export function status(run: Run, now: number, cursor: number | null = null): Status {
  if (cursor !== null && cursor < run.created) return 'future'
  const state = run.turn?.status
  if (cursor !== null && cursor < endTime(run, now)) return 'running'
  if (state === 'inProgress') return isRecent(run, now) ? 'running' : 'idle'
  if (state === 'completed') return 'done'
  if (state === 'failed') return 'failed'
  if (state === 'interrupted') return 'stopped'
  return 'idle'
}

function isRecent(run: Run, now: number) {
  return now - Math.max(run.turn?.started ?? 0, run.updated) < 15 * 60_000
}

export const statusText = computed<Record<Status, string>>(() => ({
  future: ui.value.future, running: ui.value.running, done: ui.value.done,
  failed: ui.value.failed, stopped: ui.value.stopped, idle: ui.value.idle,
}))

export function endTime(run: Run, now: number) {
  if (run.turn?.status === 'inProgress' && isRecent(run, now)) return now
  return Math.max(run.created, run.turn?.ended ?? run.updated)
}

export function label(run: Run): string {
  if (run.source === 'agent') return run.role || run.agent_path?.split('/').pop() || ui.value.agent
  return run.profile
}

export function sourceLabel(run: Run): string {
  switch (run.source) {
    case 'desktop': return 'Codex Desktop / IDE'
    case 'cli': return 'Codex CLI'
    case 'exec': return 'codex exec'
    case 'agent': return run.profile + ' · ' + ui.value.agent
    default: return ''
  }
}

export function directory(path: string) {
  return path.split(/[\\/]/).filter(Boolean).pop() || path || ui.value.noFolder
}

export function fmtTime(at: number, format: Intl.DateTimeFormat, missing = '—') {
  return at > 0 && Number.isFinite(new Date(at).getTime()) ? format.format(at) : missing
}

export function fmtDuration(ms: number) {
  const { dayUnit, hourUnit, minuteUnit, secondUnit } = ui.value
  const seconds = Math.floor(Math.max(0, ms) / 1000)
  const minutes = Math.floor(seconds / 60)
  const hours = Math.floor(minutes / 60)

  if (hours >= 24) return `${Math.floor(hours / 24)} ${dayUnit} ${hours % 24} ${hourUnit}`
  if (hours) return `${hours} ${hourUnit} ${minutes % 60} ${minuteUnit}`
  if (minutes) return `${minutes} ${minuteUnit} ${seconds % 60} ${secondUnit}`
  return `${seconds} ${secondUnit}`
}

export const num = (v: number | null) => v == null ? '—' : formats.value.num.format(v)
export const isWriter = (run: Run) => ['workspace-write', 'full-access'].includes(run.mode)
export const modeText = computed<Record<string, string>>(() => ({
  'read-only': ui.value.readOnly, 'workspace-write': ui.value.write,
  'full-access': ui.value.full, unknown: ui.value.unknownAccess,
}))

export interface Source {
  id: string
  icon: keyof typeof profileIcons
  color: keyof typeof profileColors
  name: string
  directory: string
  state: 'disabled' | 'missing' | 'partial' | 'ready' | 'unavailable'
}

export const profileIcons = {
  'device-desktop': 'iconDesktop', terminal: 'iconTerminal', repo: 'iconRepo',
  briefcase: 'iconWork', person: 'iconPersonal', code: 'iconCode',
} as const
export const profileColors = {
  blue: 'colorBlue', purple: 'colorPurple', pink: 'colorPink', red: 'colorRed',
  orange: 'colorOrange', green: 'colorGreen', teal: 'colorTeal', gray: 'colorGray',
} as const

export type Appearance = Pick<Source, 'name' | 'icon' | 'color'>
export const sourceMap: InjectionKey<ComputedRef<Map<string, Source>>> = Symbol('sources')
export type ProfileChange =
  | ({ kind: 'add'; ticket: string } & Appearance)
  | ({ kind: 'edit'; id: string } & Appearance)
  | { kind: 'enable'; id: string; enabled: boolean }
  | { kind: 'remove'; id: string }

export interface Snapshot {
  sources: Source[]
  runs: Run[]
  revision: number
}

export interface Setting {
  at: number
  ordinal: number
  model: string | null
  effort: string | null
  cwd: string | null
}

export interface Entry {
  id: string
  ordinal: number
  at: number
  kind: 'command' | 'user' | 'assistant'
  phase: string | null
  text: string
  output: string | null
  cwd: string | null
  status: string | null
  exit: number | null
  duration: number | null
}

export interface NodeMetrics {
  context: { used: number; limit: number } | null
  settings: Setting[]
}

export interface Detail extends NodeMetrics {
  events: Entry[]
  more: boolean
  available: boolean
  handoffs: { timestamp: string; from: string; to: string; text: string }[]
}
