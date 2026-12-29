import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fakeProfile, openApp } from './browser.mjs'

// Capture the README images from the same built-in demo in both languages.
async function showProjects(app, language) {
  const { page } = app
  const ru = language === 'ru'
  await app.button(ru ? 'Проекты' : 'Projects')
  await app.button(ru ? 'Закрепить проект Навигация' : 'Pin project Navigation')
  for (const name of ['AgentTrace', ru ? 'Редактор' : 'Editor']) {
    const project = page.locator('aside').getByRole('group', { name, exact: true })
    await project.getByRole('button', { name, exact: true }).click()
    await project.getByRole('button', { name: ru ? /Неактивные/ : /Inactive/ }).click()
  }
  await app.button(ru ? 'Закрепить задачу Дубли при импорте CSV' : 'Pin task Duplicate CSV rows')
  await app.button(ru ? 'Вписать граф' : 'Fit graph')
  await page.mouse.move(0, 0)
  assert.equal(await page.locator('aside [aria-current=true] .short').innerText(), 'codex2')
  await page.screenshot({ path: `test-results/graph-${language}.png`, animations: 'disabled' })
}

test('A system locale without a translation opens in English and the entire demo is localized', async context => {
  const app = await openApp(context, undefined, undefined, 'de-DE')
  const { page } = app
  assert.equal(await page.locator('html').getAttribute('lang'), 'en-US')
  await app.button('Open demo')
  await app.button('Fit graph')
  assert.equal(await page.locator('h1').innerText(), 'Route after a pause')
  assert.match(await page.locator('.detail').innerText(), /Route reset check/)
  assert.match(await page.locator('.props').first().innerText(), /83,540/)
  assert.ok(await page.getByRole('group', { name: 'Active', exact: true }).isVisible())
  assert.ok(await page.getByRole('button', { name: 'Lay out vertically' }).isVisible())
  assert.ok(await page.getByRole('slider', { name: 'Time', exact: true }).isVisible())
  await showProjects(app, 'en')

  await app.pick('reviewer')
  assert.match(await page.locator('.handoff p').first().innerText(), /Check whether the tests cover/)
  for (const mode of ['Feed', 'Timeline', 'Graph']) {
    await app.button(mode)
    assert.doesNotMatch(await page.locator('main').innerText(), /[а-яё]/i)
  }
  for (const tab of ['History', 'Statistics', 'Workspaces', 'Settings']) {
    await app.section(tab)
    const labels = await page.locator('[title], [aria-label]').evaluateAll(nodes =>
      nodes.map(node => [node.title, node.getAttribute('aria-label')].join(' ')).join(' '))
    assert.doesNotMatch(labels, /[а-яё]/i)
    if (tab !== 'Settings') assert.doesNotMatch(await page.locator('main').innerText(), /[а-яё]/i)
  }
  assert.deepEqual(app.errors, [])
})

test('Changing the interface language preserves selection, replay position and preferences', async context => {
  const app = await openApp(context)
  const { page } = app
  await app.button('Открыть пример')
  await showProjects(app, 'ru')
  await app.pick('reviewer')
  await app.seek(145)
  const before = await page.getByRole('slider', { name: 'Время', exact: true }).inputValue()
  await app.section('Настройки')
  await page.getByRole('combobox', { name: 'Язык' }).selectOption('en')
  assert.equal(await page.locator('html').getAttribute('lang'), 'en-US')
  assert.equal(await page.locator('h1').innerText(), 'Settings')
  await app.section('Activity')
  assert.match(await page.locator('.detail').innerText(), /API review/)
  assert.equal(await page.getByRole('slider', { name: 'Time', exact: true }).inputValue(), before)
  assert.match(await page.locator('.handoff p').first().innerText(), /Check whether the tests cover/)
  await app.search('Duplicate CSV rows')
  assert.equal(await page.locator('h1').innerText(), 'Duplicate CSV rows')
  await page.reload()
  await app.section('Settings')
  const language = page.getByRole('combobox', { name: 'Language' })
  assert.equal(await language.inputValue(), 'en')
  await language.selectOption('ru')
  await page.reload()
  assert.equal(await page.locator('html').getAttribute('lang'), 'ru')
  assert.ok(await page.getByRole('button', { name: 'Открыть пример' }).isVisible())
  assert.deepEqual(app.errors, [])
})

test('Compact chart labels retain their decimal separator in both locales', async context => {
  const app = await openApp(context, fakeProfile, [[{ tokens: 12800 }]], 'en-US')
  const bar = app.page.locator('.chart .col[title*="12,800"]')
  await app.section('Statistics')
  assert.equal(await bar.getAttribute('data-y'), '12.8K')

  await app.section('Settings')
  await app.page.getByRole('combobox', { name: 'Language' }).selectOption('ru')
  await app.section('Статистика')
  assert.ok(await app.page.locator('.chart .col[data-y="12,8тыс"]').isVisible())
  assert.deepEqual(app.errors, [])
})

test('The UI never translates real profile data, including HTML-like text', async context => {
  const app = await openApp(context, fakeProfile, undefined, 'en-US')
  const { page } = app
  const verify = async () => {
    assert.equal(await page.locator('h1').innerText(), 'Проверка обновления')
    assert.equal(await page.locator('.event p').first().innerText(), '<strong>Только текст</strong>')
    assert.equal(await page.locator('.event strong').count(), 0)
  }
  await verify()
  await app.section('Settings')
  await page.getByRole('combobox', { name: 'Language' }).selectOption('ru')
  await app.section('Активность')
  await verify()
  assert.deepEqual(app.errors, [])
})
