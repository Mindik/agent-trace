import { computed, onMounted, onUnmounted, ref, shallowRef, watch, type Ref } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { Detail, NodeMetrics, ProfileChange, Run, Snapshot } from './model'
import { historyRows } from './metrics'
import { demo } from './demo'
import { language } from './i18n'

export function useMonitor(activityActive: Ref<boolean>, graphActive: Ref<boolean>) {
  const snapshot = shallowRef<Snapshot>({ revision: 0, sources: [], runs: [] })
  const exampleStarted = ref<number | null>(null)
  const example = computed(() => exampleStarted.value == null ? null : demo(exampleStarted.value, language.value))
  const refreshing = ref(false)
  const error = ref('')
  const selected = ref('')
  const detail = shallowRef<Detail>()
  const loading = ref(false)
  const detailError = ref(false)
  const now = ref(Date.now())
  const showingDemo = computed(() => !!example.value)
  const sources = computed(() => example.value?.snapshot.sources ?? snapshot.value.sources)
  const runs = computed(() => example.value?.snapshot.runs ?? snapshot.value.runs)
  const tasks = computed(() => historyRows(runs.value).sort((a, b) =>
    b.updated - a.updated || a.root.key.localeCompare(b.root.key)))
  const current = computed(() => runs.value.find(r => r.key === selected.value))
  const task = computed(() => tasks.value.find(t => t.members.some(r => r.key === selected.value)))
  const visibleKeys = shallowRef<string[]>([])
  const measurements = shallowRef<Record<string, NodeMetrics>>({})
  const selectedMetrics = computed<NodeMetrics | undefined>(() => {
    if (!detail.value) return
    const { context, settings } = detail.value
    return { context, settings: settings.map(turn => ({ ...turn, cwd: null })) }
  })
  const metrics = computed<Record<string, NodeMetrics>>(() => {
    if (example.value) return example.value.details
    return selectedMetrics.value ? { ...measurements.value, [selected.value]: selectedMetrics.value } : measurements.value
  })
  let detailRequest = 0
  let pendingDetail = false

  // Only collect context for the open graph. Reuse unchanged participants
  // across polls and yield between batches so detail requests can run.
  const signature = (r: Run) => [r.updated, r.tokens, r.turn?.status, r.turn?.started, r.model, r.effort].join('/')
  const measured = new Map<string, string>()
  watch([task, graphActive, visibleKeys], async ([group, active, visible], _, onCleanup) => {
    let cancelled = false
    onCleanup(() => { cancelled = true })
    if (!active || !group || example.value || !isTauri()) {
      measured.clear()
      measurements.value = {}
      return
    }

    const keep: Record<string, NodeMetrics> = {}
    const missing: Run[] = []
    const keys = new Set(visible)
    for (const key of measured.keys()) if (!keys.has(key)) measured.delete(key)
    for (const run of group.members) {
      if (!keys.has(run.key)) continue
      // Keep the last reading on screen until its replacement arrives.
      if (measurements.value[run.key]) keep[run.key] = measurements.value[run.key]
      if (measured.get(run.key) !== signature(run)) missing.push(run)
    }
    measurements.value = keep

    for (let i = 0; i < missing.length; i += 12) {
      const batch = missing.slice(i, i + 12)
      try {
        const response = await invoke<Record<string, NodeMetrics>>('metrics', { keys: batch.map(r => r.key) })
        if (cancelled) return
        // A detail request may have filled the missing entry while this batch was in flight.
        const next = { ...measurements.value }
        for (const run of batch) {
          if (measured.get(run.key) === signature(run)) continue
          if (!response[run.key]) {
            delete next[run.key]
            measured.delete(run.key)
            continue
          }
          next[run.key] = response[run.key]
          measured.set(run.key, signature(run))
        }
        measurements.value = next
      } catch {
        // Keep the graph navigable if measurements are unavailable.
        return
      }
    }
  })

  function setDemo(active: boolean) {
    exampleStarted.value = active ? Date.now() : null
    selected.value = active ? 'codex2' : preferred()
  }

  watch(language, () => {
    if (example.value) detail.value = example.value.details[selected.value]
  })

  function preferred() {
    const match = tasks.value.find(t => !t.root.archived) ?? tasks.value[0]
    return match?.root.key ?? ''
  }

  async function loadDetail(older = false) {
    if (!older) pendingDetail = false
    const id = ++detailRequest
    const key = selected.value
    detailError.value = false
    if (!activityActive.value || !key || example.value) {
      loading.value = false
      if (activityActive.value) detail.value = example.value?.details[key]
      return
    }

    const run = current.value
    const prior = detail.value
    const before = older ? prior?.events[0]?.ordinal : undefined
    loading.value = true
    try {
      const result = await invoke<Detail | null>('detail', { key, before: before ?? null })
      if (id !== detailRequest) return
      if (!result) {
        detailError.value = true
        return
      }

      if (older && prior) {
        if (!result.available) {
          detailError.value = true
          return
        }
        detail.value = { ...prior, more: result.more, events: [...result.events, ...prior.events] }
      } else {
        // Keep loaded pages when live updates overlap the newest page.
        const first = result.events[0]?.ordinal
        if (prior && result.more && prior.events.some(e => e.ordinal === first)) {
          result.events = [...prior.events.filter(e => e.ordinal < first), ...result.events]
          result.more = prior.more
        }
        detail.value = result

        // A journal update alone does not change the session signature.
        if (run && run === current.value && graphActive.value && visibleKeys.value.includes(key) && selectedMetrics.value) {
          measured.set(key, signature(run))
          measurements.value = { ...measurements.value, [key]: selectedMetrics.value }
        }
      }
    } catch {
      if (id === detailRequest) detailError.value = true
    } finally {
      if (id === detailRequest) {
        loading.value = false
        if (pendingDetail) void loadDetail()
      }
    }
  }

  // Invalidate late responses on navigation, but keep loaded pages for the same session.
  watch([selected, activityActive], ([key], [previousKey]) => {
    if (key !== previousKey) detail.value = undefined
    void loadDetail()
  }, { flush: 'sync' })

  async function applySnapshot(fresh: Snapshot, force: boolean) {
    // A manual refresh also re-reads visible journals with unchanged SQLite fields.
    if (force) measured.clear()
    snapshot.value = fresh
    error.value = ''
    if (example.value) return
    if (!current.value) selected.value = preferred()
    else if (loading.value) pendingDetail = true
    else if (activityActive.value) await loadDetail()
  }

  async function refresh(force = false) {
    if (!isTauri() || refreshing.value || example.value) return
    refreshing.value = true
    try {
      const fresh = await invoke<Snapshot | null>('snapshot', {
        previous: snapshot.value.revision, force,
      })
      error.value = ''
      if (fresh) await applySnapshot(fresh, force)
    } catch (reason) {
      error.value = reason === 'settings' ? 'settings' : 'refresh'
    } finally {
      refreshing.value = false
    }
  }

  async function updateProfile(change: ProfileChange) {
    if (refreshing.value || example.value) throw Error()
    refreshing.value = true
    try {
      const fresh = await invoke<Snapshot>('update_profile', { change })
      await applySnapshot(fresh, true)
    } finally {
      refreshing.value = false
    }
  }

  let clock: number
  let poll: number
  function visible() {
    if (!document.hidden) void refresh()
  }
  onMounted(() => {
    // Earlier builds kept disabled directories in WebView storage.
    localStorage.removeItem('disabled')
    void refresh()
    clock = window.setInterval(() => { now.value = Date.now() }, 1000)
    poll = window.setInterval(visible, 5000)
    document.addEventListener('visibilitychange', visible)
  })
  onUnmounted(() => {
    clearInterval(clock)
    clearInterval(poll)
    document.removeEventListener('visibilitychange', visible)
  })

  return {
    snapshot, sources, selected, runs, tasks, current, task, loading, detail, now, metrics, visibleKeys,
    showingDemo, refreshing, detailError, error, updateProfile, setDemo, refresh, loadDetail,
  }
}
