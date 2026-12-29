import { ref, watch } from 'vue'
import type { Source } from './model'

const stores = {
  pinnedProjects: localStorage,
  pinnedTasks: localStorage,
  openProjects: sessionStorage,
  inactiveProjects: sessionStorage,
}

function read(storage: Storage, key: string): string[] | undefined {
  try {
    const data = JSON.parse(storage.getItem(key) ?? 'null')
    if (Array.isArray(data)) return data.filter(item => typeof item === 'string')
  } catch {
    // Ignore a malformed preference without blocking the sidebar.
  }
}

// Keep paths and arbitrary text out of storage even for untrusted profiles.
function opaque(key: string) {
  return key.length <= 512 && /^[\w.:-]*$/.test(key)
}

export function drawerKeys(name: keyof typeof stores, demo: boolean, fallback: string[] = []) {
  const storage = demo ? sessionStorage : stores[name]
  const key = demo ? 'demo.' + name : name
  const values = ref(new Set(read(storage, key) ?? fallback))

  watch(values, set => storage.setItem(key, JSON.stringify([...set].filter(opaque))), { deep: true })
  return values
}

// Called only after a successful snapshot. Disabled sources still own their pins.
export function retainDrawerSources(sources: Source[]) {
  const ids = new Set(sources.map(source => source.id))
  for (const [name, storage] of Object.entries(stores)) {
    const keys = read(storage, name)
    if (!keys) continue

    const kept = keys.filter(key => key === '' ? ids.size > 0 : opaque(key) && ids.has(key.split(':', 1)[0]!))
    if (kept.length === keys.length) continue

    if (kept.length) storage.setItem(name, JSON.stringify(kept))
    else storage.removeItem(name)
  }
}
