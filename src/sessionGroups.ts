import type { Task } from './metrics'
import { status, type Run } from './model'

export const pageSize = 60

export interface ListTask {
  task: Task
  active: boolean
}

export interface Section {
  key: string
  title: string
  active: number
  total: number
  rows: ListTask[]
  inactive: ListTask[]
}

export function projectKey(root: Run) {
  return root.project ? root.profile_id + ':' + root.project.id : ''
}

// The monitor orders tasks by the most recent event in the entire tree.
// Always classify the live tree, even if the current graph is replaying its history.
export function listTasks(tasks: Task[], current: Task, now: number) {
  const rows: ListTask[] = []
  for (const task of tasks) {
    if (task.root.archived && task !== current) continue
    const active = !task.root.archived && task.members.some(run => !run.archived && status(run, now) === 'running')
    rows.push({ task, active })
  }
  return rows
}

export function recent(rows: ListTask[], selected: Task, limit = pageSize) {
  return rows.filter(({ task }, index) => index < limit || task === selected)
}

function byName(names: Intl.Collator) {
  return (a: ListTask, b: ListTask) => names.compare(a.task.root.title, b.task.root.title)
    || a.task.root.key.localeCompare(b.task.root.key)
}

export function activitySections(rows: ListTask[], current: Task, names: Intl.Collator,
  labels: { active: string; inactive: string }): Section[] {
  const active = rows.filter(r => r.active).sort(byName(names))
  const inactive = rows.filter(r => !r.active)
  return [
    { key: 'active', title: labels.active, active: active.length, total: active.length, rows: active, inactive: [] },
    { key: 'inactive', title: labels.inactive, active: 0, total: inactive.length, rows: recent(inactive, current), inactive: [] },
  ].filter(section => section.total)
}

function order(keys: Set<string>) {
  const positions = new Map(Array.from(keys, (key, index) => [key, index]))
  return (key: string) => positions.get(key) ?? positions.size
}

export function projectSections(rows: ListTask[], names: Intl.Collator, noProject: string,
  pinnedProjects: Set<string>, pinnedTasks: Set<string>): Section[] {
  const groups = new Map<string, ListTask[]>()
  for (const row of rows) {
    const key = projectKey(row.task.root)
    const group = groups.get(key)
    if (group) group.push(row)
    else groups.set(key, [row])
  }

  const titleCounts = new Map<string, number>()
  for (const [first] of groups.values()) {
    const name = first.task.root.project?.name ?? noProject
    titleCounts.set(name, (titleCounts.get(name) ?? 0) + 1)
  }

  const projectRank = order(pinnedProjects)
  const taskRank = order(pinnedTasks)
  const compare = byName(names)
  const sections = Array.from(groups, ([key, group]) => {
    const { root } = group[0].task
    const name = root.project?.name ?? noProject
    const title = root.project && titleCounts.get(name)! > 1 ? name + ' · ' + root.profile : name
    const pinned: ListTask[] = []
    const live: ListTask[] = []
    const inactive: ListTask[] = []
    let active = 0

    for (const row of group) {
      if (row.active) active++
      if (pinnedTasks.has(row.task.root.key)) pinned.push(row)
      else if (row.active) live.push(row)
      else inactive.push(row)
    }
    pinned.sort((a, b) => taskRank(a.task.root.key) - taskRank(b.task.root.key))
    return {
      key, title, active, total: group.length, position: root.project?.position ?? Number.MAX_SAFE_INTEGER,
      rows: [...pinned, ...live.sort(compare)], inactive,
    }
  })

  // Number remaining collisions by stable ID, independently of activity and pins.
  const labels = new Map<string, Section[]>()
  for (const section of sections) {
    const matches = labels.get(section.title)
    if (matches) matches.push(section)
    else labels.set(section.title, [section])
  }
  for (const matches of labels.values()) {
    if (matches.length < 2) continue
    matches.sort((a, b) => a.key.localeCompare(b.key))
    matches.forEach((section, index) => { section.title += ' · ' + (index + 1) })
  }

  // Changes in activity never move a project. A folder name is not an identity.
  return sections.sort((a, b) => Number(!a.key) - Number(!b.key)
    || projectRank(a.key) - projectRank(b.key) || a.position - b.position
    || names.compare(a.title, b.title) || a.key.localeCompare(b.key))
}
