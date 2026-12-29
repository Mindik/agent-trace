<script setup lang="ts">
import { ui, language, locale } from './i18n'
import { computed, onMounted, onUnmounted, provide, ref, watch } from 'vue'
import { QDialog, QToggle } from 'quasar'
import { useGraphWindow } from './useGraphWindow'
import { useMonitor } from './useMonitor'
import { retainDrawerSources } from './drawerPreferences'
import { useProfileEditor } from './useProfileEditor'
import ProfileSettings from './ProfileSettings.vue'
import SourceIcon from './SourceIcon.vue'
import { directory, label, modeText, sourceMap } from './model'
import { settingAt } from './timeline'
import Icon from './Icon.vue'
import SessionList from './SessionList.vue'
import Browse from './Browse.vue'
import Inspect from './Inspect.vue'
import TraceView from './TraceView.vue'

const tabs = [
  ['activity', 'pulse'], ['history', 'history'],
  ['stats', 'graph'], ['workspaces', 'file-directory'],
  ['settings', 'gear'],
] as const
const modes = [
  ['feed', 'list-unordered'], ['graph', 'workflow'], ['time', 'clock'],
] as const
const page = ref<typeof tabs[number][0]>('activity')
const mode = ref<typeof modes[number][0]>('graph')
const dark = ref(localStorage.getItem('theme') === 'dark')
watch(dark, isDark => {
  document.body.classList.toggle('dark', isDark)
  localStorage.setItem('theme', isDark ? 'dark' : 'light')
}, { immediate: true })

const activityActive = computed(() => page.value === 'activity')
const {
  snapshot, sources, selected, runs, tasks, current, task, loading, detail, now, metrics, visibleKeys,
  showingDemo, refreshing, detailError, error, updateProfile, setDemo, refresh, loadDetail,
} = useMonitor(activityActive, computed(() => activityActive.value && mode.value === 'graph'))
provide(sourceMap, computed(() => new Map(sources.value.map(s => [s.id, s]))))
// Removing a source in another window must also discard its in-memory pins.
const drawerKey = computed(() => snapshot.value.revision ? snapshot.value.sources.map(s => s.id).join(':') : undefined)
watch(drawerKey, () => retainDrawerSources(snapshot.value.sources))
const editor = useProfileEditor(sources, refreshing, updateProfile)

async function connectFirst() {
  if (await editor.choose()) navigate('settings')
}

const cursor = ref<number | null>(null)
const openBranches = ref(new Set<string>())
const { expanded, expand } = useGraphWindow()
watch([task, mode, page], () => {
  if (!task.value || mode.value !== 'graph' || page.value !== 'activity') expand(false)
})
const setting = computed(() => settingAt(detail.value, cursor.value))
const cwd = computed(() => {
  if (cursor.value === null && !detail.value?.settings.length) return current.value?.cwd ?? ''
  return setting.value?.cwd ?? ''
})
const shortcut = navigator.platform.includes('Mac') ? '⌘ K' : 'Ctrl K'
const search = ref(false)
const query = ref('')
const resultIndex = ref(0)
const taskProjects = computed(() => {
  const byRun = new Map<string, string>()
  for (const { root, members } of tasks.value) {
    if (!root.project) continue
    for (const member of members) byRun.set(member.key, root.project.name)
  }
  return byRun
})
const matches = computed(() => {
  const words = query.value.toLocaleLowerCase().trim().split(/\s+/)
  return runs.value.filter(run => {
    const fields = [run.title, taskProjects.value.get(run.key), run.profile, run.role, run.agent_path, run.branch, run.cwd,
      run.model, run.effort, run.key].join(' ').toLocaleLowerCase()
    return words.every(w => fields.includes(w))
  }).slice(0, 60)
})
watch(query, () => { resultIndex.value = 0 })

function openSearch() {
  expand(false)
  resultIndex.value = 0
  query.value = ''
  search.value = true
}

function navigate(next: typeof page.value) {
  if (page.value !== next && (page.value === 'settings' || editor.pending || editor.message)) editor.cancel()
  page.value = next
  window.scrollTo(0, 0)
}
function select(key: string) {
  search.value = false
  selected.value = key
  cursor.value = null
  navigate('activity')
}

function searchKey(event: KeyboardEvent) {
  if (expanded.value && event.key === 'Escape') {
    event.preventDefault()
    expand(false)
    return
  }
  if ((event.metaKey || event.ctrlKey) && event.code === 'KeyK') {
    event.preventDefault()
    openSearch()
  }
  if (!search.value || !matches.value.length) return

  if (event.key === 'Enter' && document.activeElement?.id === 'query') {
    event.preventDefault()
    const hit = matches.value[resultIndex.value]
    if (hit) select(hit.key)
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    const n = matches.value.length
    resultIndex.value = (resultIndex.value + (event.key === 'ArrowDown' ? 1 : -1) + n) % n
    document.getElementById('hit-' + resultIndex.value)?.scrollIntoView({ block: 'nearest' })
  }
}
onMounted(() => window.addEventListener('keydown', searchKey))
onUnmounted(() => window.removeEventListener('keydown', searchKey))

function changeDemo() {
  openBranches.value.clear()
  setDemo(!showingDemo.value)
  mode.value = 'graph'
  cursor.value = null
  navigate('activity')
  if (!showingDemo.value) void refresh()
}
watch(() => task.value?.root.key, () => { cursor.value = null })

function selectSession(key: string) {
  if (task.value?.members.some(run => run.key === key)) selected.value = key
  else select(key)
}
</script>

<template>
  <header :inert="expanded">
    <nav :aria-label="ui.sections">
      <button v-for="[key, icon] in tabs" :key="key" :class="{ on: page === key }"
        :aria-current="page === key ? 'page' : undefined" @click="navigate(key)">
        <Icon :name="icon" />{{ ui[key] }}
      </button>
    </nav>
    <div class="row end tools">
      <button v-if="showingDemo" class="badge demo" @click="changeDemo">{{ ui.exitDemoShort }} <Icon name="x" /></button>
      <button class="search" :aria-label="ui.search" :title="ui.search + ' · ' + shortcut" @click="openSearch">
        <Icon name="search" /><span>{{ ui.search }}</span> <kbd class="end">{{ shortcut }}</kbd>
      </button>
      <button v-if="!showingDemo" class="btn" :disabled="refreshing" :title="ui.reloadProfiles"
        :aria-label="ui.refresh" @click="refresh(true)"><Icon name="sync" :class="{ rotating: refreshing }" /></button>
      <button class="btn" :aria-label="ui.theme" :title="ui.theme" @click="dark = !dark">
        <Icon :name="dark ? 'sun' : 'moon'" />
      </button>
    </div>
  </header>

  <main>
    <div v-if="error && !showingDemo" class="notice warn" role="alert">
      {{ error === 'settings' ? ui.profileSettings : ui.refreshError }} <button class="btn" @click="refresh(true)">{{ ui.retry }}</button>
    </div>
    <template v-if="page === 'activity'">
      <div v-if="!task || !current" class="empty">
        <template v-if="refreshing && !snapshot.revision">
          <h1>{{ ui.reading }}</h1>
          <p>{{ ui.firstLoad }}</p>
        </template>
        <template v-else-if="!sources.length && !error">
          <Icon name="file-directory" class="welcome-folder" />
          <h1>{{ ui.welcome }}</h1>
          <p>{{ ui.welcomeHint }} <code>~/.codex</code>.</p>
          <div class="row">
            <button class="btn primary" :disabled="editor.busy" @click="connectFirst">
              <Icon name="file-directory" />{{ ui.chooseFolder }}
            </button>
            <button class="btn" :disabled="editor.pending" @click="changeDemo">{{ ui.openDemo }}</button>
          </div>
          <p v-if="editor.message" class="profile-error" role="alert">{{ editor.message }}</p>
        </template>
        <template v-else>
          <h1>{{ ui.noSessions }}</h1>
          <p>{{ ui.noSessionsHint }}</p>
          <div class="row"><button class="btn" @click="navigate('settings')">{{ ui.settings }}</button>
            <button class="btn blue" @click="changeDemo">{{ ui.openDemo }}</button></div>
        </template>
      </div>
      <div v-else class="layout">
        <SessionList :key="showingDemo ? 'demo' : drawerKey" v-model:open="openBranches"
          :inert="expanded" :tasks="tasks" :task="task" :demo="showingDemo"
          :selected="selected" :now="now" :cursor="cursor" @select="selectSession" @history="navigate('history')" />

        <section>
          <div :inert="expanded" class="row between title-row">
            <h1 :title="task.root.title">{{ task.root.title }}</h1>
            <div class="group" :aria-label="ui.view">
              <button v-for="[key, icon] in modes" :key="key" :aria-pressed="mode === key"
                :class="{ on: mode === key }" @click="mode = key">
                <Icon :name="icon" />{{ ui[key === 'time' ? 'timeline' : key] }}
              </button>
            </div>
          </div>
          <div :inert="expanded" class="meta row">
            <Icon name="repo" /><template v-if="cwd">{{ directory(cwd) }} <span>/</span></template>
            <span class="mono" :title="cwd">{{ cwd || '—' }}</span>
            <span class="row"><Icon name="lock" />{{ modeText[current.mode] }}</span>
            <span v-if="current.branch" class="row"><Icon name="git-branch" />{{ current.branch }}</span>
          </div>
          <TraceView v-if="mode !== 'feed'" :runs="task.members" :expanded="expanded" @expand="expand"
            @visible-keys="visibleKeys = $event" :metrics="metrics" :selected="selected" :mode="mode"
            :now="now" :cursor="cursor" @select="selected = $event" @seek="cursor = $event" />
          <button v-else-if="cursor !== null" class="btn blue" @click="cursor = null">
            {{ ui.until }} {{ new Date(cursor).toLocaleString(locale) }} · {{ ui.toEnd }}
          </button>
          <div :inert="expanded">
          <Inspect :key="selected" :run="current" :members="task.members" :detail="detail"
            :loading="loading" :failed="detailError" :now="now" :cursor="cursor" :setting="setting"
            @load="loadDetail($event)" @select="selected = $event" @seek="cursor = $event" />
          </div>
        </section>
      </div>
    </template>

    <div v-else-if="page === 'settings'" class="content">
      <h1>{{ ui.settings }}</h1>
      <p class="sub muted">{{ ui.settingsHint }}</p>
      <div v-if="showingDemo" class="box">
        <div class="topbar"><b>{{ ui.sources }}</b></div>
        <div class="settings row">{{ ui.demoHint }}
          <button class="btn" @click="changeDemo">{{ ui.exitDemo }}</button>
        </div>
      </div>
      <ProfileSettings v-else :sources="sources" :editor="editor" @demo="changeDemo" @connected="navigate('activity')" />
      <div class="box appearance">
        <div class="topbar"><b>{{ ui.interface }}</b></div>
        <label class="settings row">
          <Icon name="globe" />{{ ui.language }}
          <select v-model="language" class="btn end" :aria-label="ui.language">
            <option value="en" lang="en">English</option>
            <option value="ru" lang="ru">Русский</option>
          </select>
        </label>
        <div class="settings row"><Icon name="moon" />{{ ui.dark }}
          <QToggle v-model="dark" color="primary" class="end" :aria-label="ui.dark" />
        </div>
      </div>
      <p class="muted foot">{{ ui.preferencesHint }}</p>
    </div>
    <Browse v-else :page="page" :runs="runs" :now="now" @select="select" @search="openSearch" />
  </main>

  <QDialog v-model="search" @show="($refs.queryInput as HTMLInputElement)?.focus()">
    <div class="search-panel">
      <input id="query" ref="queryInput" v-model="query" autofocus type="search" class="wide"
        :aria-label="ui.search" :placeholder="ui.searchHint" />
      <div id="results">
        <button v-for="(run, i) in matches" :id="'hit-' + i" :key="run.key" class="tree"
          :class="{ sel: i === resultIndex }" @click="select(run.key)">
          <SourceIcon :run="run" />
          <span class="short">{{ run.title }}</span>
          <small class="end" :title="run.cwd">{{ label(run) }} · {{ taskProjects.get(run.key) ?? directory(run.cwd) }}</small>
        </button>
        <p v-if="!matches.length" class="muted notice">{{ ui.noMatches }}</p>
      </div>
    </div>
  </QDialog>
</template>
