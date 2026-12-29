import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fakeProfile, openApp } from './browser.mjs'

const maps = { id: 'm', name: 'Карты', position: 0 }
const routes = { id: 'r', name: 'Маршруты', position: 1 }

function session(key, title, project, age, running = false) {
  const updated = Date.now() - age * 1000
  return {
    key: 'Desktop:' + key, title, project, cwd: '/example/shared',
    created: updated - 10_000, updated,
    turn: running ? { status: 'inProgress', started: updated - 1000, ended: null } : null,
  }
}

function drawer(page) {
  const list = page.locator('aside')
  const modes = page.getByRole('group', { name: 'Группировка задач' })
  return {
    switchTo: name => modes.getByRole('button', { name, exact: true }).click(),
    group: name => list.getByRole('group', { name, exact: true }),
    order: () => list.locator('.project-name').allTextContents(),
    row: key => list.locator('[data-key="Desktop:' + key + '"]'),
    selected: () => list.locator('[aria-current=true] .short').innerText(),
  }
}

const names = group => group.locator('.short').allTextContents()

test('Раскрытие другого проекта не уводит прокрутку к выбору в начале списка', async context => {
  const many = Array.from({ length: 32 }, (_, i) =>
    session('item-' + i, 'Задача ' + i, { id: 'group-' + i, name: 'Проект ' + i, position: i }, i + 1))
  const app = await openApp(context, fakeProfile, [many])
  const { group, selected } = drawer(app.page)
  const last = group('Проект 31')
  const toggle = last.locator('.project-toggle')
  await toggle.click()
  await last.locator('.older').waitFor()
  const visible = await toggle.evaluate(element => {
    const row = element.getBoundingClientRect()
    const panel = element.closest('aside').getBoundingClientRect()
    return row.top >= panel.top && row.bottom <= panel.bottom
  })
  assert.ok(visible)
  assert.equal(await selected(), 'Задача 0')
  assert.deepEqual(app.errors, [])
})

test('После удаления источника забываются его закрепления и раскрытые группы', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('one', 'Проверка', routes, 10, true),
    session('two', 'Архив тестов', routes, 20),
    session('other', 'Карта', maps, 25),
  ]])
  const { page } = app
  const { group } = drawer(page)
  await app.button('Закрепить проект Маршруты')
  await app.button('Закрепить задачу Проверка')
  await group('Карты').locator('.project-toggle').click()
  await group('Маршруты').locator('.older').click()
  const keys = () => page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
  assert.match(await keys(), /Desktop:one/)
  await app.section('Настройки')
  await app.button('Отключить')
  assert.match(await keys(), /Desktop:one/)
  await app.button('Изменить')
  await app.button('Удалить источник')
  await app.button('Удалить')
  await page.getByText('Desktop', { exact: true }).waitFor({ state: 'hidden' })
  assert.doesNotMatch(await keys(), /Desktop:/)
  assert.deepEqual(app.errors, [])
})

test('Совпадающие имена и ID проектов в двух источниках не объединяют задачи и закрепления', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('one', 'Основа', maps, 5, true),
    { ...session('one', 'Слой', maps, 3, true), profile_id: 'Other', profile: 'Other', key: 'Other:one' },
    session('two', 'Тест', routes, 10, true),
  ]])
  const { page } = app
  await page.evaluate(() => sessionStorage.setItem('mock-sources', JSON.stringify(['Desktop', 'Other'].map(id =>
    ({ id, name: id, state: 'ready', directory: '/example/' + id, icon: 'terminal', color: 'blue' })))))
  await page.reload()
  const { group, order, selected } = drawer(page)
  await group('Карты · Other').waitFor()
  assert.deepEqual(await names(group('Карты · Desktop')), ['Основа'])
  assert.deepEqual(await names(group('Карты · Other')), ['Слой'])
  await app.button('Закрепить проект Карты · Other')
  await app.button('Закрепить задачу Слой')
  assert.equal((await order())[0], 'Карты · Other')
  assert.equal(await group('Карты · Desktop').locator('.pin[aria-pressed=true]').count(), 0)
  await app.search('маршруты')
  assert.equal(await selected(), 'Тест')

  // The next successful poll observes a profile removed from another window.
  await page.evaluate(async () => {
    await window.__TAURI_INTERNALS__.invoke('update_profile', { change: { kind: 'remove', id: 'Other' } })
  })
  await app.button('Обновить')
  await group('Карты').waitFor()
  await app.button('Закрепить задачу Основа')
  assert.doesNotMatch(await page.evaluate(() => JSON.stringify(localStorage)), /Other:/)
  assert.deepEqual(app.errors, [])
})

test('Одноимённые проекты различимы после закрепления и изменения порядка работы', async context => {
  const first = session('one', 'Основа', maps, 5, true)
  const second = session('two', 'Тест', { ...maps, id: 'm2', position: 1 }, 1, true)
  const app = await openApp(context, fakeProfile, [[first, second], [{ ...first, updated: Date.now() }, second]])
  const { group, order } = drawer(app.page)
  await group('Карты · Desktop · 2').waitFor()
  await app.button('Закрепить проект Карты · Desktop · 2')
  await app.button('Обновить')
  assert.deepEqual(await order(), ['Карты · Desktop · 2', 'Карты · Desktop · 1'])
  assert.deepEqual(await names(group('Карты · Desktop · 2')), ['Тест'])
  assert.deepEqual(app.errors, [])
})

test('Панель не сохраняет пути в ключах проектов и задач', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('/private/run', 'Задача', { ...routes, id: '/private/folder' }, 4, true),
    session('active', 'Активная', maps, 2, true),
  ]])
  await app.button('Закрепить проект Маршруты')
  await app.button('Закрепить задачу Задача')
  await drawer(app.page).group('Карты').locator('.project-toggle').click()
  const settings = await app.page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
  assert.doesNotMatch(settings, /private|Маршруты|Задача/)
  assert.deepEqual(app.errors, [])
})

test('Смена примера не перезаписывает группировку и состояние реальных проектов', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('one', 'Основа', maps, 5, true),
    session('two', 'Тест', routes, 1, true),
  ]])
  const { group, switchTo, order } = drawer(app.page)
  await group('Карты').locator('.project-toggle').click()
  await app.section('Настройки')
  await app.button('Открыть пример')
  await switchTo('Проекты')
  await group('Навигация').locator('.project-toggle').click()
  await switchTo('Активность')
  await app.button('Пример · Выйти')
  await group('Маршруты').waitFor()
  assert.deepEqual(await order(), ['Карты', 'Маршруты'])
  assert.equal(await group('Карты').locator('.project-toggle').getAttribute('aria-expanded'), 'false')
  assert.deepEqual(await names(group('Маршруты')), ['Тест'])
  await switchTo('Активность')
  await app.page.reload()
  await group('Активные').waitFor()
  assert.deepEqual(await names(group('Активные')), ['Основа', 'Тест'])
  assert.deepEqual(app.errors, [])
})

test('Название проекта в истории берётся из Codex, статистика по каталогу сохраняет расход', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('one', 'Основа', maps, 2),
    session('two', 'Тест', routes, 1),
    session('three', 'Импорт', null, 3),
  ]])
  await app.section('История')
  const project = key => app.page.locator('tr[data-go="Desktop:' + key + '"] td').nth(1).innerText()
  assert.equal(await project('one'), 'Карты')
  assert.equal(await project('two'), 'Маршруты')
  assert.equal(await project('three'), 'Без проекта')

  await app.section('Статистика')
  await app.page.getByRole('heading', { name: 'Расход по каталогам' }).waitFor()
  const rows = app.page.locator('tbody tr[data-go]')
  assert.equal(await rows.count(), 1)
  assert.match(await rows.innerText(), /shared.*963/s)
  assert.deepEqual(app.errors, [])
})

test('Проект задаёт корень, активность всей ветки видна без дублирования детей', async context => {
  const app = await openApp(context, fakeProfile, [[
    session('root', 'План 2', routes, 32),
    { ...session('child', 'Агент', maps, 1, true), parent: 'Desktop:root', source: 'agent', role: 'builder' },
    { ...session('grand', 'Другой каталог', null, 2), parent: 'Desktop:child', cwd: '/example/fork', source: 'agent', role: 'reviewer' },
    session('task', 'План 10', routes, 7, true),
    session('map', 'Подложка', maps, 21, true),
    session('unknown', 'Без привязки', null, 14, true),
  ]])
  const { page } = app
  const { switchTo, group, order, row, selected } = drawer(page)
  await switchTo('Проекты')
  assert.deepEqual(await order(), ['Карты', 'Маршруты', 'Без проекта'])
  assert.deepEqual(await names(group('Карты')), ['Подложка'])
  assert.deepEqual(await names(group('Маршруты')), ['План 2', 'План 10'])
  assert.deepEqual(await names(group('Без проекта')), ['Без привязки'])
  assert.equal(await group('Маршруты').locator('.project-count').innerText().then(s => s.replace(/\s/g, '')), '2/2')

  await row('root').locator('.disclosure').click()
  await row('child').locator('.disclosure').click()
  await row('grand').locator('.tree').click()
  await group('Маршруты').locator('.project-toggle').click()
  assert.deepEqual(await names(group('Маршруты')), ['План 2', 'builder', 'reviewer'])
  await switchTo('Активность')
  assert.equal(await selected(), 'reviewer')
  await switchTo('Проекты')
  assert.equal(await selected(), 'reviewer')
  await group('Маршруты').locator('.project-toggle').click()
  assert.deepEqual(await names(group('Маршруты')), ['План 2', 'builder', 'reviewer', 'План 10'])
  await group('Маршруты').locator('.project-toggle').click()
  await row('map').locator('.tree').click()
  await app.search('Маршруты builder')
  assert.equal(await selected(), 'builder')
  await app.search('Маршруты reviewer')
  assert.equal(await selected(), 'reviewer')
  await app.search('Карты builder')
  await page.getByRole('searchbox').waitFor()
  assert.equal(await page.locator('#results button').count(), 0)
  await app.escape()
  assert.deepEqual(app.errors, [])
})

test('Закрепления переживают смену статуса, переименование проекта и перезапуск', async context => {
  function frame(done) {
    const project = done ? { ...routes, name: 'Схемы' } : routes
    return [
      session('live', 'Альфа', project, 10, true),
      session('fixed', 'Долгая задача', project, 11, !done),
      session('old', 'Прежняя задача', project, 43),
      session('map', 'Обновление карты', maps, 100, true),
    ]
  }
  const app = await openApp(context, fakeProfile, [frame(false), frame(true)])
  const { page } = app
  const { switchTo, group, order, row, selected } = drawer(page)
  await switchTo('Проекты')
  await app.button('Закрепить проект Маршруты')
  await app.button('Закрепить задачу Долгая задача')
  assert.equal(await selected(), 'Альфа')
  assert.deepEqual(await names(group('Маршруты')), ['Долгая задача', 'Альфа'])
  await app.button('Обновить')
  await group('Схемы').waitFor()
  assert.deepEqual(await order(), ['Схемы', 'Карты'])
  assert.deepEqual(await names(group('Схемы')), ['Долгая задача', 'Альфа'])
  await row('fixed').locator('time').waitFor()
  await group('Схемы').locator('.older').click()
  assert.deepEqual(await names(group('Схемы')), ['Долгая задача', 'Альфа', 'Прежняя задача'])
  await page.reload()
  await group('Маршруты').waitFor()
  assert.equal((await order())[0], 'Маршруты')
  assert.equal((await names(group('Маршруты')))[0], 'Долгая задача')
  assert.doesNotMatch(await page.evaluate(() => JSON.stringify(localStorage)), /Схемы|Маршруты|Долгая|shared/)
  await app.button('Открепить задачу Долгая задача')
  await app.button('Открепить проект Маршруты')
  assert.equal((await order())[0], 'Карты')
  assert.deepEqual(app.errors, [])
})

test('Неактивные ограничиваются внутри проекта, поиск оставляет выбранную ветку даже свёрнутой', async context => {
  const many = Array.from({ length: 68 }, (_, n) => session('old-' + n, 'План ' + n, maps, n * 60 + 1))
  const app = await openApp(context, fakeProfile, [[...many,
    session('one', 'Редкая задача', routes, 9999),
    { ...session('archived', 'Архив', routes, 100), archived: true },
  ]])
  const { group, switchTo, selected } = drawer(app.page)
  await switchTo('Проекты')
  const other = group('Маршруты')
  await other.locator('.project-toggle').click()
  await other.locator('.older').click()
  assert.deepEqual(await names(other), ['Редкая задача'])
  await app.search('План 67')
  assert.equal(await selected(), 'План 67')
  const current = group('Карты')
  await current.locator('.older').click()
  const latest = await names(current)
  assert.equal(latest.length, 61)
  assert.deepEqual([latest[0], latest.at(-1)], ['План 0', 'План 67'])
  await app.button('Показать ещё')
  assert.equal((await names(current)).length, 68)
  await current.locator('.older[aria-expanded]').click()
  assert.deepEqual(await names(current), ['План 67'])
  await app.search('Архив')
  assert.equal(await selected(), 'Архив')
  assert.deepEqual(app.errors, [])
})

test('Проектная панель доступна в примере, перевод сохраняет выбор и режим', async context => {
  const app = await openApp(context)
  const { page } = app
  await app.button('Открыть пример')
  await drawer(page).switchTo('Проекты')
  await page.locator('aside .project-name').first().waitFor()
  assert.equal(await drawer(page).selected(), 'codex2')
  await app.section('Настройки')
  await app.language('Язык', 'en')
  await app.section('Activity')
  const switcher = page.getByRole('group', { name: 'Group tasks' })
  assert.equal(await switcher.getByRole('button', { name: 'Projects' }).getAttribute('aria-pressed'), 'true')
  assert.equal(await drawer(page).selected(), 'codex2')
  assert.doesNotMatch(await page.locator('.drawer').innerText(), /[а-яё]/i)
  assert.deepEqual(app.errors, [])
})
