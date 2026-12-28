import { ui } from '../i18n'
import { label, status, type Run } from '../model'

export interface Group {
  key: string
  label: string
  count: number
  tokens: number | null
  evidence: Run['evidence']
  page: number
  pages: number
  visible: string[]
}

const threshold = 8
const pageSize = 6

// Collapse siblings only in the projection. The original task, parent IDs,
// details, totals and timeline continue to use the complete session tree.
export function grouped(runs: Run[], selected: string, now: number, cursor: number | null,
  pages: Record<string, number>) {
  const groups = new Map<string, Group>()
  if (runs.length <= threshold + 1) return { runs, groups }

  const children = new Map<string, Run[]>()
  const byKey = new Map(runs.map(run => [run.key, run]))
  const keep = new Set<string>()
  const focus = new Set<string>()
  let branch = byKey.get(selected)
  while (branch && !focus.has(branch.key)) {
    focus.add(branch.key)
    branch = branch.parent ? byKey.get(branch.parent) : undefined
  }
  for (const run of runs) {
    if (run.parent) {
      const list = children.get(run.parent) ?? []
      list.push(run)
      children.set(run.parent, list)
    }

    const state = status(run, now, cursor)
    if (state !== 'running' && state !== 'failed') continue

    // An active or failed descendant must not disappear with its parent.
    let item: Run | undefined = run
    while (item && !keep.has(item.key)) {
      keep.add(item.key)
      item = item.parent ? byKey.get(item.parent) : undefined
    }
  }

  const result = [runs[0]]
  for (const parent of result) {
    const siblings = children.get(parent.key)
    if (!siblings) continue
    if (siblings.length <= threshold) {
      result.push(...siblings)
      continue
    }

    const buckets = new Map<string, Run[]>()
    for (const child of siblings) {
      if (keep.has(child.key)) {
        result.push(child)
        continue
      }
      const key = JSON.stringify([parent.key, child.profile_id, child.source, child.role, child.evidence])
      const bucket = buckets.get(key) ?? []
      bucket.push(child)
      buckets.set(key, bucket)
    }

    for (const [key, bucket] of buckets) {
      // Keep the selection in place on an open page. Pin it separately only
      // when a collapse or page change would otherwise hide the selected path.
      const offset = ((pages[key] || 0) - 1) * pageSize
      const members = bucket.filter((run, i) => {
        if (!focus.has(run.key) || (i >= offset && i < offset + pageSize)) return true
        result.push(run)
        return false
      })
      if (!members.length) continue
      const first = members[0]
      if (members.length === 1) {
        result.push(first)
        continue
      }

      const count = members.length
      const totalPages = Math.ceil(count / pageSize)
      const page = Math.min(pages[key] || 0, totalPages)
      const tokens = members.every(r => r.tokens != null) ? members.reduce((n, r) => n + r.tokens!, 0) : null
      const name = first.role || (first.source === 'agent' ? ui.value.agents : label(first))
      const slice = page ? members.slice((page - 1) * pageSize, page * pageSize) : []
      groups.set(key, {
        key, label: name, evidence: first.evidence, count, tokens, page, pages: totalPages,
        visible: slice.map(member => member.key),
      })
      result.push({ ...first, key }, ...slice)
    }
  }
  return { runs: result, groups }
}
