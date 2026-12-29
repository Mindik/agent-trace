import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { quasar, transformAssetUrls } from '@quasar/vite-plugin'
import octicons from '@primer/octicons'

// Expose only path data for the icons used in the app.
const names = [
  'plus', 'pencil', 'person', 'briefcase', 'code', 'check', 'trash',
  'alert', 'arrow-right', 'archive', 'check-circle-fill', 'check-circle', 'chevron-down',
  'chevron-right', 'chevron-left', 'clock', 'comment', 'device-desktop', 'file-directory',
  'gear', 'globe', 'git-branch', 'graph', 'history', 'inbox', 'info', 'issue-opened', 'link', 'list-unordered',
  'pin', 'file-directory-fill',
  'lock', 'moon', 'pause', 'play', 'pulse', 'repo', 'search', 'skip', 'stop',
  'screen-full', 'screen-normal', 'arrow-down', 'sun', 'sync', 'terminal', 'workflow', 'x', 'x-circle-fill', 'dot', 'hourglass', 'eye',
]
const icons = Object.fromEntries(names.map(name => [
  name, Array.from(octicons[name].toSVG().matchAll(/ d="([^"]+)"/g), match => match[1]),
]))

export default defineConfig({
  base: './',
  plugins: [vue({ template: { transformAssetUrls } }), quasar()],
  define: { __OCTICONS__: JSON.stringify(icons) },
  build: { target: ['es2022', 'safari15.4'] },
})
