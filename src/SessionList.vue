<script setup lang="ts">
import { ui, formats } from './i18n'
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import Icon from './Icon.vue'
import SourceIcon from './SourceIcon.vue'
import StateDot from './StateDot.vue'
import SessionDrawer from './SessionDrawer.vue'
import { drawerKeys } from './drawerPreferences'
import type { Task } from './metrics'
import { activitySections, listTasks, pageSize, projectKey, projectSections, recent, type ListTask, type Section } from './sessionGroups'
import { fmtTime, label, status, type Run } from './model'

const props = defineProps<{
  tasks: Task[]
  task: Task
  demo: boolean
  selected: string
  now: number
  cursor: number | null
}>()
const emit = defineEmits<{ select: [key: string]; history: [] }>()
const open = defineModel<Set<string>>('open', { required: true })
const sidebar = ref<HTMLElement>()
const today = computed(() => new Date(props.now).toDateString())

function short(at: number) {
  return fmtTime(at, new Date(at).toDateString() === today.value ? formats.value.clock : formats.value.day)
}

// Move just the sidebar on explicit selection, never on a background poll.
function revealSelection() {
  const list = sidebar.value
  const row = list?.querySelector('[aria-current=true]')
  if (!list || !row) return

  const bounds = list.getBoundingClientRect()
  const rect = row.getBoundingClientRect()
  if (rect.top < bounds.top) list.scrollTop += rect.top - bounds.top
  else if (rect.bottom > bounds.bottom) list.scrollTop += rect.bottom - bounds.bottom
}
onMounted(revealSelection)
watch(() => props.selected, revealSelection, { flush: 'post' })

function flip(keys: Set<string>, key: string) {
  if (keys.has(key)) keys.delete(key)
  else keys.add(key)
}

const preferences = props.demo ? sessionStorage : localStorage
const grouping = preferences.getItem('taskGrouping')
const projects = ref(grouping == null ? !props.demo && props.tasks.some(t => t.root.project) : grouping === 'projects')
const pinnedProjects = drawerKeys('pinnedProjects', props.demo)
const pinnedTasks = drawerKeys('pinnedTasks', props.demo)
const showingInactive = drawerKeys('inactiveProjects', props.demo)
const limits = ref(new Map<string, number>())
const tasks = computed(() => listTasks(props.tasks, props.task, props.now))
const openedProjects = drawerKeys('openProjects', props.demo, tasks.value
  .filter(row => row.active || row.task === props.task).map(row => projectKey(row.task.root)))
const selectedProject = computed(() => projectKey(props.task.root))

const sections = computed(() => projects.value
  ? projectSections(tasks.value, formats.value.names, ui.value.noProject, pinnedProjects.value, pinnedTasks.value)
  : activitySections(tasks.value, props.task, formats.value.names, ui.value))

watch(projects, enabled => {
  preferences.setItem('taskGrouping', enabled ? 'projects' : 'activity')
  revealSelection()
}, { flush: 'post' })

function parts(group: Section) {
  if (!projects.value) return [{ older: false, compact: false, rows: group.rows }]

  // Collapsing a project or its inactive section keeps just the selected path.
  // Restoring it should also restore the branches that the user had expanded.
  const selected = (row: ListTask) => row.task === props.task
  if (!openedProjects.value.has(group.key)) {
    const current = group.rows.find(selected) ?? group.inactive.find(selected)
    return [{ older: false, compact: true, rows: current ? [current] : [] }]
  }
  const blocks = [{ older: false, compact: false, rows: group.rows }]
  if (group.inactive.length) {
    const compact = !showingInactive.value.has(group.key)
    const rows = compact ? group.inactive.filter(selected) : recent(group.inactive, props.task, limits.value.get(group.key))
    blocks.push({ older: true, compact, rows })
  }
  return blocks
}

function countTitle(group: Section) {
  return ui.value.active + ' · ' + group.active + ' ' + ui.value.of + ' ' + group.total
}

function pinLabel(pinned: boolean, name: string, project = false) {
  const { pinProject, unpinProject, pinTask, unpinTask } = ui.value
  const label = project ? (pinned ? unpinProject : pinProject) : (pinned ? unpinTask : pinTask)
  return label + ' ' + name
}

const children = computed(() => {
  const index = new Map<string, Run[]>()
  for (const { root, members } of props.tasks) {
    for (const run of members) {
      if (run === root || !run.parent) continue
      const siblings = index.get(run.parent)
      if (siblings) siblings.push(run)
      else index.set(run.parent, [run])
    }
  }
  return index
})

// A closed branch shows exactly the path to the selection. This projection
// never changes which branches the user explicitly opened.
const path = computed(() => {
  const byKey = new Map(props.task.members.map(run => [run.key, run]))
  const next = new Map<string, Run>()
  let run = byKey.get(props.selected)
  while (run?.parent && !next.has(run.parent)) {
    next.set(run.parent, run)
    run = byKey.get(run.parent)
  }
  return next
})

function toggle(key: string, compact: boolean, group: Section) {
  const next = new Set(open.value)
  if (compact) {
    openedProjects.value.add(group.key)
    if (group.inactive.some(row => row.task === props.task)) showingInactive.value.add(group.key)
    next.add(key)
  } else if (next.has(key)) {
    const stack = [key]
    while (stack.length) {
      const current = stack.pop()!
      next.delete(current)
      for (const child of children.value.get(current) ?? []) stack.push(child.key)
    }
  } else {
    next.add(key)
  }
  open.value = next
  if (!next.has(key) && path.value.has(key)) void nextTick(revealSelection)
}

function outline(root: Run, compact: boolean) {
  const stack = [{ run: root, depth: 0 }]
  const rows = []
  while (stack.length) {
    const { run, depth } = stack.pop()!
    const list = children.value.get(run.key)
    const expanded = !!list && !compact && open.value.has(run.key)
    const name = depth ? label(run) + (run.evidence === 'probable' ? ' ?' : '') : run.title
    rows.push({ run, name, depth, branch: !!list, expanded })

    if (list && expanded) {
      for (let i = list.length - 1; i >= 0; i--) stack.push({ run: list[i], depth: depth + 1 })
    } else {
      const child = path.value.get(run.key)
      if (child) stack.push({ run: child, depth: depth + 1 })
    }
  }
  return rows
}
</script>

<template>
  <SessionDrawer :projects="projects">
    <div class="switcher">
      <div class="group" role="group" :aria-label="ui.groupTasks">
        <button :class="{ on: projects }" :aria-pressed="projects" @click="projects = true">
          <Icon name="file-directory" />{{ ui.projects }}
        </button>
        <button :class="{ on: !projects }" :aria-pressed="!projects" @click="projects = false">
          <Icon name="pulse" />{{ ui.activity }}
        </button>
      </div>
    </div>

    <aside id="session-list" ref="sidebar" :aria-label="ui.tasks">
      <div v-for="(group, index) in sections" :key="group.key" role="group" :aria-label="group.title"
        :class="projects ? 'project' : 'sessions'">
        <div v-if="projects" class="project-header" :class="{ current: group.key === selectedProject }">
          <button class="project-toggle" :aria-label="group.title" :aria-describedby="'project-count-' + index" :title="group.title"
            :aria-expanded="openedProjects.has(group.key)" @click="flip(openedProjects, group.key)">
            <Icon :name="openedProjects.has(group.key) ? 'chevron-down' : 'chevron-right'" />
            <Icon :name="!group.key ? 'inbox' : openedProjects.has(group.key) ? 'file-directory-fill' : 'file-directory'" class="folder" />
            <span class="project-name">{{ group.title }}</span>
            <span :id="'project-count-' + index" class="project-count" :class="{ live: group.active }"
              :title="countTitle(group)" :aria-label="countTitle(group)">
              <template v-if="group.active"><i /><b>{{ group.active }}</b><span>/</span></template>{{ group.total }}
            </span>
          </button>
          <button v-if="group.key" class="pin" :aria-pressed="pinnedProjects.has(group.key)"
            :title="pinLabel(pinnedProjects.has(group.key), group.title, true)" @click="flip(pinnedProjects, group.key)">
            <Icon name="pin" />
          </button>
        </div>
        <h3 v-else>{{ group.title }} <span class="badge muted">
          <template v-if="group.rows.length < group.total">{{ group.rows.length }} {{ ui.of }} </template>{{ group.total }}
        </span></h3>

        <div :class="{ nested: projects }">
          <template v-for="part in parts(group)" :key="Number(part.older)">
            <button v-if="part.older" class="older" :aria-expanded="!part.compact" @click="flip(showingInactive, group.key)">
              <Icon :name="part.compact ? 'chevron-right' : 'chevron-down'" />
              {{ ui.inactive }} <span>{{ group.inactive.length }}</span>
            </button>
            <template v-for="{ task: item, active } in part.rows" :key="item.root.key">
              <div v-for="{ run, depth, name, branch, expanded } in outline(item.root, part.compact)" :key="run.key"
                class="session" :class="{ fork: depth, chosen: selected === run.key }" :data-key="run.key"
                :style="{ '--depth': Math.min(depth, 5) }">
                <button v-if="branch" class="disclosure" :aria-expanded="expanded"
                  :aria-label="(expanded ? ui.collapse + ' ' : ui.expand + ' ') + name"
                  @click="toggle(run.key, part.compact, group)">
                  <Icon :name="expanded ? 'chevron-down' : 'chevron-right'" />
                </button>
                <button class="tree" :aria-current="selected === run.key ? 'true' : undefined"
                  :title="run.profile + ' · ' + run.title + ' · ' + (depth && run.agent_path || run.cwd)" @click="emit('select', run.key)">
                  <SourceIcon :run="run" />
                  <span class="short">{{ name }}</span>
                  <span class="end">
                    <StateDot v-if="depth" :state="status(run, now, item.root === task.root ? cursor : null)" />
                    <StateDot v-else-if="active" state="running" />
                    <time v-else>{{ short(item.updated) }}</time>
                  </span>
                </button>
                <button v-if="!depth && projects" class="pin" :aria-pressed="pinnedTasks.has(run.key)"
                  :title="pinLabel(pinnedTasks.has(run.key), name)" @click="flip(pinnedTasks, run.key)">
                  <Icon name="pin" />
                </button>
              </div>
            </template>
            <button v-if="part.older && !part.compact && part.rows.length < group.inactive.length"
              class="older blue" @click="limits.set(group.key, (limits.get(group.key) ?? pageSize) + pageSize)">
              {{ ui.moreTasks }}
            </button>
          </template>
        </div>
      </div>
      <button class="tree blue history" @click="emit('history')"><Icon name="history" />{{ ui.allHistory }}</button>
    </aside>
  </SessionDrawer>
</template>

<style scoped>
aside { flex: 1; min-height: 0; min-width: 0; overflow: auto; padding: 0 10px 20px; scrollbar-width: thin }
.switcher { padding: 16px 14px 13px }
.switcher .group { display: flex }
.switcher button { flex: 1; min-width: 0; padding-inline: 5px }
.switcher button.on { font-weight: 600 }

.sessions + .sessions { margin-top: 15px; padding-top: 15px; border-top: 1px solid var(--line) }
h3 { display: flex; align-items: center; gap: 7px; padding: 0 8px 7px; font-size: 13px }
.badge { padding: 0 6px; font-size: 11px }
.session { display: flex; align-items: center; border-radius: 6px; margin-left: calc(var(--depth) * 15px) }
.session:hover { background: var(--sub) }
.chosen, .chosen:hover { background: var(--soft); color: var(--blue); font-weight: 560 }
.chosen .disclosure .v { color: var(--blue) }
.fork { position: relative }
.fork::before {
  content: ''; position: absolute; left: -1px; top: 0; width: 7px; height: 16px;
  border: solid var(--border); border-width: 0 0 1px 1px; border-radius: 0 0 0 5px;
}
.disclosure { padding: 0; width: 30px; height: 30px; flex: none }
.disclosure:hover { background: color-mix(in srgb, var(--muted) 15%, transparent) }
.tree { height: 32px; padding: 0 8px 0 7px; gap: 7px }
.session .tree { flex: 1; background: transparent }
.disclosure + .tree { padding-left: 0 }
.end { display: inline-flex; flex: none }
.history { margin-top: 8px; height: auto; border-top: 1px solid var(--line); border-radius: 0; padding-block: 14px }

.project { padding: 7px 0 }
.project + .project { border-top: 1px solid var(--line) }
.project-header, .project-count { display: flex; align-items: center }
.project-toggle { flex: 1; gap: 8px; justify-content: start; padding: 4px 5px; height: 33px; font-size: 13.5px; font-weight: 600 }
.project-name { white-space: nowrap; overflow: hidden; text-overflow: ellipsis }
.project-toggle > .v:first-child, .nested .disclosure .v, .older .v { width: 13px; height: 13px }
.current .folder { color: var(--blue) }
.project-count {
  margin-left: auto; flex: none; color: var(--muted); font-weight: 450; line-height: 20px;
  padding: 0 5px; gap: 4px; font-size: 11.5px;
}
.project-count.live { background: var(--bg); border-radius: 8px }
.project-count b { color: var(--blue) }
.project-count i { background: var(--blue); height: 6px; width: 6px; border-radius: 100% }
.project-count span { opacity: .7 }
.pin { padding: 0; width: 25px; height: 25px; flex-shrink: 0; margin-right: 1px }
.pin .v { width: 14px; height: 14px }
.chosen .pin .v, .pin:hover .v { color: var(--blue) }
@media (hover: hover) {
  .project-header:not(:hover) .pin[aria-pressed=false]:not(:focus-visible),
  .session:not(:hover) .pin[aria-pressed=false]:not(:focus-visible) { opacity: 0 }
}

.nested { position: relative; padding-left: 17px }
.nested:not(:empty) { padding-block: 3px 4px }
.nested::before { content: ''; position: absolute; inset: 3px auto 6px 11px; width: 1px; background: var(--line) }
.nested .session > .tree:first-child { padding-left: 22px }
.nested .fork > .tree:first-child { padding-left: 12px }
.nested .fork { padding-right: 26px }
.nested .disclosure { width: 22px; height: 26px }
.nested .tree { height: 33px; padding-right: 6px }
.older { height: 31px; padding: 0 6px 0 4px; gap: 6px; font-size: 12px; margin-top: 3px }
.older:not(.blue) { color: var(--muted) }
.older span { font-size: 11px; padding: 0 6px; border-radius: 12px; background: var(--sub) }
@container (max-width: 280px) {
  .switcher { padding: 12px 9px 10px }
  .switcher button { padding: 0 3px; font-size: 12px }
  .switcher .v, .nested::before { display: none }
  aside { padding-inline: 6px }
  .project-toggle { font-size: 13px; gap: 5px }
  .nested { padding-left: 8px }
  .nested .tree { font-size: 12.5px }
  .project-count { font-size: 11px; padding-inline: 4px }
  .pin { width: 21px }
  .nested .fork { padding-right: 16px }
}
</style>
