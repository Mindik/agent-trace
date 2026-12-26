import { isWriter, status, type Run } from './model'

function recent(run: Run) {
  return Math.max(run.created, run.updated, run.turn?.started ?? 0, run.turn?.ended ?? 0)
}

function byDirectory(runs: Run[]) {
  const groups = new Map<string, Run[]>()
  for (const run of runs) {
    const group = groups.get(run.cwd)
    if (group) group.push(run)
    else groups.set(run.cwd, [run])
  }

  return [...groups.values()].map(group => group.sort((a, b) => recent(b) - recent(a)))
}

export function tokenCount(runs: Run[]) {
  let total: number | null = null
  let missing = 0

  for (const run of runs) {
    if (run.tokens == null) missing++
    else total = (total ?? 0) + run.tokens
  }

  return { total, missing }
}

export type Task = ReturnType<typeof historyRows>[number]

export function historyRows(runs: Run[]) {
  const keys = new Set(runs.map(run => run.key))
  const roots: Run[] = []
  const children = new Map<string, Run[]>()
  for (const run of runs) {
    if (!run.parent || !keys.has(run.parent)) {
      roots.push(run)
      continue
    }

    const siblings = children.get(run.parent)
    if (siblings) siblings.push(run)
    else children.set(run.parent, [run])
  }

  for (const siblings of children.values()) siblings.sort((a, b) => a.created - b.created || a.key.localeCompare(b.key))

  return roots.map(root => {
    const members = [root]
    let updated = recent(root)

    // Walk every depth without recursion. Each imported run has at most one parent.
    for (const run of members) {
      updated = Math.max(updated, recent(run))
      const next = children.get(run.key)
      if (next) members.push(...next)
    }

    return {
      root, members, updated, count: members.length, tokens: tokenCount(members),
      probable: members.some(run => run.evidence === 'probable'),
    }
  })
}

export function workspaceRows(runs: Run[], now: number) {
  return byDirectory(runs.filter(run => run.cwd)).map(group => {
    const active = group.filter(run => !run.archived && status(run, now) === 'running')
    const writers = active.filter(isWriter)
    const primary = writers[0] ?? active[0] ?? group[0]!
    const modes = new Set((active.length ? active : [primary]).map(run => run.mode))

    return { primary, group, modes, active, writers: writers.length }
  }).sort((a, b) => Number(b.writers > 1) - Number(a.writers > 1)
    || Number(b.active.length > 0) - Number(a.active.length > 0)
    || recent(b.primary) - recent(a.primary))
}

export function midnight(ms: number) {
  return new Date(ms).setHours(0, 0, 0, 0)
}

function medianDuration(runs: Run[]) {
  const times = runs.flatMap(run => {
    const ms = run.turn?.duration
    return ms != null && ms >= 0 && run.turn?.status !== 'inProgress' ? [ms] : []
  }).sort((a, b) => a - b)

  if (!times.length) return null
  const i = Math.floor(times.length / 2)
  return times.length % 2 ? times[i]! : (times[i - 1]! + times[i]!) / 2
}

export function statistics(runs: Run[], today: number, days: number) {
  // Build local calendar days. Clock changes make some days longer or shorter than 24h.
  const buckets = new Map<number, Run[]>()
  for (let offset = days - 1; offset >= 0; offset--) {
    const date = new Date(today)
    buckets.set(date.setDate(date.getDate() - offset), [])
  }

  for (const run of runs) buckets.get(midnight(run.created))?.push(run)
  const sessions = [...buckets.values()].flat()
  const profiles = [...new Set(sessions.map(run => run.profile))].sort((a, b) =>
    Number(b === 'Desktop') - Number(a === 'Desktop') || a.localeCompare(b))

  const chart = [...buckets].map(([day, group]) => ({
    day,
    tokens: tokenCount(group),
    values: profiles.map(profile => tokenCount(group.filter(run => run.profile === profile))),
  }))

  const projects = byDirectory(sessions).map(group => ({
    latest: group[0]!, tokens: tokenCount(group),
  })).sort((a, b) => (b.tokens.total ?? -1) - (a.tokens.total ?? -1))

  return {
    profiles, chart, projects,
    tokens: tokenCount(sessions),
    count: sessions.length,
    children: sessions.filter(run => run.parent).length,
    median: medianDuration(sessions),
    peak: Math.max(1, ...chart.map(day => day.tokens.total ?? 0)),
  }
}
