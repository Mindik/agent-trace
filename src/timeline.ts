import type { Detail, Entry, NodeMetrics, Setting } from './model'

// A missing turn must break continuity, even if a previous value is known.
export function settingAt(detail: NodeMetrics | undefined, cursor: number | null) {
  const turns = detail?.settings ?? []
  if (cursor === null) return turns.at(-1)
  for (let i = turns.length - 1; i >= 0; --i) {
    if (turns[i].at > 0 && turns[i].at <= cursor) return turns[i]
  }
}

export function changes(turns: Setting[]) {
  return turns.filter((row, i) => {
    const prev = turns[i - 1]
    return !prev || row.model !== prev.model || row.effort !== prev.effort || row.cwd !== prev.cwd
  })
}

type Item =
  | { kind: 'change'; at: number; key: string; turn: Setting; previous?: Setting }
  | { kind: 'handoff'; at: number; key: string; message: Detail['handoffs'][number] }
  | { kind: 'event'; at: number; key: string; entry: Entry }

export function timeline(detail?: Detail): Item[] {
  if (!detail) return []
  const rows: Item[] = detail.events.map(entry => ({
    kind: 'event', at: entry.at, key: 'event-' + entry.ordinal, entry,
  }))
  const seen = new Set<string>()
  for (const message of detail.handoffs) {
    const at = Date.parse(message.timestamp)
    const fingerprint = JSON.stringify([at, message.from, message.to, message.text])
    if (!Number.isFinite(at) || seen.has(fingerprint)) continue
    seen.add(fingerprint)
    rows.push({ kind: 'handoff', at, key: 'handoff-' + seen.size, message })
  }

  const settings = changes(detail.settings)
  for (const [i, turn] of settings.entries()) {
    if (!turn.at || i === 0) continue
    rows.push({ kind: 'change', at: turn.at, key: 'setting-' + turn.ordinal, turn, previous: settings[i - 1] })
  }
  return rows.sort((a, b) => a.at - b.at || Number(b.kind === 'change') - Number(a.kind === 'change'))
}
