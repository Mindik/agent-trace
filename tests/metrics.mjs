import assert from 'node:assert/strict'
import { test as scenario } from 'node:test'
import { openApp } from './browser.mjs'

// A rollout can change without altering any of the session fields in SQLite.
function journalProfile(mode) {
  const root = {
    key: 'Desktop:root', profile_id: 'Desktop', profile: 'Desktop', source: 'desktop', cwd: '/example', mode: 'read-only',
    title: 'Проверка журнала', parent: null, archived: false, tokens: 200, turn: null,
    created: Date.now() - 15000, updated: Date.now(), model: null, effort: null,
  }
  const child = { ...root, key: 'Desktop:child', parent: root.key, source: 'agent', title: 'Проверка ветки' }
  const sample = fresh => ({
    context: { used: fresh ? 75 : 25, limit: 100 },
    settings: [{
      at: root.created, ordinal: 1, cwd: null,
      model: fresh ? 'model-b' : 'model-a', effort: fresh ? 'high' : 'low',
    }],
  })

  let revision = 0
  const lateBatch = mode === 'late'
  window.metricReads = 0
  window.isTauri = true
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args) {
      if (command === 'snapshot') {
        if (revision && !args.force && !window.changed) return null
        window.changed = false
        if (mode === 'updated' && revision) child.updated++
        return { revision: ++revision, runs: [{ ...root }, { ...child }], sources: [
          { id: root.profile_id, name: root.profile, icon: 'device-desktop', color: 'blue', directory: '/example', state: 'ready' },
        ] }
      }
      if (command === 'metrics') {
        window.metricReads++
        const values = Object.fromEntries(args.keys.map(key => [key, sample(revision > 1)]))
        if (lateBatch || (mode === 'updated' && revision > 1)) {
          await new Promise(resolve => { window.finishBatch = resolve })
        }
        return values
      }
      if (command === 'detail') {
        const value = sample(revision > 1 || (lateBatch && args.key === child.key))
        value.settings[0].cwd = '/example/current'
        if (mode === 'directory') {
          value.settings = [
            { ...value.settings[0], at: root.created + 4000, cwd: null },
            { ...value.settings[0], at: root.created + 8000, ordinal: 2 },
          ]
        }
        if (mode === 'legacy') value.settings = []
        return { ...value, available: true, events: [], handoffs: [], more: false }
      }
      throw Error('Неожиданный запрос')
    },
  }
}

scenario('Перемотка не подставляет текущий каталог до первого хода и в ход без каталога', async context => {
  const app = await openApp(context, journalProfile, 'directory')
  const path = app.page.locator('.meta .mono')
  assert.equal(await path.innerText(), '/example/current')
  for (const seconds of [6, 2]) {
    await app.seek(seconds)
    assert.equal(await path.innerText(), '—')
    assert.equal(await path.getAttribute('title'), '')
  }
  await app.seek(10)
  assert.equal(await path.innerText(), '/example/current')
  assert.deepEqual(app.errors, [])
})

scenario('Каталог из метаданных доступен только в конце сессии без истории настроек', async context => {
  const app = await openApp(context, journalProfile, 'legacy')
  const path = app.page.locator('.meta .mono')
  assert.equal(await path.innerText(), '/example')
  await app.seek(2)
  assert.equal(await path.innerText(), '—')
  await app.button('К концу')
  assert.equal(await path.innerText(), '/example')
  assert.deepEqual(app.errors, [])
})

async function checkUpdated(card) {
  assert.equal(await card.locator('.model-badge').innerText(), 'model-b')
  assert.equal(await card.locator('.effort-badge').innerText(), 'high')
  assert.equal(await card.locator('.usage').innerText(), '75%')
}

scenario('Смена узла после обновления журнала сохраняет модель, effort и контекст', async context => {
  const app = await openApp(context, journalProfile, 'journal')
  const root = app.page.locator('.node[data-key="Desktop:root"]')
  await app.page.locator('.node[data-key="Desktop:child"] .usage').waitFor()
  assert.equal(await root.locator('.usage').innerText(), '25%')
  const reads = await app.page.evaluate(() => window.metricReads)

  await app.page.evaluate(() => {
    window.changed = true
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await root.getByText('model-b', { exact: true }).waitFor()
  await checkUpdated(root)
  await app.pick('Desktop:child')
  await checkUpdated(root)
  assert.equal(await app.page.evaluate(() => window.metricReads), reads)
  assert.deepEqual(app.errors, [])
})

scenario('Поздний ответ с метриками графа не затирает свежий замер выбранного узла', async context => {
  const app = await openApp(context, journalProfile, 'late')
  const child = app.page.locator('.node[data-key="Desktop:child"]')
  await app.page.waitForFunction(() => !!window.finishBatch)
  await app.pick('Desktop:child')
  await checkUpdated(child)

  await app.page.evaluate(() => window.finishBatch())
  await app.pick('Desktop:root')
  await checkUpdated(child)
  assert.deepEqual(app.errors, [])
})

scenario('Принудительное обновление перечитывает видимый журнал до выбора узла', async context => {
  const app = await openApp(context, journalProfile, 'journal')
  const child = app.page.locator('.node[data-key="Desktop:child"]')
  await child.getByText('model-a', { exact: true }).waitFor()
  await app.button('Обновить')
  await checkUpdated(child)
  assert.deepEqual(app.errors, [])
})

scenario('При задержке измерений карточка сохраняет предыдущие показатели до получения новых', async context => {
  const app = await openApp(context, journalProfile, 'updated')
  const child = app.page.locator('.node[data-key="Desktop:child"]')
  await child.getByText('model-a', { exact: true }).waitFor()
  await app.button('Обновить')
  await app.page.waitForFunction(() => !!window.finishBatch)
  assert.equal(await child.locator('.model-badge').innerText(), 'model-a')
  assert.equal(await child.locator('.usage').innerText(), '25%')

  await app.page.evaluate(() => window.finishBatch())
  await child.getByText('model-b', { exact: true }).waitFor()
  await checkUpdated(child)
  assert.deepEqual(app.errors, [])
})
