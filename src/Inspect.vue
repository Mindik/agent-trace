<script setup lang="ts">
import { ui, formats } from './i18n'
import { computed, ref } from 'vue'
import { endTime, fmtDuration, fmtTime, label, num, sourceLabel, status, statusText, type Detail, type Entry, type Run, type Setting } from './model'
import { changes, timeline } from './timeline'
import Icon from './Icon.vue'
import StateDot from './StateDot.vue'

const props = defineProps<{
  run: Run
  members: Run[]
  detail?: Detail
  setting?: Setting
  now: number
  cursor: number | null
  failed: boolean
  loading: boolean
}>()
const emit = defineEmits<{ load: [older: boolean]; select: [key: string]; seek: [position: number | null] }>()
const filters = computed(() => ([ui.value.everything, ui.value.messages, ui.value.commands, ui.value.turnSettings]))
const filter = ref(0)
const latestFirst = ref(false)
const state = computed(() => status(props.run, props.now, props.cursor))
const parent = computed(() => props.members.find(m => m.key === props.run.parent))
const duration = computed(() => Math.min(props.cursor ?? Infinity, endTime(props.run, props.now)) - props.run.created)
const context = computed(() => props.detail?.context)
const used = computed(() => context.value ? Math.round(context.value.used * 100 / context.value.limit) : null)
const rows = computed(() => timeline(props.detail))
const settings = computed(() => changes(props.detail?.settings ?? []))
const legacy = computed(() => props.cursor === null && !props.detail?.settings.length)
const model = computed(() => legacy.value ? props.run.model : props.setting?.model)
const effort = computed(() => legacy.value ? props.run.effort : props.setting?.effort)
const visible = computed(() => {
  const part = rows.value.filter(r => {
    if (props.cursor !== null && r.at > props.cursor) return false
    if (filter.value === 0) return true
    if (r.kind === 'change') return false
    if (r.kind === 'handoff') return filter.value === 1
    return (r.entry.kind === 'command') === (filter.value === 2)
  })
  return latestFirst.value ? part.reverse() : part
})

const evidence = computed(() => ({ recorded: ui.value.recorded, native: ui.value.native, id: ui.value.launchId, probable: ui.value.probable }))
const time = (at: number) => fmtTime(at, formats.value.time)
const date = (at: number) => fmtTime(at, formats.value.date, ui.value.noDate)
const short = (command: string) => command.split('\n', 1)[0].slice(0, 130)
function pending(entry: Entry) {
  return props.cursor !== null && entry.duration !== null && props.cursor < entry.at + entry.duration
}
function who(path: string) {
  if (path === '/root') {
    const current = props.run
    const owner = props.members.find(r => r.profile_id === current.profile_id && r.source !== 'agent')
    if (owner) return label(owner)
  }
  return props.members.find(r => r.profile_id === props.run.profile_id && r.agent_path === path)?.role
    || path.split('/').pop() || path
}
</script>

<template>
  <div class="detail row">
    <h2>{{ label(run) }}<template v-if="run.title !== label(run)"> · {{ run.title }}</template></h2>
    <span class="badge"><StateDot :state="state" />{{ statusText[state] }}</span>
    <small v-if="sourceLabel(run)" class="origin">{{ sourceLabel(run) }}</small>
    <button v-if="parent && run.evidence" class="end small" :class="{warn: run.evidence === 'probable'}"
      :title="run.evidence === 'probable' ? ui.matchReason : parent.title"
      @click="emit('select', parent.key)">
      <Icon name="link" />{{ evidence[run.evidence] }} · {{ label(parent) }}
    </button>
    <small v-else class="end">{{ run.source === 'agent' ? ui.noParent : ui.root }}</small>
  </div>

  <div class="props">
    <div class="prop" :title="context ? num(context.used) + ' / ' + num(context.limit) + ' ' + ui.lastRequest : ui.noMeasurement">
      <small>{{ ui.context }} · {{ cursor === null ? ui.estimate : ui.lastReading }}</small>
      <b v-if="used !== null">{{ used }}%<span class="track"><i :style="{width: Math.min(100, used) + '%'}" /></span></b>
      <b v-else>—</b>
    </div>
    <div class="prop"><small>{{ ui.sessionTokens }}</small><b>{{ num(run.tokens) }}</b></div>
    <button class="prop tuning" :title="ui.showChanges" @click="filter = 3">
      <small>{{ ui.modelEffort }}{{ legacy ? ' · ' + ui.session : '' }}
        <span v-if="settings.length > 1" class="num">{{ settings.length - 1 }} ↻</span>
      </small>
      <b data-testid="model">{{ model || '—' }} <small>· {{ effort || '—' }}</small></b>
    </button>
    <div class="prop" :title="ui.durationHint">
      <small>{{ ui.duration }}</small><b>{{ run.created > 0 && duration >= 0 ? fmtDuration(duration) : '—' }}</b>
    </div>
  </div>
  <div class="row between filter-row">
    <div class="group">
      <button v-for="(text, i) in filters" :key="text" :class="{ on: filter === i }"
        :aria-pressed="filter === i" @click="filter = i">{{ text }}</button>
    </div>
    <button v-if="filter !== 3" class="small muted" @click="latestFirst = !latestFirst">
      {{ latestFirst ? ui.newest : ui.oldest }} <Icon name="chevron-down" />
    </button>
  </div>
  <div v-if="failed" class="notice warn" role="alert">
    {{ ui.eventsError }} <button class="btn" @click="emit('load', false)">{{ ui.retry }}</button>
  </div>
  <p v-else-if="loading && !detail" class="notice muted">{{ ui.loading }}</p>
  <template v-else-if="filter === 3">
    <p class="notice muted">{{ ui.settingsHelp }}</p>
    <button v-for="turn in settings" :key="turn.ordinal" class="tune-row tree" :disabled="!turn.at"
      :class="{sel: turn.at === setting?.at}" @click="emit('seek', turn.at)">
      <time>{{ date(turn.at) }} · {{ time(turn.at) }}</time>
      <b>{{ turn.model || '—' }}</b><span>{{ turn.effort || '—' }}</span><code>{{ turn.cwd || '—' }}</code>
    </button>
    <p v-if="!settings.length" class="notice muted">{{ ui.noSettings }}</p>
    <p v-if="detail?.settings.length === 500" class="notice muted">{{ ui.settingsLimit }}</p>
  </template>
  <template v-else>
    <p v-if="detail && !detail.available" class="notice warn">{{ ui.historyUnavailable }}</p>
    <button v-if="detail?.more && !latestFirst" class="btn older" :disabled="loading"
      @click="emit('load', true)">{{ ui.loadOlder }}</button>
    <p v-if="!visible.length && !failed" class="notice muted">
      {{ state === 'future' ? ui.notStarted : ui.noEvents }}
    </p>
    <template v-for="(row, i) in visible" :key="row.key">
      <small v-if="i > 0 && date(row.at) !== date(visible[i - 1].at)" class="day">{{ date(row.at) }}</small>
      <div class="event" :class="row.kind">
        <time :title="date(row.at)">{{ time(row.at) }}</time>
        <template v-if="row.kind === 'change'">
          <span class="bubble purple"><Icon name="gear" /></span>
          <div class="row small">
            <b>{{ ui.turnSettings }}</b>
            <span v-if="row.previous?.model !== row.turn.model">{{ ui.model }} {{ row.previous?.model || '—' }} → {{ row.turn.model || '—' }}</span>
            <span v-if="row.previous?.effort !== row.turn.effort">effort {{ row.previous?.effort || '—' }} → {{ row.turn.effort || '—' }}</span>
            <span v-if="row.previous?.cwd !== row.turn.cwd">{{ ui.folder }} <code>{{ row.turn.cwd || '—' }}</code></span>
          </div>
        </template>
        <template v-else-if="row.kind === 'handoff'">
          <span class="bubble blue"><Icon name="comment" /></span>
          <div><b class="row" :title="row.message.from + ' → ' + row.message.to">
            {{ who(row.message.from) }} <Icon name="arrow-right" />{{ who(row.message.to) }}
          </b><p>{{ row.message.text }}</p></div>
        </template>
        <template v-else-if="row.entry.kind === 'command'">
          <span class="bubble"><Icon name="terminal" /></span>
          <details>
            <summary class="mono">{{ short(row.entry.text) }}{{ short(row.entry.text) !== row.entry.text ? '…' : '' }}
              <small v-if="pending(row.entry)" class="blue">{{ ui.executing }}</small>
              <small v-else :class="row.entry.exit === 0 ? 'green' : 'warn'">
                {{ row.entry.exit == null ? row.entry.status : (row.entry.exit === 0 ? '✓ ' : '× ') + row.entry.exit }}
              </small>
            </summary>
            <div class="muted small">{{ row.entry.cwd }} <template v-if="row.entry.duration != null && !pending(row.entry)">· {{ row.entry.duration }} {{ ui.millisecondUnit }}</template></div>
            <pre>{{ row.entry.text }}</pre>
            <small v-if="cursor != null && row.entry.duration == null">{{ ui.unknownEnd }}</small>
            <pre v-if="row.entry.output && !pending(row.entry)">{{ row.entry.output }}</pre>
          </details>
        </template>
        <template v-else>
          <span class="bubble" :class="row.entry.phase === 'final_answer' ? 'green' : 'blue'">
            <Icon :name="row.entry.phase === 'final_answer' ? 'check-circle' : 'comment'" />
          </span>
          <div>
            <b v-if="row.entry.kind === 'user'" class="row">{{ parent ? label(parent) : ui.you }}
              <Icon name="arrow-right" />{{ label(run) }}</b>
            <b v-else class="row">{{ label(run) }}
              <small>{{ row.entry.phase === 'final_answer' ? ui.answer : ui.progress }}</small>
            </b>
            <p>{{ row.entry.text }}</p>
          </div>
        </template>
      </div>
    </template>
    <button v-if="detail?.more && latestFirst" class="btn older" :disabled="loading"
      @click="emit('load', true)">{{ ui.loadOlder }}</button>
  </template>
</template>

<style scoped>
.detail, .filter-row, .event .row { flex-wrap: wrap }
.detail h2, .detail .origin { overflow-wrap: anywhere; max-width: 100% }
.detail button { max-width: 100%; white-space: normal; color: var(--muted) }
.detail button.warn { color: var(--orange) }
.prop { min-width: 0; align-content: start; overflow-wrap: anywhere }
.tuning { text-align: left; justify-content: stretch; white-space: normal; border-radius: 0 }
.tune-row { display: grid; grid-template-columns: 154px 1.2fr 0.7fr 2fr; white-space: normal; text-align: left; overflow-wrap: anywhere }
.tune-row > * { min-width: 0 }
.event > div, .event details { min-width: 0; overflow-wrap: anywhere }
.event p { white-space: pre-wrap }
.event summary, .event pre { white-space: pre-wrap; overflow-wrap: anywhere }
.day { display: block; padding: 18px 0 0 }
.older { margin: 14px 0 6px }
</style>
