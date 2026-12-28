<script setup lang="ts">
import { ui, formats } from './i18n'
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import Icon from './Icon.vue'
import SourceIcon from './SourceIcon.vue'
import StateDot from './StateDot.vue'
import type { Task } from './metrics'
import { fmtTime, label, status, type Run } from './model'

const props = defineProps<{
  tasks: Task[]
  task: Task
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

// Activity is live even while replaying a task. Keep the existing newest-first
// order for inactive tasks, and apply the history limit only after splitting.
const sections = computed(() => {
  const active: Task[] = []
  const inactive: Task[] = []
  let total = 0
  for (const task of props.tasks) {
    if (task.root.archived && task !== props.task) continue
    if (!task.root.archived && task.members.some(run => !run.archived && status(run, props.now) === 'running')) {
      active.push(task)
    } else {
      total++
      if (total <= 60 || task === props.task) inactive.push(task)
    }
  }

  active.sort((a, b) => formats.value.names.compare(a.root.title, b.root.title) || a.root.key.localeCompare(b.root.key))
  return [
    { title: ui.value.active, active: true, tasks: active, total: active.length },
    { title: ui.value.inactive, active: false, tasks: inactive, total },
  ].filter(section => section.tasks.length)
})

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

function toggle(key: string) {
  const next = new Set(open.value)
  if (next.has(key)) {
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

function outline(root: Run) {
  const stack = [{ run: root, depth: 0 }]
  const rows = []
  while (stack.length) {
    const { run, depth } = stack.pop()!
    const list = children.value.get(run.key)
    const expanded = !!list && open.value.has(run.key)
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
  <aside ref="sidebar" :aria-label="ui.tasks">
    <div v-for="group in sections" :key="group.title" role="group" :aria-label="group.title" class="sessions">
      <h3>{{ group.title }} <span class="badge muted">
        <template v-if="group.tasks.length < group.total">{{ group.tasks.length }} {{ ui.of }} </template>{{ group.total }}
      </span></h3>
      <template v-for="{ root, updated } in group.tasks" :key="root.key">
        <div v-for="{ run, depth, name, branch, expanded } in outline(root)" :key="run.key"
          class="session" :class="{ fork: depth, chosen: selected === run.key }" :data-key="run.key"
          :style="{ '--depth': Math.min(depth, 5) }">
          <button v-if="branch" class="disclosure" :aria-expanded="expanded"
            :aria-label="(expanded ? ui.collapse + ' ' : ui.expand + ' ') + name" @click="toggle(run.key)">
            <Icon :name="expanded ? 'chevron-down' : 'chevron-right'" />
          </button>
          <button class="tree" :aria-current="selected === run.key ? 'true' : undefined"
            :title="run.profile + ' · ' + run.title + ' · ' + (depth && run.agent_path || run.cwd)" @click="emit('select', run.key)">
            <SourceIcon :run="run" />
            <span class="short">{{ name }}</span>
            <span class="end">
              <StateDot v-if="depth" :state="status(run, now, root === task.root ? cursor : null)" />
              <StateDot v-else-if="group.active" state="running" />
              <time v-else>{{ short(updated) }}</time>
            </span>
          </button>
        </div>
      </template>
    </div>
    <button class="tree blue" @click="emit('history')"><Icon name="history" />{{ ui.allHistory }}</button>
  </aside>
</template>

<style scoped>
aside {
  position: sticky; top: 46px; height: calc(100vh - 46px); min-width: 0;
  overflow: auto; border-right: 1px solid var(--border); padding: 18px 10px;
}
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
aside > .tree { margin-top: 8px }
</style>
