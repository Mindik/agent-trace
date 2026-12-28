import { readdir } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright-core'

const dist = new URL('../dist/', import.meta.url)
const origin = 'http://agent-trace.invalid/'

// Serve only files in the release build. Do not start a server or allow network requests.
export async function openApp(context, init, fixture, locale = 'ru-RU') {
  const files = new Map([[origin, new URL('index.html', dist)]])
  for (const asset of await readdir(new URL('assets/', dist))) {
    files.set(origin + 'assets/' + asset, new URL('assets/' + asset, dist))
  }

  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined })
  context.after(() => browser.close())
  const page = await browser.newPage({ locale, viewport: { width: 1340, height: 850 }, serviceWorkers: 'block' })
  const errors = []
  page.setDefaultTimeout(5000)
  page.on('pageerror', err => errors.push(err.message))
  await page.route('**/*', route => {
    const file = files.get(route.request().url())
    if (file) return route.fulfill({ path: fileURLToPath(file) })
    errors.push('Запрос за пределы сборки')
    return route.abort()
  })
  if (init) await page.addInitScript(init, fixture)
  await page.goto(origin)

  async function wheel(modifier, delta) {
    await page.locator('.board').hover()
    await page.keyboard.down(modifier)
    try {
      await page.mouse.wheel(0, delta)
    } finally {
      await page.keyboard.up(modifier)
    }
  }

  return {
    page, errors,
    button: name => page.getByRole('button', { name, exact: true }).click(),
    nameProfile: value => page.getByRole('textbox', { name: 'Имя', exact: true }).fill(value),
    language: (name, value) => page.getByRole('combobox', { name }).selectOption(value),
    section: name => page.getByRole('navigation').getByRole('button', { name, exact: true }).click(),
    groupAction: (group, action) => group.getByRole('button', { name: action }).click(),
    pick: key => page.locator('.node[data-key="' + key + '"]').click(),
    command: () => page.locator('.event summary').first().click(),
    seek: seconds => page.getByRole('slider', { name: 'Время', exact: true }).evaluate((slider, seconds) => {
      slider.value = String(seconds * 1000)
      slider.dispatchEvent(new Event('input', { bubbles: true }))
    }, seconds),
    zoomWheel: () => wheel('Control', -90),
    scrollWheel: () => wheel('Shift', 130),
    horizontal: key => page.getByRole('slider', { name: 'Горизонтальная прокрутка графа' }).press(key),
    escape: () => page.keyboard.press('Escape'),
    pinch: () => page.locator('.board').evaluate(board => {
      // WebKit exposes pinch as gesture events. Chromium can exercise the handlers only.
      const { x, y, width, height } = board.getBoundingClientRect()
      for (const type of ['gesturestart', 'gesturechange', 'gestureend']) {
        const event = new Event(type, { bubbles: true, cancelable: true })
        Object.assign(event, {
          scale: type === 'gesturestart' ? 1 : 1.4, clientX: x + width / 2, clientY: y + height / 2,
        })
        board.dispatchEvent(event)
      }
    }),
    async search(text) {
      await page.keyboard.press('Control+KeyK')
      const input = page.getByRole('searchbox')
      await input.fill(text)
      await input.press('Enter')
    },
  }
}

// Simulate the native profile store and picker without granting the page filesystem access.
export function fakeProfile(fixture) {
  const run = {
    key: 'Desktop:demo', profile_id: 'Desktop', profile: 'Desktop', source: 'desktop', cwd: '/example', mode: 'read-only',
    title: 'Проверка обновления', parent: null, archived: false, tokens: 321, turn: null,
    created: Date.now() - 15000, updated: Date.now(), model: null, effort: null,
  }
  const primary = {
    id: 'Desktop', name: 'Desktop', directory: '/example', state: 'ready', icon: 'device-desktop', color: 'blue',
  }
  const initial = fixture?.picks ? [] : [primary]
  let runs = [run]
  if (fixture === 'wide') {
    initial.push({ id: 'codex2', name: 'codex2', directory: '/cli', state: 'ready', icon: 'terminal', color: 'purple' })
    // One root with 130 probable CLI launches, 3 confirmed launches, and 60 native agents.
    const now = Date.now()
    const roles = ['scout', 'builder', 'reviewer', 'test-writer']
    Object.assign(run, {
      title: 'Проверка релиза', created: now - 900_000, model: 'gpt-6', effort: 'high',
      tokens: 40320, turn: { status: 'inProgress', started: now - 120_000, ended: null },
    })
    for (let i = 0; i < 193; i++) {
      const cli = i < 133
      const role = cli ? null : roles[i % 4]
      const profile = cli ? 'codex2' : 'Desktop'
      const evidence = i < 130 ? 'probable' : cli ? 'id' : 'native'
      const started = run.created + (i + 1) * 4000
      const status = i === 191 ? 'inProgress' : i === 192 ? 'failed' : 'completed'
      const ended = status === 'inProgress' ? null : started + 76000
      const title = i === 191 ? 'Нагрузочный тест' : i === 192 ? 'Проверка миграции' : 'Сценарий ' + (i + 1)
      runs.push({
        ...run, title, role, profile, profile_id: profile, evidence, parent: run.key, source: cli ? 'exec' : 'agent',
        key: profile + ':' + i, agent_path: cli ? '/root' : '/root/' + role + i,
        created: started, updated: ended ?? now, turn: { started, ended, status, duration: ended && ended - started },
        model: cli ? 'gpt-6' : 'gpt-5.4', effort: cli ? 'high' : 'medium', tokens: 9000 + i * 57,
      })
    }
  }

  let revision = 0
  let extra = false
  let pending
  // Only the test double writes this key. It survives a page reload, like preferences in Rust.
  const sources = JSON.parse(sessionStorage.getItem('mock-sources')) ?? initial
  const calls = []
  window.profileCalls = calls
  window.detailCalls = 0
  const active = r => sources.some(s => s.id === r.profile_id && s.state !== 'disabled')

  function snapshot() {
    if (fixture?.picks) {
      runs = sources.map(({ id, name }) => ({ ...run, key: id + ':demo', profile_id: id, profile: name }))
    }
    return structuredClone({ revision: ++revision, runs: runs.filter(active), sources })
  }

  window.isTauri = true
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args = {}) {
      if (command === 'snapshot') {
        if ('disabled' in args) throw Error('Список источников хранится в приложении')
        if (revision && !args.force && args.previous === revision) return null
        extra ||= args.force
        if (Array.isArray(fixture)) {
          const frame = fixture[Math.min(revision, fixture.length - 1)]
          runs = frame.map(session => ({ ...run, ...session }))
        }
        return snapshot()
      }
      if (command === 'pick_profile') {
        calls.push({ command, args })
        const index = Number(sessionStorage.getItem('mock-pick'))
        const path = fixture.picks[index]
        sessionStorage.setItem('mock-pick', index + 1)
        if (fixture.delayPicker) await new Promise(resolve => { window.completePicker = resolve })
        if (path === null) return null
        if (!path.startsWith('/')) throw path
        pending = { directory: path, ticket: 'ticket-' + (index + 1) }
        return { ...pending }
      }
      if (command === 'discard_profile') {
        calls.push({ command, args })
        pending = undefined
        return
      }
      if (command === 'update_profile') {
        calls.push({ command, args: JSON.parse(JSON.stringify(args)) })
        const { kind, id, ticket, name, icon, color, enabled } = args.change
        if (kind === 'add' && pending && ticket === pending.ticket) {
          sources.push({ id: 'source-' + ticket, name, icon, color, directory: pending.directory, state: 'ready' })
          pending = undefined
        } else {
          const source = sources.find(item => item.id === id)
          if (!source) throw Error('Неизвестный источник')
          if (kind === 'enable') source.state = enabled ? 'ready' : 'disabled'
          else if (kind === 'edit') Object.assign(source, { name, icon, color })
          else if (kind === 'remove') sources.splice(sources.indexOf(source), 1)
          else throw Error('Неожиданное изменение источника')
        }
        sessionStorage.setItem('mock-sources', JSON.stringify(sources))
        return snapshot()
      }
      if (command === 'metrics') {
        return Object.fromEntries(runs.filter(r => active(r) && args.keys.includes(r.key))
          .map(r => [r.key, { settings: [], context: null }]))
      }
      const target = runs.find(r => r.key === args.key)
      if (command !== 'detail' || !target || !active(target)) throw Error('Неожиданный запрос')
      window.detailCalls++
      if (fixture === 'paged') {
        const older = args.before === 2
        const ordinal = older ? 1 : 2
        return {
          settings: [], context: null, available: true, more: !older, handoffs: [],
          events: [{
            kind: 'user', ordinal, id: 'event-' + ordinal, at: target.created + (older ? 1000 : 10000),
            text: older ? 'Первое событие' : 'Последнее событие',
          }],
        }
      }
      const texts = [fixture === 'wide' ? target.title : '<strong>Только текст</strong>']
      if (extra) texts.push('Новое событие')
      return {
        settings: [], context: null, available: true, more: false, handoffs: [],
        events: texts.map((text, i) => ({
          text, kind: 'user', at: target.created + i, ordinal: i, id: 'event-' + i,
        })),
      }
    },
  }
}
