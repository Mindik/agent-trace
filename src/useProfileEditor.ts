import { computed, reactive, ref, watch, type Ref } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { profileColors, type Appearance, type ProfileChange, type Source } from './model'
import { ui } from './i18n'

type Picked = { ticket: string; directory: string }
type Draft = Appearance & ({ kind: 'add' } & Picked | { kind: 'edit'; id: string; directory: string })

const errors = {
  missing: 'profileMissing', unavailable: 'profileUnavailable', duplicate: 'profileDuplicate',
  duplicate_name: 'profileDuplicateName', invalid: 'profileInvalid', picker: 'profilePicker',
  settings: 'profileSettings', changed: 'profileChanged',
} as const

function defaults(directory: string, sources: Source[]): Appearance {
  const leaf = directory.split(/[\\/]/).pop()?.replace(/^\.+/, '') || ''
  const base = !leaf || leaf === 'codex' || leaf.length > 40 || /[\r\n\t]/.test(leaf) ? 'Codex' : leaf
  let name = base
  for (let i = 2; sources.some(s => s.name.toLowerCase() === name.toLowerCase()); i++) {
    name = base + ' ' + i
  }
  const colors = Object.keys(profileColors) as Source['color'][]
  const color = colors.find(value => !sources.some(s => s.color === value)) ?? 'blue'
  return { name, icon: 'device-desktop', color }
}

export function useProfileEditor(
  sources: Ref<Source[]>, refreshing: Ref<boolean>, update: (change: ProfileChange) => Promise<void>,
) {
  const draft = ref<Draft>()
  const pending = ref(false)
  const confirming = ref(false)
  const error = ref<keyof typeof errors>()
  const message = computed(() => error.value ? ui.value[errors[error.value]] : '')
  const busy = computed(() => refreshing.value || pending.value)
  let generation = 0

  watch(() => draft.value?.name, () => {
    if (error.value === 'duplicate_name' || error.value === 'invalid') error.value = undefined
  })

  function clear() {
    error.value = undefined
    draft.value = undefined
    confirming.value = false
  }

  function cancel() {
    generation++
    if (draft.value?.kind === 'add') void invoke('discard_profile').catch(() => {})
    clear()
  }

  function edit(source: Source) {
    clear()
    const { id, name, directory, icon, color } = source
    draft.value = { kind: 'edit', id, name, directory, icon, color }
  }

  function report(reason: unknown, fallback: 'picker' | 'settings') {
    error.value = typeof reason === 'string' && Object.hasOwn(errors, reason)
      ? reason as keyof typeof errors : fallback
  }

  async function choose() {
    if (busy.value) return false
    const request = generation
    error.value = undefined
    pending.value = true
    try {
      if (!isTauri()) throw Error()
      const chosen = await invoke<Picked | null>('pick_profile')
      if (!chosen) return false
      if (request !== generation) {
        await invoke('discard_profile')
        return false
      }
      const current = draft.value
      draft.value = current?.kind === 'add' ? { ...current, ...chosen }
        : { kind: 'add', ...chosen, ...defaults(chosen.directory, sources.value) }
      return true
    } catch (reason) {
      if (request === generation) report(reason, 'picker')
      return false
    } finally {
      pending.value = false
    }
  }

  async function apply(change: ProfileChange) {
    if (busy.value) return false
    const request = generation
    pending.value = true
    error.value = undefined
    try {
      await update(change)
      if (request !== generation) return false
      clear()
      return true
    } catch (reason) {
      if (request === generation) report(reason, 'settings')
      return false
    } finally {
      pending.value = false
    }
  }

  async function save() {
    const current = draft.value
    if (!current || confirming.value) return false
    const name = current.name.trim()
    if (!name) {
      error.value = 'invalid'
      return false
    }
    if (sources.value.some(s => (current.kind !== 'edit' || s.id !== current.id)
      && s.name.toLowerCase() === name.toLowerCase())) {
      error.value = 'duplicate_name'
      return false
    }
    const appearance = { name, icon: current.icon, color: current.color }
    return apply(current.kind === 'add'
      ? { kind: 'add', ticket: current.ticket, ...appearance }
      : { kind: 'edit', id: current.id, ...appearance })
  }

  return reactive({ draft, message, busy, pending, confirming, choose, save, apply, edit, cancel })
}

export type ProfileEditor = ReturnType<typeof useProfileEditor>
