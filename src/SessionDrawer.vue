<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ui } from './i18n'

const props = defineProps<{ projects: boolean }>()
const drawer = ref<HTMLElement>()
const available = ref(document.documentElement.clientWidth)
const minimum = 216
const limit = 520
const maximum = computed(() => Math.max(minimum, Math.min(limit, available.value - 700)))
const initial = computed(() => {
  if (available.value <= 1100) return props.projects ? 232 : 216
  return props.projects ? 328 : 264
})

const saved = Number(localStorage.getItem('drawerWidth'))
const preferred = ref(Number.isInteger(saved) && saved >= minimum && saved <= limit ? saved : null)
const drag = ref<{ id: number, x: number, start: number, current: number } | null>(null)
const clamp = (value: number) => Math.min(maximum.value, Math.max(minimum, Math.round(value)))
const width = computed(() => clamp(drag.value?.current ?? preferred.value ?? initial.value))

// A narrow window temporarily limits the width without overwriting the user's preference.
watch(drawer, (panel, _, onCleanup) => {
  const layout = panel?.parentElement
  if (!layout) return

  const measure = () => { available.value = layout.clientWidth }
  const observer = new ResizeObserver(measure)
  observer.observe(layout)
  measure()
  onCleanup(() => observer.disconnect())
}, { flush: 'post' })

function save(value: number | null) {
  preferred.value = value
  if (value === null) localStorage.removeItem('drawerWidth')
  else localStorage.setItem('drawerWidth', String(value))
}

function begin(event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary || drag.value) return

  // WebKit can select text across both panes once the pointer leaves the handle.
  event.preventDefault()
  const handle = event.currentTarget as HTMLElement
  handle.focus({ preventScroll: true })
  handle.setPointerCapture(event.pointerId)
  drag.value = { id: event.pointerId, x: event.clientX, start: width.value, current: width.value }
}

function move(event: PointerEvent) {
  const active = drag.value
  if (active?.id === event.pointerId) active.current = active.start + event.clientX - active.x
}

function end(event: PointerEvent) {
  if (drag.value?.id !== event.pointerId) return
  if (event.type === 'pointerup') {
    move(event)
    if (width.value !== drag.value.start) save(width.value)
  }
  drag.value = null
}

function adjust(event: KeyboardEvent) {
  if (event.ctrlKey || event.metaKey || event.altKey || drag.value) return

  const step = event.shiftKey ? 48 : 16
  let next: number | null
  switch (event.key) {
    case 'ArrowLeft': next = clamp(width.value - step); break
    case 'ArrowRight': next = clamp(width.value + step); break
    case 'Home': next = minimum; break
    case 'End': next = maximum.value; break
    case 'Enter': case '0': next = null; break
    default: return
  }

  // A no-op at the window limit must not replace a wider saved preference.
  if (next !== width.value) save(next)
  event.preventDefault()
}
</script>

<template>
  <div ref="drawer" class="drawer" :style="{ width: width + 'px' }">
    <slot />
    <div role="separator" aria-orientation="vertical" aria-controls="session-list" tabindex="0"
      :aria-label="ui.drawerWidth" :title="ui.resizeHint" :aria-valuenow="width"
      :aria-valuemin="minimum" :aria-valuemax="maximum" class="divider" :class="{ dragging: drag }"
      @pointerdown="begin" @pointermove="move" @pointerup="end" @pointercancel="end" @lostpointercapture="end"
      @dblclick="save(null)" @keydown="adjust">
      <span v-if="drag">{{ width }} px</span>
    </div>
  </div>
</template>

<style scoped>
.drawer {
  position: sticky; top: 46px; height: calc(100vh - 46px); min-width: 0;
  display: flex; flex-direction: column; container-type: inline-size; background: var(--paper);
}
.divider {
  position: absolute; inset: 0 -5px 0 auto; width: 10px; cursor: col-resize;
  touch-action: none; user-select: none; -webkit-user-select: none; outline: none;
}
.divider::before, .divider::after { content: ''; position: absolute; background: var(--border) }
.divider::before { inset: 0 auto 0 4px; width: 1px }
.divider::after {
  top: calc(50% - 17px); left: 3px; width: 4px; height: 34px;
  border-radius: 4px; box-shadow: 0 0 0 2px var(--paper);
}
.divider:is(:hover, :focus-visible, .dragging)::before,
.divider:is(:hover, :focus-visible, .dragging)::after { background: var(--blue) }
.divider span {
  position: absolute; top: calc(50% - 13px); left: 17px; pointer-events: none;
  background: var(--ink); color: var(--paper); padding: 4px 8px; border-radius: 6px;
  font-size: 12px; line-height: 18px; white-space: nowrap;
}
@media (max-width: 920px) { .drawer { display: none } }
</style>
