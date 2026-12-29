<script setup lang="ts">
import { ui, formats } from './i18n'
import { computed, inject, ref, watch } from 'vue'
import SourceIcon from './SourceIcon.vue'
import Icon from './Icon.vue'
import StateDot from './StateDot.vue'
import { directory, fmtDuration, fmtTime, label, modeText, num, sourceMap, status, statusText, type Run } from './model'
import { historyRows, midnight, statistics, workspaceRows, type tokenCount } from './metrics'

const props = defineProps<{
  page: 'history' | 'stats' | 'workspaces'
  runs: Run[]
  now: number
}>()
const emit = defineEmits<{ select: [key: string]; search: [] }>()

const days = ref(7)
const today = computed(() => midnight(props.now))
const stats = computed(() => statistics(props.runs, today.value, days.value))
const tasks = computed(() => historyRows(props.runs))
const folders = computed(() => workspaceRows(props.runs, props.now))
const profiles = computed(() => [...new Set(tasks.value.map(row => row.root.profile))].sort())
const profile = ref('')
const archive = ref<'all' | 'current' | 'archived'>('all')
const order = ref<'updated' | 'count' | 'tokens'>('updated')
const descending = ref(true)

const history = computed(() => {
  const rows = tasks.value.filter(({ root }) => (!profile.value || root.profile === profile.value)
    && (archive.value === 'all' || root.archived === (archive.value === 'archived')))

  return rows.sort((a, b) => {
    const field = order.value
    const left = field === 'tokens' ? a.tokens.total : a[field]
    const right = field === 'tokens' ? b.tokens.total : b[field]
    if (left == null || right == null) return Number(left == null) - Number(right == null)
    return (descending.value ? right - left : left - right) || b.updated - a.updated
  })
})

const columns = computed(() => ({ count: ui.value.members, tokens: ui.value.tokens, updated: ui.value.time }))
function sort(field: keyof typeof columns.value) {
  descending.value = order.value !== field || !descending.value
  order.value = field
}

const limit = 20
const start = ref(0)
const table = ref<HTMLElement>()
const size = computed(() => props.page === 'history' ? history.value.length
  : props.page === 'stats' ? stats.value.directories.length : folders.value.length)
watch([() => props.page, archive, profile, order, descending, days], () => { start.value = 0 })
watch(size, value => { if (start.value >= value) start.value = 0 })
watch(profiles, list => { if (!list.includes(profile.value)) profile.value = '' })

function move(step: number) {
  start.value += step * limit
  table.value?.scrollIntoView({ block: 'nearest' })
}


function dateTime(ms: number) {
  return fmtTime(ms, formats.value.timestamp)
}

function amount(tokens: ReturnType<typeof tokenCount>, compact = false) {
  if (tokens.total == null) return '—'
  const value = compact ? formats.value.compact.format(tokens.total) : num(tokens.total)
  return (tokens.missing ? '≥' : '') + value
}

function share(total: number | null) {
  const known = stats.value.tokens.total
  return total == null || !known ? '—' : formats.value.percent.format(total / known)
}

function chartLabel(day: typeof stats.value.chart[number]) {
  const detail = day.values.map((tokens, i) => stats.value.profiles[i] + ' · ' + amount(tokens))
  return [formats.value.day.format(day.day), amount(day.tokens), ...detail].join('  /  ')
}

const sources = inject(sourceMap)!
const colors = computed(() => new Map(Array.from(sources.value.values(), s => [s.name, s.color])))
function color(index: number) {
  const name = stats.value.profiles[index]!
  return 'var(--source-' + (colors.value.get(name) ?? 'blue') + ')'
}

function pickSession(event: Event) {
  const select = event.target as HTMLSelectElement
  if (select.value) emit('select', select.value)
  select.selectedIndex = 0
}

function participants(runs: Run[]) {
  return [...new Set(runs.map(label))].join(', ')
}
</script>

<template>
  <div class="content">
    <template v-if="page === 'history'">
      <div class="row between">
        <h1>{{ ui.history }}</h1>
        <button class="btn" @click="emit('search')"><Icon name="search" />{{ ui.search }}</button>
      </div>
      <p class="sub">{{ ui.historyHint }}</p>
    </template>

    <template v-else-if="page === 'stats'">
      <div class="row between">
        <h1>{{ ui.stats }}</h1>
        <div class="group" role="group" :aria-label="ui.period">
          <button v-for="n in [7, 14]" :key="n" :class="{ on: days === n }"
            :aria-pressed="days === n" @click="days = n">{{ n }} {{ ui.days }}</button>
        </div>
      </div>
      <p class="sub">
        {{ ui.usageHint }}
        <span v-if="stats.tokens.missing">{{ ui.missingUsage }} {{ num(stats.tokens.missing) }} {{ ui.of }} {{ num(stats.count) }} {{ ui.sessionUnit }}</span>
      </p>
      <div class="props">
        <div class="prop"><small>{{ ui.totalTokens }}</small><b>{{ amount(stats.tokens) }}</b></div>
        <div class="prop"><small>{{ ui.children }}</small><b>{{ num(stats.children) }}</b></div>
        <div class="prop"><small>{{ ui.sessions }}</small><b>{{ num(stats.count) }}</b></div>
        <div class="prop" :title="ui.medianHint">
          <small>{{ ui.median }}</small><b>{{ stats.median == null ? '—' : fmtDuration(stats.median) }}</b>
        </div>
      </div>

      <div class="box daily">
        <div class="topbar row">
          <b>{{ ui.tokensByDay }}</b>
          <div class="end row profiles">
            <small v-for="(name, i) in stats.profiles" :key="name" :style="{ color: color(i) }">● {{ name }}</small>
          </div>
        </div>
        <div class="chart">
          <div v-for="day in stats.chart" :key="day.day" class="col" role="img"
            :title="chartLabel(day)" :aria-label="chartLabel(day)"
            :data-x="formats.day.format(day.day).replace(/\.$/, '')"
            :data-y="amount(day.tokens, true).replace(/\s/g, '').replace(/\.$/, '')">
            <i v-for="(part, i) in day.values" :key="i" :style="{
              height: (part.total ?? 0) * 164 / stats.peak + 'px', background: color(i),
            }"/>
          </div>
        </div>
      </div>
      <h2>{{ ui.tokensByFolder }}</h2>
    </template>

    <template v-else>
      <h1>{{ ui.workspaces }}</h1>
      <p class="sub">{{ ui.workspaceHint }}</p>
    </template>

    <div ref="table" class="box">
      <table v-if="page === 'history'" class="list history">
        <thead>
          <tr>
            <th>
              <select v-model="archive" :aria-label="ui.archive">
                <option value="all">{{ ui.allTasks }}</option>
                <option value="current">{{ ui.currentTasks }}</option>
                <option value="archived">{{ ui.archive }}</option>
              </select>
            </th>
            <th>{{ ui.project }}</th>
            <th>
              <select v-model="profile" :aria-label="ui.profile">
                <option value="">{{ ui.allProfiles }}</option>
                <option v-for="name in profiles" :key="name" :value="name">{{ name }}</option>
              </select>
            </th>
            <th v-for="(title, field) in columns" :key="field"
              :aria-sort="order === field ? (descending ? 'descending' : 'ascending') : 'none'">
              <button @click="sort(field)">{{ title }}{{ order === field ? descending ? ' ↓' : ' ↑' : '' }}</button>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in history.slice(start, start + limit)" :key="row.root.key"
            :data-go="row.root.key" @click="emit('select', row.root.key)">
            <td>
              <button class="open" :title="row.root.title">
                <StateDot :state="status(row.root, now)" />
                <b class="truncate">{{ row.root.title }}</b>
                <small v-if="row.root.archived" class="badge">{{ ui.archive }}</small>
              </button>
            </td>
            <td :title="row.root.cwd">{{ row.root.project?.name ?? ui.noProject }}</td>
            <td :title="row.root.profile"><SourceIcon :run="row.root" /> {{ row.root.profile }}</td>
            <td :title="row.probable ? ui.probableHint : undefined">
              {{ row.probable ? '≈' : '' }}{{ num(row.count) }}
            </td>
            <td :title="amount(row.tokens)">{{ amount(row.tokens, true) }}</td>
            <td>{{ dateTime(row.updated) }}</td>
          </tr>
        </tbody>
      </table>

      <table v-else-if="page === 'stats'" class="list directories">
        <thead><tr><th>{{ ui.workspaceDirectory }}</th><th>{{ ui.tokens }}</th><th>{{ ui.tokenShare }}</th></tr></thead>
        <tbody>
          <tr v-for="{ latest, tokens } in stats.directories.slice(start, start + limit)" :key="latest.key"
            :data-go="latest.key" @click="emit('select', latest.key)">
            <td>
              <button class="open" :title="latest.cwd">
                <Icon name="repo"/><span class="truncate">{{ directory(latest.cwd) }}</span>
              </button>
            </td>
            <td>{{ amount(tokens) }}</td>
            <td>{{ share(tokens.total) }}</td>
          </tr>
        </tbody>
      </table>

      <table v-else class="list workspaces">
        <thead>
          <tr><th>{{ ui.workspaceDirectory }}</th><th>{{ ui.members }}</th><th>{{ ui.access }}</th><th>{{ ui.status }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="folder in folders.slice(start, start + limit)" :key="folder.primary.cwd"
            :data-go="folder.primary.key" @click="emit('select', folder.primary.key)">
            <td>
              <button class="open mono" :title="folder.primary.cwd">
                <Icon name="file-directory" /><span class="truncate path"><bdi>{{ folder.primary.cwd }}</bdi></span>
              </button>
            </td>
            <td>
              <select v-if="folder.group.length > 1" value="" :aria-label="ui.selectSession + ' ' + folder.primary.cwd"
                @click.stop @change="pickSession">
                <option value="" disabled>{{ participants(folder.active.length ? folder.active : folder.group) }}</option>
                <option v-for="run in folder.group" :key="run.key" :value="run.key">
                  {{ label(run) }} · {{ modeText[run.mode] }} · {{ dateTime(run.updated) }} · {{ run.title }}
                </option>
              </select>
              <span v-else>{{ label(folder.primary) }}</span>
            </td>
            <td>{{ [...folder.modes].map(mode => modeText[mode]).join(', ') }}</td>
            <td>
              <span v-if="folder.writers > 1" class="warn row"><Icon name="alert" />{{ folder.writers }} {{ ui.writers }}</span>
              <span v-else-if="folder.active.length" class="blue">{{ ui.running }}</span>
              <span v-else-if="folder.primary.archived" class="muted">{{ ui.archive }}</span>
              <span v-else class="muted">{{ statusText[status(folder.primary, now)] }}</span>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!size" class="empty muted">
        {{ page === 'stats' ? ui.noPeriod : page === 'history' ? ui.noTasks : ui.noWorkspaces }}
      </p>
    </div>

    <div v-if="size > limit" class="row pager">
      <small>{{ start + 1 }}–{{ Math.min(size, start + limit) }} {{ ui.of }} {{ num(size) }}</small>
      <button class="btn" :disabled="start === 0" @click="move(-1)">{{ ui.back }}</button>
      <button class="btn" :disabled="start + limit >= size" @click="move(1)">{{ ui.next }}</button>
    </div>
  </div>
</template>

<style scoped>
.list { table-layout: fixed; }
th, td { text-overflow: ellipsis; overflow: hidden; white-space: nowrap; }
th button, select { margin: -4px; padding: 4px; cursor: pointer; max-width: 100%; }
select:hover { background: var(--sub); }
select:focus-visible { outline: 2px solid var(--blue); }
.history th:first-child { width: 31%; }
.history th:nth-child(3) { width: 132px; }
.history th:nth-child(4) { width: 114px; }
.history th:nth-child(5) { width: 116px; }
.history th:last-child { width: 152px; }
.workspaces th:first-child { width: 33%; }
.workspaces th:nth-child(2) { width: 25%; }
.workspaces td:nth-child(3) { white-space: normal; }
.directories th:first-child { width: 43%; }
.open { padding: 0; width: 100%; justify-content: start; gap: 9px; vertical-align: middle; }
.open:hover { background: transparent; }
.truncate { text-overflow: ellipsis; overflow: hidden; }
.path { direction: rtl; text-align: left; }
.empty { padding: 24px; text-align: center; }
.pager { justify-content: end; margin-top: 16px; }
.pager button:disabled { opacity: .5; cursor: default; }
.daily { margin-top: 18px; }
.profiles { flex-wrap: wrap; }
h2 { margin: 22px 0 12px; }
.chart .col { display: flex; flex-direction: column-reverse; gap: 0; min-width: 0; }
.col i + i { box-shadow: inset 0 -1px var(--paper); }
.col:hover { opacity: .8; }
@media (max-width: 1100px) {
  th, td { padding: 14px 10px; }
  .chart { gap: 7px; padding-inline: 12px; }
  .chart .col::before { font-size: 10px; }
}
</style>
