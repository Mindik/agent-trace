import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { nextTick, onUnmounted, ref } from 'vue'

// Keep a usable window-sized graph even in WebViews without native fullscreen.
// Leave an already fullscreen desktop in its original state on exit.
export function useGraphWindow() {
  const expanded = ref(false)
  let originalFocus: HTMLElement | null = null
  let ownsFullscreen = false
  let pending = Promise.resolve()

  function expand(value: boolean) {
    if (expanded.value === value) return
    expanded.value = value
    document.body.classList.toggle('graph-open', value)
    if (value) originalFocus = document.activeElement as HTMLElement | null
    void nextTick(() => {
      const target = expanded.value
        ? document.querySelector<HTMLElement>('.trace .expand') : originalFocus
      target?.focus({ preventScroll: true })
    })

    pending = pending.then(async () => {
      if (!isTauri()) return
      const app = getCurrentWindow()
      if (value && !await app.isFullscreen()) {
        await app.setFullscreen(true)
        ownsFullscreen = true
      } else if (!value && ownsFullscreen) {
        ownsFullscreen = false
        if (await app.isFullscreen()) await app.setFullscreen(false)
      }
    }).catch(() => { ownsFullscreen = false })
  }
  onUnmounted(() => expand(false))
  return { expanded, expand }
}
