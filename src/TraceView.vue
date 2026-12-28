<script setup lang="ts">
import { ui, formats } from './i18n'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import Icon from './Icon.vue'
import SourceIcon from './SourceIcon.vue'
import StateDot from './StateDot.vue'
import { endTime, fmtDuration, fmtTime, label, num, sourceLabel, status, statusText, type NodeMetrics, type Run } from './model'
import { settingAt } from './timeline'
import { cardHeight, cardWidth, layout, rowHeight } from './graph/layout'
import { grouped, type Group } from './graph/groups'

const props = defineProps<{
  runs: Run[]
  metrics: Record<string, NodeMetrics>
  expanded: boolean
  selected: string
  mode: 'graph' | 'time'
  now: number
  cursor: number | null
}>()
const emit = defineEmits<{
  expand: [expanded: boolean]
  select: [key: string]
  seek: [ms: number | null]
  visibleKeys: [keys: string[]]
}>()

const vertical = ref(false)
const pages = ref<Record<string, number>>({})
const visible = computed(() => props.mode === 'graph'
  ? grouped(props.runs, props.selected, props.now, props.cursor, pages.value)
  : { runs: props.runs, groups: new Map<string, Group>() })
const visibleKeys = computed(() => {
  if (props.mode !== 'graph') return []
  const { runs, groups } = visible.value
  return runs.filter(run => !groups.has(run.key)).map(run => run.key)
})
watch(visibleKeys, (keys, previous) => {
  const before = new Set(previous)
  if (previous && before.size === keys.length && keys.every(key => before.has(key))) return
  emit('visibleKeys', keys)
}, { immediate: true })
const graph = computed(() => layout(visible.value.runs, vertical.value))
const hasEstimate = computed(() => props.runs.some(run => run.evidence === 'probable'))
const viewport = ref<HTMLElement>()
const canvas = ref<HTMLElement>()
const expandButton = ref<HTMLButtonElement>()
const available = ref(0)
const visibleHeight = ref(0)
watch(viewport, (area, _, onCleanup) => {
  if (!area) return
  const measure = () => {
    available.value = area.clientWidth
    visibleHeight.value = area.clientHeight
  }
  const observer = new ResizeObserver(measure)
  observer.observe(area)
  measure()
  onCleanup(() => observer.disconnect())
}, { flush: 'post' })

// The frame owns scroll extents. Only the inner drawing is transformed, so
// nodes and SVG paths always share a coordinate system, including below 100%.
const width = computed(() => Math.min(graph.value.columns * 350, Math.max(available.value, graph.value.columns * 220)))
const height = computed(() => Math.max(152, graph.value.rows * rowHeight))
const boardHeight = computed(() => props.expanded && visibleHeight.value ? visibleHeight.value : Math.min(420, height.value))
const fit = computed(() => Math.min(1, (available.value || width.value) / width.value, boardHeight.value / height.value))
const minimum = computed(() => Math.min(.25, fit.value))
const maximum = 4
const manualZoom = ref<number | null>(1)
const zoom = computed(() => manualZoom.value ?? fit.value)
const shiftX = ref(0)
const shiftY = ref(0)

// Each axis can scroll independently. Where a drawing fits, move it inside
// the clipped viewport instead of manufacturing empty scrollbar space.
function moveView(area: HTMLElement, x: number, y: number) {
  const scrollX = area.scrollWidth > area.clientWidth
  const scrollY = area.scrollHeight > area.clientHeight
  shiftX.value = scrollX ? 0 : Math.max(-area.clientWidth / 2, Math.min(area.clientWidth / 2, -x))
  shiftY.value = scrollY ? 0 : Math.max(-area.clientHeight / 2, Math.min(area.clientHeight / 2, -y))
  if (scrollX) area.scrollLeft = x
  if (scrollY) area.scrollTop = y
  measureScroll()
}

function centerView() {
  shiftX.value = shiftY.value = 0
  const area = viewport.value
  if (area) area.scrollTo(0, 0)
}

type Focus = { clientX?: number, clientY?: number }
async function setZoom(value: number | null, focus?: Focus) {
  const area = viewport.value
  const drawing = canvas.value
  if (!area || !drawing) return

  if (value === null || (value === 1 && !focus)) {
    manualZoom.value = value
    centerView()
    await nextTick()
    if (value === 1) revealSelection()
    return
  }

  const bounds = area.getBoundingClientRect()
  const before = drawing.getBoundingClientRect()
  const x = focus?.clientX != null && focus.clientX >= bounds.left && focus.clientX <= bounds.right
    ? focus.clientX : bounds.left + area.clientWidth / 2
  const y = focus?.clientY != null && focus.clientY >= bounds.top && focus.clientY <= bounds.bottom
    ? focus.clientY : bounds.top + area.clientHeight / 2

  manualZoom.value = Math.max(minimum.value, Math.min(maximum, value))
  await nextTick()
  if (canvas.value !== drawing || !before.width || !before.height) return

  const after = drawing.getBoundingClientRect()
  moveView(area,
    area.scrollLeft - shiftX.value + after.left + (x - before.left) * after.width / before.width - x,
    area.scrollTop - shiftY.value + after.top + (y - before.top) * after.height / before.height - y)
}

let pinch: number | null = null
function gesture(event: Event & Focus & { scale?: number }) {
  if (props.mode !== 'graph') return
  event.preventDefault()
  if (event.type === 'gesturestart') pinch = zoom.value
  if (event.type === 'gestureend') pinch = null
  if (event.type === 'gesturechange' && pinch !== null && event.scale)
    setZoom(pinch * event.scale, event)
}

// Native overlay scrollbars disappear on macOS. Mirror the real scroll
// position, including zoom, dragging and browser-driven focus changes.
const scrollLeft = ref(0)
const scrollLimit = ref(0)
function measureScroll() {
  const area = viewport.value
  scrollLimit.value = area && props.mode === 'graph' ? Math.max(0, area.scrollWidth - area.clientWidth) : 0
  scrollLeft.value = area?.scrollLeft ?? 0
  if (scrollLimit.value) shiftX.value = 0
  if (area && area.scrollHeight > area.clientHeight) shiftY.value = 0
}
watch([viewport, width, height, zoom, available, visibleHeight, () => props.mode], measureScroll, { flush: 'post' })
function scrollToX(x: number) {
  if (!viewport.value) return
  viewport.value.scrollLeft = x
  measureScroll()
}
function wheel(event: WheelEvent) {
  const area = viewport.value
  if (props.mode !== 'graph' || !area) return

  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? boardHeight.value : 1
  if (event.ctrlKey || event.metaKey) {
    event.preventDefault()
    if (pinch === null) setZoom(zoom.value * Math.exp(-event.deltaY * unit / 400), event)
    return
  }

  const dx = event.shiftKey && Math.abs(event.deltaY) > Math.abs(event.deltaX) ? event.deltaY : event.deltaX
  const dy = event.shiftKey ? 0 : event.deltaY
  if (!dx && !dy) return
  event.preventDefault()
  manualZoom.value = zoom.value
  moveView(area, area.scrollLeft - shiftX.value + dx * unit, area.scrollTop - shiftY.value + dy * unit)
}

const drag = ref<{ id: number, x: number, y: number } | null>(null)
function beginPan(event: PointerEvent) {
  const area = viewport.value
  if (!area || props.mode !== 'graph' || event.button !== 0 || !event.isPrimary ||
      (event.target as Element).closest('button')) return

  area.setPointerCapture(event.pointerId)
  drag.value = {
    id: event.pointerId,
    x: event.clientX + area.scrollLeft - shiftX.value,
    y: event.clientY + area.scrollTop - shiftY.value,
  }
}
function pan(event: PointerEvent) {
  const area = viewport.value
  if (!area || drag.value?.id !== event.pointerId) return
  manualZoom.value = zoom.value
  moveView(area, drag.value.x - event.clientX, drag.value.y - event.clientY)
}
watch(() => props.runs[0]?.key, () => {
  manualZoom.value = 1
  pages.value = {}
  centerView()
})
watch(() => props.mode, () => {
  drag.value = null
  pinch = null
  centerView()
})
watch([vertical, () => props.expanded], centerView)

function revealSelection() {
  reveal(viewport.value?.querySelector('.node.sel, .tree.sel'))
}
function reveal(item: Element | null | undefined) {
  const area = viewport.value
  if (!area || !item) return

  const bounds = area.getBoundingClientRect()
  const target = item.getBoundingClientRect()
  if (target.top < bounds.top || target.bottom > bounds.top + area.clientHeight) {
    area.scrollTop += target.top - bounds.top - shiftY.value + (target.height - area.clientHeight) / 2
    shiftY.value = 0
  }
  if (target.left < bounds.left || target.right > bounds.left + area.clientWidth) {
    area.scrollLeft += target.left - bounds.left - shiftX.value + (target.width - area.clientWidth) / 2
    shiftX.value = 0
  }
}
onMounted(revealSelection)
watch([() => props.selected, () => props.mode, () => props.runs.length, available, vertical, boardHeight],
  revealSelection, { flush: 'post' })
watch(() => props.expanded, expanded => {
  const target = expanded ? viewport.value : expandButton.value
  target?.focus({ preventScroll: true })
  revealSelection()
}, { flush: 'post' })
function trapFocus(event: KeyboardEvent) {
  if (!props.expanded) return
  const area = event.currentTarget as HTMLElement
  const focusable = area.querySelectorAll<HTMLElement>('button:enabled,input:enabled,[tabindex="0"]')
  const first = focusable[0]
  const last = focusable[focusable.length - 1]
  if (event.target !== (event.shiftKey ? first : last)) return
  event.preventDefault()
  const target = event.shiftKey ? last : first
  target.focus()
}

const start = computed(() => props.runs.reduce((a, r) => Math.min(a, r.created), props.runs[0]?.created ?? props.now))
const end = computed(() => props.runs.reduce((a, r) => Math.max(a, endTime(r, props.now)), start.value))
const duration = computed(() => end.value - start.value)
const position = computed(() => Math.max(start.value, Math.min(props.cursor ?? end.value, end.value)))
const percent = (ms: number) => ms / Math.max(1, duration.value) * 100 + '%'
const elapsed = (r: Run) => Math.max(0, Math.min(endTime(r, props.now), position.value) - r.created)
const state = (r: Run) => status(r, props.now, props.cursor)

const clock = computed(() => new Date(start.value).toDateString() === new Date(end.value).toDateString()
  ? formats.value.time : formats.value.withDate)
const time = (at: number) => fmtTime(at, clock.value)
function describe(run: Run) {
  const link = run.evidence === 'probable' ? ' · ' + ui.value.probable : ''
  const heading = [label(run), sourceLabel(run), run.title, statusText.value[state(run)] + link].filter(Boolean).join(' · ')
  if (state(run) === 'future') return heading
  return `${heading}\n${time(run.created)} — ${time(endTime(run, props.now))}`
}

const effortLevels = ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']
const modelColors = new Map([['gpt-5.4', 273], ['gpt-6', 214], ['gpt-6.3-astra', 173]])
function modelHue(name: string) {
  const key = name.toLowerCase()
  const fixed = modelColors.get(key)
  if (fixed !== undefined) return fixed

  // Spread adjacent version numbers around the color wheel. Never depend on
  // the current set of agents, which changes while replaying the graph.
  let hash = 0
  for (const char of key) hash = (hash * 31 + char.charCodeAt(0)) % 360
  return hash * 137 % 360
}

function statistics(run: Run) {
  if (state(run) === 'future') return

  const metrics = props.metrics[run.key]
  const setting = settingAt(metrics, props.cursor) ?? (props.cursor === null ? run : undefined)
  const model = setting?.model || '—'
  const effort = setting?.effort || '—'
  const hue = model === '—' ? null : modelHue(model)
  const level = effortLevels.indexOf(effort.toLowerCase())
  const context = metrics?.context
  const used = context && context.limit > 0 ? Math.round(context.used * 100 / context.limit) : null
  const usage = context && used !== null ? `${used}% (${num(context.used)} / ${num(context.limit)})` : '—'
  const duration = run.created > 0 ? fmtDuration(elapsed(run)) : '—'
  const tokens = run.tokens == null ? '—' : formats.value.compact.format(run.tokens) + ' ' + ui.value.shortTokens
  const title = [
    describe(run), `${ui.value.modelEffort} · ${model} · ${effort}`, `${ui.value.lastContext} · ${usage}`,
    `${ui.value.duration} · ${duration}`, `${ui.value.sessionTokens} · ${num(run.tokens)}`,
  ].join('\n')
  return { model, effort, hue, level, used, duration, tokens, title }
}

// All siblings of an open group occupy consecutive cells on the same axis.
// Draw the outline in the canvas so it shares the nodes’ pan and zoom.
const bands = computed(() => {
  const { order, columns, rows } = graph.value
  const positions = new Map(order.map(p => [p.run.key, p]))
  const bands = []
  for (const group of visible.value.groups.values()) {
    const first = positions.get(group.key)
    const last = positions.get(group.visible.at(-1) ?? '')
    if (!first || !last) continue
    bands.push({ key: group.key, style: {
      left: 'calc(' + (first.x - cardWidth / 2) / columns + '% - 9px)',
      top: 'calc(' + first.y / rows + '% - ' + (cardHeight / 2 + 9) + 'px)',
      width: 'calc(' + (last.x - first.x + cardWidth) / columns + '% + 18px)',
      height: 'calc(' + (last.y - first.y) / rows + '% + ' + (cardHeight + 18) + 'px)',
    } })
  }
  return bands
})

const origins = computed(() => ({ native: ui.value.builtIn, probable: ui.value.inferred, id: ui.value.byId, recorded: ui.value.launcher }))
const cards = computed(() => graph.value.order.map(({ run, x, y }) => {
  const group = visible.value.groups.get(run.key)
  const style = {
    '--x': x / graph.value.columns + '%', '--y': y / graph.value.rows + '%',
    width: cardWidth / graph.value.columns + '%', height: cardHeight + 'px',
  }
  return { run, group, style, stats: group ? undefined : statistics(run) }
}))

async function showPage(group: Group, page: number, event: Event) {
  const anchor = (event.currentTarget as HTMLElement).closest('.node-group')
  pages.value[group.key] = page
  await nextTick()
  const area = viewport.value
  if (!anchor?.isConnected || !area) return

  // Keep the controls in view and show the first revealed sibling beside them.
  reveal(anchor)
  if (!page) return
  const target = anchor.getBoundingClientRect()
  const bounds = area.getBoundingClientRect()
  if (vertical.value) area.scrollLeft += target.left - bounds.left - 12
  else area.scrollTop += target.top - bounds.top - 12
}

const timer = ref<number | null>(null)
function pause() {
  if (timer.value !== null) window.clearInterval(timer.value)
  timer.value = null
}
function live() {
  pause()
  emit('seek', null)
}
function scrub(event: Event) {
  pause()
  const offset = Math.round((event.target as HTMLInputElement).valueAsNumber)
  emit('seek', offset >= duration.value ? null : start.value + offset)
}
function play() {
  if (timer.value !== null) return pause()
  if (!duration.value) return

  const from = position.value >= end.value ? start.value : position.value
  const until = end.value
  const rate = duration.value / 14000
  const then = performance.now()
  emit('seek', from)
  timer.value = window.setInterval(() => {
    const next = from + Math.floor((performance.now() - then) * rate)
    if (next >= until) live()
    else emit('seek', next)
  }, 100)
}
watch(() => props.runs[0]?.key, pause)
onBeforeUnmount(pause)
</script>

<template>
  <div v-if="runs.length" class="box trace" :class="{ expanded }"
    :role="expanded ? 'dialog' : undefined" :aria-modal="expanded || undefined"
    :aria-label="expanded ? ui.graphDialog : undefined" @keydown.tab="trapFocus">
    <div class="topbar row between">
      <h3>{{ mode === 'graph' ? ui.handoffs : ui.execution }}</h3>
      <div v-if="mode === 'graph'" class="legend">
        <span class="row"><i /> {{ ui.selected }}</span>
        <span class="row"><i class="dotted" /> {{ cursor === null ? ui.running : ui.inRange }}</span>
        <span v-if="hasEstimate" class="row"><i class="dotted probable" /> {{ ui.probable }}</span>
        <span class="row"><Icon name="check-circle-fill" /> {{ ui.done }}</span>
      </div>
      <small v-else>{{ ui.timelineHint }}</small>
      <div v-if="mode === 'graph'" class="row graph-controls">
        <div class="zoom" role="group" :aria-label="ui.graphLayout">
          <button :aria-label="ui.horizontal" :title="ui.leftRight" :aria-pressed="!vertical"
            @click="vertical = false"><Icon name="arrow-right" /></button>
          <button :aria-label="ui.vertical" :title="ui.topDown" :aria-pressed="vertical"
            @click="vertical = true"><Icon name="arrow-down" /></button>
        </div>
        <div class="zoom" role="group" :aria-label="ui.graphZoom">
          <button :aria-label="ui.zoomOut" :title="ui.zoomOut" :disabled="zoom <= minimum"
            @click="setZoom(zoom / 1.25)">−</button>
          <button class="percent" :aria-label="ui.resetZoom" :title="ui.zoomOriginal"
            @click="setZoom(1)">{{ zoom < .01 ? '<1' : Math.round(zoom * 100) }}%</button>
          <button :aria-label="ui.zoomIn" :title="ui.zoomIn" :disabled="zoom >= maximum"
            @click="setZoom(zoom * 1.25)">+</button>
          <button class="fit" :aria-label="ui.fitGraph" :title="ui.centerGraph" :aria-pressed="manualZoom === null"
            @click="setZoom(null)">{{ ui.fit }}</button>
        </div>
        <button ref="expandButton" class="expand" :aria-label="expanded ? ui.exitFullscreen : ui.fullscreen"
          :title="expanded ? ui.exitFullscreen + ' (Esc)' : ui.fullscreen" @click="emit('expand', !expanded)">
          <Icon :name="expanded ? 'screen-normal' : 'screen-full'" />
        </button>
      </div>
    </div>

    <div ref="viewport" class="viewport" :class="{ board: mode === 'graph', dragging: drag }"
      :style="mode === 'graph' ? {
        height: expanded ? undefined : boardHeight + 'px',
        backgroundPosition: shiftX + 'px ' + shiftY + 'px',
      } : undefined"
      :tabindex="mode === 'graph' ? 0 : undefined" :aria-label="mode === 'graph' ? ui.graphArea : undefined"
      @scroll.passive="measureScroll" @keydown.left.self.prevent="scrollToX(scrollLeft - 64)"
      @keydown.right.self.prevent="scrollToX(scrollLeft + 64)"
      @wheel="wheel" @gesturestart="gesture" @gesturechange="gesture" @gestureend="gesture"
      @pointerdown="beginPan" @pointermove="pan" @pointerup="drag = null" @pointercancel="drag = null"
      @lostpointercapture="drag = null">
      <div v-if="mode === 'graph'" class="frame" :style="{ width: width * zoom + 'px', height: height * zoom + 'px' }">
        <div ref="canvas" class="canvas" :style="{
          width: width + 'px',
          height: height + 'px',
          transform: `translate(${shiftX}px, ${shiftY}px) translate(-50%, -50%) scale(${zoom})`,
        }">
          <div v-for="band in bands" :key="band.key" class="group-band" aria-hidden="true"
            :data-band="band.key" :style="band.style" />
          <svg class="wires" :viewBox="`0 0 ${graph.columns * 100} ${graph.rows * 100}`"
            preserveAspectRatio="none" aria-hidden="true">
            <path v-for="{ run, path } in graph.edges" :key="run.key" :d="path" vector-effect="non-scaling-stroke"
              :class="{
                future: state(run) === 'future',
                bright: run.key === selected || state(run) === 'running',
                flow: state(run) === 'running',
                probable: run.evidence === 'probable',
              }" />
          </svg>
          <template v-for="{ run, group, style, stats } in cards" :key="run.key">
            <div v-if="group" class="node node-group" role="group" :style="style" :data-group="group.key"
              :aria-expanded="group.page > 0" :aria-label="group.label + ', ' + ui.runCount + ' ' + group.count">
              <span class="row">
                <Icon name="workflow" />
                <b :title="group.label">{{ group.label }}</b>
                <span class="end count" :title="ui.runs + ' ' + num(group.count)">× {{ num(group.count) }}</span>
              </span>
              <small :class="{ warn: group.evidence === 'probable' }">
                {{ group.evidence ? origins[group.evidence] : ui.unknownLink }}
              </small>
              <small :title="ui.groupTokens + ' · ' + num(group.tokens)">
                {{ ui.tokens }} · {{ group.tokens == null ? '—' : formats.compact.format(group.tokens) }}
              </small>
              <div class="group-actions">
                <button class="group-toggle" :aria-expanded="group.page > 0"
                  :aria-label="(group.page ? ui.collapse + ' ' : ui.expand + ' ') + group.label"
                  @click="showPage(group, group.page ? 0 : 1, $event)">
                  {{ group.page ? ui.collapse : ui.expand }}
                </button>
                <template v-if="group.page && group.pages > 1">
                  <button :disabled="group.page === 1" :aria-label="ui.previousPage + ' ' + group.label"
                    @click="showPage(group, group.page - 1, $event)"><Icon name="chevron-left" /></button>
                  <span>{{ group.page }}/{{ group.pages }}</span>
                  <button :disabled="group.page === group.pages" :aria-label="ui.nextPage + ' ' + group.label"
                    @click="showPage(group, group.page + 1, $event)"><Icon name="chevron-right" /></button>
                </template>
              </div>
            </div>
            <button v-else class="node" :data-key="run.key" :style="style"
              :class="{ sel: run.key === selected, wait: state(run) === 'future' }"
              :aria-pressed="run.key === selected" :title="stats?.title ?? describe(run)" @click="emit('select', run.key)">
              <span class="row">
                <SourceIcon :run="run" />
                <b>{{ label(run) }}</b>
                <span v-if="stats && stats.used !== null" class="usage" :aria-label="ui.context + ' ' + stats.used + '%'">
                  <i :style="{ '--used': Math.min(100, stats.used) + '%' }" />{{ stats.used }}%
                </span>
                <span class="end"><StateDot :state="state(run)" /></span>
              </span>
              <small>{{ run.title }}</small>
              <span v-if="stats" class="node-metrics">
                <span class="model">
                  <span class="model-badge" :title="stats.model" :class="{ known: stats.hue !== null }"
                    :style="{ '--hue': stats.hue ?? undefined }">{{ stats.model }}</span>
                  <span class="effort-badge" :title="'Effort · ' + stats.effort" :class="{ known: stats.level >= 0 }"
                    :style="{ '--level': stats.level }">{{ stats.effort }}</span>
                </span>
                <span class="row between">
                  <span class="elapsed"><Icon name="clock" />{{ stats.duration }}</span>
                  <span>{{ stats.tokens }}</span>
                </span>
              </span>
              <span v-else class="node-metrics">{{ ui.future }}</span>
            </button>
          </template>
        </div>
      </div>

      <template v-else>
        <div v-for="run in runs" :key="run.key" class="tline" :title="describe(run)">
          <button class="tree" :class="{ sel: run.key === selected }" :aria-pressed="run.key === selected"
            @click="emit('select', run.key)">
            <StateDot :state="state(run)" />
            <span class="short">{{ label(run) }}</span>
          </button>
          <div class="lane">
            <button v-if="position >= run.created" class="span" :class="{ selected: run.key === selected }"
              :aria-label="describe(run)" :style="{ left: percent(run.created - start), width: percent(elapsed(run)) }"
              @click="emit('select', run.key)" />
            <div class="cursor" :style="{ left: percent(position - start) }" />
          </div>
          <small>{{ position >= run.created ? fmtDuration(elapsed(run)) : '—' }}</small>
        </div>
      </template>
    </div>

    <div class="row play">
      <button id="play" class="btn" :aria-label="timer === null ? ui.play : ui.pause"
        :disabled="!duration" @click="play">
        <Icon :name="timer === null ? 'play' : 'stop'" />
      </button>
      <b>{{ time(position) }}</b>
      <input type="range" min="0" step="any" :max="duration" :value="position - start" :disabled="!duration"
        :aria-label="ui.time" :aria-valuetext="time(position)" @pointerdown="pause" @input="scrub">
      <small>{{ time(end) }}</small>
      <button @click="live"><Icon name="skip" /> {{ ui.toEnd }}</button>
    </div>
    <small v-if="mode === 'graph' && cursor !== null" class="replay-note">
      {{ ui.replayHint }}
    </small>
    <div v-if="scrollLimit > 0" class="scroll-strip">
      <input type="range" min="0" :max="scrollLimit" :value="scrollLeft" :aria-label="ui.scrollGraph"
        :aria-valuetext="Math.round(scrollLeft * 100 / scrollLimit) + '%'"
        :style="{ '--thumb': 100 * available / (available + scrollLimit) + '%' }"
        @input="scrollToX(($event.target as HTMLInputElement).valueAsNumber)">
    </div>
  </div>
</template>

<style scoped>
.trace { container-type: inline-size; display: flex; flex-direction: column }
.trace.expanded { position: fixed; inset: 0; z-index: 2000; border: 0; border-radius: 0; background: var(--paper) }
.expanded .board { flex: 1 1 0; max-height: none; min-height: 0 }
.graph-controls { flex-wrap: nowrap; gap: 7px }
.expand { padding: 5px 6px; border: 1px solid var(--border); background: var(--paper) }
.topbar, .legend { flex-wrap: wrap }
.zoom { display: flex; align-items: center; border: 1px solid var(--border); border-radius: 6px; background: var(--paper) }
.zoom button { font-size: 16px; height: 26px; min-width: 28px; padding: 0 7px }
.zoom button:disabled { opacity: .4; cursor: default }
.zoom .percent { font-size: 12px; width: 52px }
.zoom .fit { font-size: 12px; border-left: 1px solid var(--border); border-radius: 0 5px 5px 0; padding-inline: 10px }
.zoom [aria-pressed="true"] { color: var(--blue); background: var(--soft) }
.zoom [aria-pressed="true"] :deep(.v) { color: inherit }
@container (max-width: 900px) {
  .legend { order: 1; width: 100%; gap: 12px }
}
.legend i { border-color: var(--blue) }
.legend .probable { border-color: var(--orange) }
.wires .probable { stroke: var(--orange); stroke-dasharray: 4 4 }
.viewport { overflow: auto; max-height: 420px; height: auto; overscroll-behavior: contain }
.board {
  display: flex; overflow-x: hidden; overflow-anchor: none; user-select: none; -webkit-user-select: none;
  cursor: grab; touch-action: none; background-attachment: local;
}
.board:focus-visible { outline: 2px solid var(--blue); outline-offset: -2px }
.play, .replay-note { order: 1 }
.scroll-strip { display: flex; align-items: center; padding: 0 7px; background: var(--bg) }
.scroll-strip input { appearance: none; -webkit-appearance: none; flex: 1; height: 9px; margin: 4px 0; background: var(--line); cursor: ew-resize }
.scroll-strip input::-webkit-slider-thumb { -webkit-appearance: none; width: clamp(28px, var(--thumb), 96%); height: 9px; border-radius: 5px; background: var(--muted) }
.scroll-strip input:focus-visible { outline: 2px solid var(--blue); outline-offset: 1px }
.dragging { cursor: grabbing }
.frame { position: relative; flex: none; min-width: 100%; min-height: 100%; overflow: clip }
.canvas { position: absolute; left: 50%; top: 50% }
.node { container-type: inline-size; display: flex; flex-direction: column; align-items: stretch; justify-content: flex-start; gap: 0; padding: 9px }
.node b, .model-badge, .effort-badge, .elapsed { overflow: hidden; text-overflow: ellipsis }
.node .row { flex-wrap: nowrap }
.node .end { display: flex; padding-right: 2px }
.node small { margin-top: 3px }
.node-group { white-space: nowrap; border-style: dashed; box-shadow: 0 3px 0 -1px var(--bg), 0 3px 0 var(--border), 0 6px 0 -1px var(--bg), 0 6px 0 var(--border) }
.group-band {
  position: absolute;
  pointer-events: none;
  border-radius: 14px;
  background: color-mix(in srgb, var(--blue) 10%, var(--paper));
  border: 1px solid color-mix(in srgb, var(--blue) 48%, var(--paper));
}
.node-group[aria-expanded="true"] { border: 1px solid var(--blue); box-shadow: none }
.node-group .count { color: var(--muted); font-size: 12px }
.node-group small { line-height: 16px }
.group-actions { display: flex; align-items: center; gap: 2px; margin-top: auto; font-size: 11px; color: var(--muted) }
.group-actions button { min-width: 20px; height: 23px; padding: 0 }
.group-actions .group-toggle { margin-right: auto; padding: 0 5px; background: var(--soft); color: var(--blue); font-weight: 550 }
.group-actions .group-toggle:hover { text-decoration: underline }
.node-metrics { display: grid; grid-template-columns: minmax(0, 1fr); gap: 3px; margin-top: 7px; padding-top: 6px; border-top: 1px solid var(--line); font-size: 12px; line-height: 16px; color: var(--muted) }
.node-metrics .row { gap: 5px }
.model { display: flex; align-items: center; gap: 5px }
.model-badge, .effort-badge { border-radius: 4px; background: var(--sub); padding: 1px 6px; font-size: 11px; font-weight: 550 }
.effort-badge { flex: none; max-width: 42% }
.model-badge.known {
  --accent: hsl(var(--hue) 78% 52%);
  background: color-mix(in srgb, var(--accent) 14%, var(--paper));
  color: color-mix(in srgb, var(--accent) 37%, var(--ink));
}
.effort-badge.known {
  --accent: hsl(33 calc(10% + var(--level) * 14%) 52%);
  background: color-mix(in srgb, var(--accent) calc(8% + var(--level) * 4%), var(--paper));
  color: color-mix(in srgb, var(--accent) 19%, var(--ink));
}
.usage, .elapsed { display: inline-flex; gap: 4px; align-items: center }
.usage { margin-left: auto; font-size: 11px; color: var(--muted) }
.usage + .end { margin-left: 0 }
.usage i { width: 10px; height: 10px; border-radius: 50%; background: conic-gradient(var(--blue) var(--used), var(--border) 0) }
.elapsed :deep(.v) { width: 12px; height: 12px }
.replay-note { display: block; padding: 0 15px 10px }
@container (max-width: 188px) {
  .node .row { gap: 4px }
  .model-badge, .effort-badge { padding-inline: 4px }
  .node-metrics { font-size: 11px }
  .elapsed :deep(.v) { display: none }
}
.tline { grid-template-columns: minmax(110px, 154px) 1fr 94px }
.tline small { text-align: right }
.span { min-width: 3px }
.span.selected { background: var(--violet) }
.cursor { pointer-events: none }
.play input { height: 24px }
.play button:disabled { opacity: .5; cursor: default }
</style>
