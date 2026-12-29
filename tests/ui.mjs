import assert from 'node:assert/strict'
import { test as scenario } from 'node:test'
import { fakeProfile, openApp } from './browser.mjs'

// Playwright Core ships without the Playwright Test runner. Keep failures tied to the action.
const test = {
  async step(title, run) {
    try {
      await run()
    } catch (error) {
      throw new Error(title, { cause: error })
    }
  },
}

async function check(title, act, result, verify) {
  await test.step(title, async () => {
    await act()

    await test.step('Ожидаемый результат — ' + result, verify)
  })
}

scenario('Открытие примера, история запусков, перемотка и навигация', async context => {
  const app = await openApp(context)
  const { page } = app
  const heading = page.getByRole('heading', { level: 1 })

  await check('Открыть пример без профилей', () => app.button('Открыть пример'),
    'видны пять участников и четыре связи', async () => {
      assert.ok(await page.locator('header').evaluate(el => el.offsetHeight <= 46))
      assert.equal(await page.getByText('Мой компьютер').count(), 0)
      assert.equal(await page.locator('.node').count(), 5)
      assert.equal(await page.locator('.wires path').count(), 4)
      assert.equal(await heading.innerText(), 'Маршрут после паузы')
      await page.screenshot({ path: 'test-results/graph.png', fullPage: true })
      await page.evaluate(() => window.scrollTo(0, 320))
      assert.ok(await page.evaluate(() => window.scrollY > 0 && document.querySelector('header').getBoundingClientRect().top === 0))
      await page.evaluate(() => window.scrollTo(0, 0))
    })

  await check('Выбрать reviewer', () => app.pick('reviewer'), 'видно поручение от codex2', async () => {
    assert.match(await page.locator('.detail').innerText(), /Встроенный агент.*codex2/)
    assert.match((await page.locator('.handoff p').allTextContents()).join(' '), /Проверь, есть ли сценарий/)
  })
  await check('Выбрать codex2', () => app.pick('codex2'), 'запуск подтверждён по ID', async () => {
    assert.match(await page.locator('.detail').innerText(), /Связь по ID запуска.*Desktop/)
    assert.equal(await page.locator('.change').count(), 2)
  })
  await check('Перейти в ленту', () => app.button('Лента'), 'видны команды участника', async () => {
    assert.equal(await page.locator('.event summary').count(), 2)
  })
  await check('Раскрыть команду', app.command, 'виден её вывод', async () => {
    assert.match(await page.locator('details[open] pre').last().innerText(), /resetRoute\(\)/)
  })

  await check('Открыть шкалу времени', () => app.button('Время'), 'видны все участники', async () => {
    assert.equal(await page.locator('.tline').count(), 5)
  })
  for (const [seconds, model, effort] of [[90, 'gpt-5.4', 'medium'], [150, 'gpt-5.4', 'high'], [230, 'gpt-6', 'high']]) {
    await check('Перемотать на ' + seconds + ' с', () => app.seek(seconds),
      'модель ' + model + ' и effort ' + effort, async () => {
        assert.equal(await page.locator('[data-testid="model"]').innerText(), model + ' · ' + effort)
      })
  }
  await check('Запустить воспроизведение', () => app.button('Воспроизведение'),
    'курсор движется', async () => {
      await page.waitForFunction(() => document.querySelector('.play input[type=range]').valueAsNumber > 230000)
    })
  await check('Поставить на паузу', () => app.button('Пауза'), 'доступно продолжение', async () => {
    assert.ok(await page.getByRole('button', { name: 'Воспроизведение' }).isEnabled())
  })
  await check('Найти задачу через Ctrl+K', () => app.search('csv'), 'открылась задача из поиска', async () => {
    assert.equal(await heading.innerText(), 'Дубли при импорте CSV')
  })
  await check('Открыть историю', () => app.section('История'), 'доступна корневая сессия', async () => {
    assert.ok(await page.locator('tr[data-go="desktop"]').isVisible())
  })
  await check('Открыть статистику', () => app.section('Статистика'), 'показано семь дней', async () => {
    assert.equal(await page.locator('.chart .col').count(), 7)
  })
  await check('Изменить период', () => app.button('14 дней'), 'показано четырнадцать дней', async () => {
    assert.equal(await page.locator('.chart .col').count(), 14)
  })
  await check('Проверить рабочие копии', () => app.section('Рабочие копии'),
    'предупреждение о двух активных участниках', async () => {
      assert.match(await page.locator('.workspaces .warn').innerText(), /2 с правом записи/)
    })
  await check('Перейти в настройки', () => app.section('Настройки'), 'пример отделён от профилей', async () => {
    assert.ok(await page.getByRole('button', { name: 'Выйти из примера' }).isVisible())
  })
  await check('Сменить тему', () => app.button('Сменить тему'), 'активна тёмная тема', async () => {
    assert.ok(await page.locator('body.dark').count())
  })
  await check('Перезагрузить приложение', () => page.reload(), 'тема сохранена, пример закрыт', async () => {
    assert.ok(await page.locator('body.dark').count())
    assert.equal(await heading.innerText(), 'Подключите папку Codex')
    assert.deepEqual(app.errors, [])
  })
})

scenario('Первый запуск без источников, отмена выбора и ошибки папки Codex', async context => {
  const app = await openApp(context, fakeProfile, { picks: [null, '/example/draft', 'missing', 'unavailable', '/example/new'] })
  const { page } = app
  const choose = page.getByRole('button', { name: 'Выбрать папку', exact: true })
  const name = page.getByRole('textbox', { name: 'Имя', exact: true })
  const alert = page.getByRole('alert')

  await check('Открыть приложение без источников', () => page.setViewportSize({ width: 940, height: 610 }),
    'предлагается выбрать папку или открыть пример', async () => {
      assert.equal(await page.locator('h1').innerText(), 'Подключите папку Codex')
      assert.ok(await choose.isVisible())
      assert.ok(await page.getByRole('button', { name: 'Открыть пример' }).isVisible())
      assert.deepEqual(await page.evaluate(() => window.profileCalls), [])
      await page.screenshot({ path: 'test-results/profile-empty.png' })
    })
  await check('Отменить системный выбор папки', () => app.button('Выбрать папку'),
    'источник не добавлен, ошибки нет', async () => {
      assert.ok(await choose.isVisible())
      assert.equal(await alert.count(), 0)
      assert.deepEqual(await page.evaluate(() => window.profileCalls), [{ command: 'pick_profile', args: {} }])
    })
  await check('Выбрать папку с историей', () => app.button('Выбрать папку'),
    'перед подключением можно изменить оформление', async () => {
      assert.ok(await name.isVisible())
      assert.match(await page.locator('main').innerText(), /\/example\/draft/)
      assert.equal(await page.locator('.event').count(), 0)
    })
  await check('Отменить создание источника', () => app.button('Отмена'),
    'выбор папки сброшен и список пуст', async () => {
      assert.equal(await name.count(), 0)
      assert.doesNotMatch(await page.locator('main').innerText(), /\/example\/draft/)
      assert.equal(await page.evaluate(() => window.profileCalls.at(-1).command), 'discard_profile')
    })
  await check('Открыть настройки', () => app.section('Настройки'), 'можно подключить первую папку', async () => {
    assert.ok(await page.getByRole('button', { name: 'Добавить источник' }).isVisible())
    assert.doesNotMatch(await page.locator('main').innerText(), /Desktop|codex2|AGENT_TRACE_[A-Z_]+/)
  })
  const messages = new Set()
  for (const reason of ['без истории Codex', 'с недоступной базой']) {
    await check('Выбрать папку ' + reason, () => app.button('Добавить источник'),
      'понятна причина, профиль не добавлен', async () => {
        const message = await alert.innerText()
        assert.match(message, /[а-яё]/i)
        assert.ok(!messages.has(message))
        messages.add(message)
        assert.equal(await name.count(), 0)
        assert.equal(await page.getByRole('button', { name: 'Отключить' }).count(), 0)
      })
  }
  await check('Повторить выбор с доступной папкой', () => app.button('Добавить источник'),
    'ошибка исчезла и форма помещается в узкое окно', async () => {
      assert.ok(await name.isVisible())
      assert.equal(await alert.count(), 0)
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
      await page.screenshot({ path: 'test-results/profile-edit.png', fullPage: true })
    })
  await check('Перевести форму на английский', () => app.language('Язык', 'en'),
    'переведены текст и доступные названия', async () => {
      const labels = await page.locator('[aria-label], [title]').evaluateAll(nodes =>
        nodes.map(n => [n.title, n.getAttribute('aria-label')].join(' ')).join(' '))
      assert.doesNotMatch(labels, /[а-яё]/i)
      const settings = await page.locator('main').innerText()
      assert.doesNotMatch(settings.replace(/^Русский$/m, ''), /[а-яё]/i)
      assert.ok(await page.getByRole('button', { name: 'Connect', exact: true }).isVisible())
      assert.equal(await page.evaluate(() => window.profileCalls.some(c => c.command === 'update_profile')), false)
      assert.deepEqual(app.errors, [])
    })
})

scenario('Подключение источника Codex, оформление, переименование и удаление', async context => {
  const app = await openApp(context, fakeProfile, { picks: ['/example/team', 'duplicate'] })
  const { page } = app
  const name = page.getByRole('textbox', { name: 'Имя', exact: true })
  const pressed = label => page.getByRole('button', { name: label, exact: true }).getAttribute('aria-pressed')
  const root = page.locator('.node[aria-pressed=true]')
  let key

  await check('Выбрать первую папку', () => app.button('Выбрать папку'), 'виден выбранный путь', async () => {
    assert.match(await page.locator('main').innerText(), /\/example\/team/)
  })
  await check('Назвать источник', () => app.nameProfile('Рабочий'), 'имя видно в предпросмотре', async () => {
    assert.ok(await page.getByText('Рабочий', { exact: true }).isVisible())
  })
  for (const label of ['Терминал', 'Фиолетовый']) {
    await check('Выбрать «' + label + '»', () => app.button(label), 'вариант отмечен', async () => {
      assert.equal(await pressed(label), 'true')
    })
  }
  await check('Подключить папку', () => app.button('Подключить'),
    'в активности видна сессия, переданы оформление и идентификатор выбора без пути', async () => {
      key = await root.getAttribute('data-key')
      assert.ok(key)
      assert.equal(await page.locator('h1').innerText(), 'Проверка обновления')
      const calls = await page.evaluate(() => window.profileCalls)
      for (const selector of ['.session.chosen .source-icon', '.node.sel .source-icon']) {
        const color = await page.locator(selector).evaluate(node => getComputedStyle(node).color)
        assert.equal(color, 'rgb(130, 80, 223)')
      }
      assert.match(await root.getAttribute('title'), /Codex Desktop/)
      assert.match(await page.locator('.detail .origin').innerText(), /Codex Desktop/)
      assert.deepEqual(calls.at(-1), {
        command: 'update_profile',
        args: { change: { kind: 'add', ticket: 'ticket-1', name: 'Рабочий', icon: 'terminal', color: 'purple' } },
      })
      assert.doesNotMatch(await page.evaluate(() => JSON.stringify(localStorage)), /\/example\/team|ticket-1/)
    })
  await check('Перезагрузить окно', () => page.reload(), 'вернулась та же сессия', async () => {
    assert.equal(await root.getAttribute('data-key'), key)
  })
  await check('Перейти в настройки', () => app.section('Настройки'), 'источник доступен по имени', async () => {
    assert.ok(await page.getByText('Рабочий', { exact: true }).isVisible())
  })
  await check('Выбрать уже подключённую папку', () => app.button('Добавить источник'),
    'видно предупреждение, копия источника не появилась', async () => {
      assert.match(await page.getByRole('alert').innerText(), /уже/i)
      assert.equal(await page.getByRole('button', { name: 'Изменить', exact: true }).count(), 1)
      assert.equal(await name.count(), 0)
    })
  await check('Открыть редактор', () => app.button('Изменить'),
    'восстановлены имя, значок и цвет', async () => {
      assert.equal(await name.inputValue(), 'Рабочий')
      assert.equal(await pressed('Терминал'), 'true')
      assert.equal(await pressed('Фиолетовый'), 'true')
    })
  await check('Переименовать источник', () => app.nameProfile('Команда'), 'имя изменено в форме', async () => {
    assert.equal(await name.inputValue(), 'Команда')
  })
  await check('Сохранить имя', () => app.button('Сохранить'), 'список обновился', async () => {
    assert.ok(await page.getByText('Команда', { exact: true }).isVisible())
    assert.equal(await page.getByText('Рабочий', { exact: true }).count(), 0)
  })
  await check('Открыть историю', () => app.section('История'), 'новое имя относится к прежней сессии', async () => {
    assert.match(await page.locator('tr[data-go="' + key + '"]').innerText(), /Команда/)
  })
  await check('Вернуться в настройки', () => app.section('Настройки'), 'виден источник', async () => {
    assert.ok(await page.getByText('Команда', { exact: true }).isVisible())
  })
  await check('Открыть редактор повторно', () => app.button('Изменить'), 'можно удалить источник', async () => {
    assert.ok(await page.getByRole('button', { name: 'Удалить источник' }).isVisible())
  })
  await check('Начать удаление', () => app.button('Удалить источник'), 'до подтверждения запись сохранена', async () => {
    assert.ok(await page.getByRole('button', { name: 'Удалить', exact: true }).isVisible())
    assert.equal(await page.evaluate(() => window.profileCalls.some(c => c.args.change?.kind === 'remove')), false)
  })
  await check('Подтвердить удаление', () => app.button('Удалить'), 'источник и его путь исчезли', async () => {
    assert.doesNotMatch(await page.locator('main').innerText(), /Команда|\/example\/team/)
  })
  await check('Перезапустить приложение', () => page.reload(), 'снова доступен первый запуск', async () => {
    await page.getByRole('button', { name: 'Выбрать папку', exact: true }).waitFor()
    assert.equal(await page.locator('.node').count(), 0)
    assert.deepEqual(app.errors, [])
  })
})

scenario('Два источника с одинаковым ID сессии, смена папки и тёмная тема', async context => {
  const app = await openApp(context, fakeProfile, { picks: ['/example/.codex', '/example/unused', '/example/.codex-work'] })
  const { page } = app
  await app.button('Выбрать папку')
  await app.nameProfile('Личный')
  await app.button('Подключить')
  const first = await page.locator('.node.sel').getAttribute('data-key')
  await app.section('Настройки')
  await app.button('Добавить источник')
  await app.button('Выбрать другую')
  await app.nameProfile('личный')
  await app.button('Подключить')
  assert.match(await page.getByRole('alert').innerText(), /имя уже занято/)
  await app.nameProfile('Рабочий')
  await app.button('Терминал')
  await app.button('Фиолетовый')
  await page.setViewportSize({ width: 1060, height: 800 })
  await page.screenshot({ path: 'test-results/profile-second.png', fullPage: true })
  await app.button('Подключить')
  assert.equal(await page.locator('[data-source]').count(), 2)
  assert.match(await page.locator('main').innerText(), /\.codex-work/)
  assert.doesNotMatch(await page.locator('main').innerText(), /unused/)
  await app.button('Сменить тему')
  await page.screenshot({ path: 'test-results/profile-connected-dark.png', fullPage: true })
  await app.section('Активность')
  const rows = page.locator('.session')
  assert.equal(await rows.count(), 2)
  assert.equal(await page.locator('.node.sel').getAttribute('data-key'), first)
  const other = rows.filter({ has: page.locator('[data-color=purple]') })
  await other.locator('.tree').click()
  assert.notEqual(await page.locator('.node.sel').getAttribute('data-key'), first)
  assert.equal(await page.locator('.node.sel .source-icon').getAttribute('title'), 'Рабочий')
  await app.section('Статистика')
  const entry = page.locator('.profiles small').filter({ hasText: 'Рабочий' })
  assert.equal(await entry.evaluate(node => getComputedStyle(node).color), 'rgb(188, 140, 255)')
  assert.deepEqual(app.errors, [])
})

scenario('Поздний ответ выбора папки не восстанавливает отменённую форму', async context => {
  const app = await openApp(context, fakeProfile, { picks: ['/example/late'], delayPicker: true })
  const { page } = app
  await app.section('Настройки')
  await app.button('Добавить источник')
  await page.waitForFunction(() => !!window.completePicker)
  await app.section('Активность')
  await page.evaluate(() => window.completePicker())
  await page.waitForFunction(() => window.profileCalls.at(-1)?.command === 'discard_profile')
  await app.section('Настройки')
  assert.equal(await page.locator('.profile-form').count(), 0)
  assert.doesNotMatch(await page.locator('main').innerText(), /\/example\/late/)
  assert.deepEqual(app.errors, [])
})

scenario('Детали сессии запрашиваются только в разделе активности', async context => {
  const app = await openApp(context, fakeProfile)
  const { page } = app
  const count = () => page.evaluate(() => window.detailCalls)
  await page.locator('.event p').first().waitFor()
  assert.equal(await count(), 1)

  for (const section of ['История', 'Статистика', 'Рабочие копии', 'Настройки']) {
    await check('Обновить раздел «' + section + '»', async () => {
      await app.section(section)
      await app.button('Обновить')
    }, 'приложение не запрашивает сообщения и команды', async () => {
      assert.equal(await count(), 1)
    })
  }
  await check('Переподключить источник в настройках', async () => {
    await app.button('Отключить')
    await app.button('Подключить')
  }, 'автовыбор сессии не загружает историю', async () => {
    assert.equal(await count(), 1)
  })
  await check('Вернуться в активность', () => app.section('Активность'),
    'загружена актуальная лента одним запросом', async () => {
      await page.getByText('Новое событие', { exact: true }).waitFor()
      assert.equal(await count(), 2)
      assert.deepEqual(app.errors, [])
    })
})

scenario('Перемотка к предыдущей странице сохраняется после возврата из настроек', async context => {
  const app = await openApp(context, fakeProfile, 'paged')
  const { page } = app
  const messages = page.locator('.event p')
  await check('Загрузить предыдущую страницу и вернуться к началу', async () => {
    await app.button('Загрузить предыдущие события')
    await app.seek(5)
  }, 'видно только раннее событие', async () => {
    assert.deepEqual(await messages.allTextContents(), ['Первое событие'])
  })
  await check('Открыть настройки и вернуться', async () => {
    await app.section('Настройки')
    await app.section('Активность')
    await page.waitForFunction(() => window.detailCalls >= 3)
  }, 'предыдущая страница и позиция сохранены', async () => {
    assert.deepEqual(await messages.allTextContents(), ['Первое событие'])
    assert.equal(await page.locator('.older').count(), 0)
    assert.deepEqual(app.errors, [])
  })
})

scenario('Искусственный профиль, безопасный текст, обновление и отключение', async context => {
  const app = await openApp(context, fakeProfile)
  const { page } = app
  const messages = page.locator('.event p')
  await check('Открыть ленту профиля', () => app.button('Лента'), 'разметка осталась текстом, контекст неизвестен', async () => {
    assert.equal(await messages.innerText(), '<strong>Только текст</strong>')
    assert.equal(await messages.locator('strong').count(), 0)
    assert.equal(await page.locator('.props .prop').first().locator('b').innerText(), '—')
  })
  for (let i = 0; i < 2; i++) {
    await check('Обновить историю', () => app.button('Обновить'), 'события не дублируются', async () => {
      await messages.filter({ hasText: 'Новое событие' }).waitFor()
      assert.equal(await messages.count(), 2)
    })
  }
  await check('Открыть параметры профиля', () => app.section('Настройки'), 'источник доступен', async () => {
    assert.ok(await page.getByText('Подключён', { exact: true }).isVisible())
  })
  await check('Отключить источник', () => app.button('Отключить'), 'профиль отключён', async () => {
    assert.ok(await page.getByText('Отключён', { exact: true }).isVisible())
  })
  await check('Перезагрузить окно', () => page.reload(), 'нет сессий и ошибок чтения', async () => {
    await page.getByText('Нет доступных сессий', { exact: true }).waitFor()
    assert.equal(await messages.count(), 0)
    assert.equal(await page.getByRole('alert').count(), 0)
  })
  await check('Открыть сохранённые источники', () => app.section('Настройки'), 'отключение сохранено', async () => {
    assert.ok(await page.getByText('Отключён', { exact: true }).isVisible())
  })
  await check('Подключить источник повторно', () => app.button('Подключить'), 'папка не запрошена снова', async () => {
    assert.ok(await page.getByText('Подключён', { exact: true }).isVisible())
    assert.equal(await page.evaluate(() => window.profileCalls.some(c => c.command === 'pick_profile')), false)
  })
  await check('Открыть активность', () => app.section('Активность'), 'видна исходная сессия', async () => {
    assert.equal(await page.locator('h1').innerText(), 'Проверка обновления')
    assert.deepEqual(app.errors, [])
  })
})

scenario('При перемотке результат команды появляется только после завершения', async context => {
  const app = await openApp(context)
  const { page } = app
  const command = page.locator('details[open]')
  await check('Открыть пример', () => app.button('Открыть пример'), 'доступен граф', async () => {
    assert.ok(await page.locator('.board').isVisible())
  })
  await check('Выбрать Desktop', () => app.pick('desktop'), 'виден запуск codex2', async () => {
    assert.match(await page.locator('.event summary').first().innerText(), /codex2 exec/)
  })
  await check('Перейти на 90-ю секунду', () => app.seek(90), 'поздние команды ещё не видны', async () => {
    assert.equal(await page.locator('.event summary').count(), 1)
  })
  await check('Раскрыть запущенную команду', app.command, 'нет кода возврата и итогового вывода', async () => {
    assert.equal(await command.locator('summary small').innerText(), 'Выполняется')
    assert.equal(await command.locator('pre').count(), 1)
    assert.doesNotMatch(await command.innerText(), /thread\.started|200000 мс/)
  })
  await check('Перейти в конец', () => app.button('К концу'), 'доступны код возврата и вывод', async () => {
    assert.match(await command.locator('summary').innerText(), /✓\s*0/)
    assert.match(await command.locator('pre').last().innerText(), /thread\.started/)
    assert.deepEqual(app.errors, [])
  })
})

async function checkFit(page) {
  const result = await page.locator('.board').evaluate(async board => {
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    const view = board.getBoundingClientRect()
    const elements = [...board.querySelectorAll('.node, .group-band, .wires')]
    const clipped = elements.filter(el => {
      const rect = el.getBoundingClientRect()
      return rect.left < view.left - 1 || rect.top < view.top - 1 ||
        rect.right > view.left + board.clientWidth + 1 || rect.bottom > view.top + board.clientHeight + 1
    })
    return {
      clipped: clipped.length,
      overflowX: board.scrollWidth - board.clientWidth,
      overflowY: board.scrollHeight - board.clientHeight,
    }
  })
  assert.deepEqual(result, { clipped: 0, overflowX: 0, overflowY: 0 })
}

scenario('При расширении окна свободное место получает граф, отступы остаются прежними', async context => {
  const app = await openApp(context)
  const { page } = app
  await app.button('Открыть пример')

  const margins = () => page.locator('.trace').evaluate(trace => {
    const sidebar = document.querySelector('aside').getBoundingClientRect()
    const graph = trace.getBoundingClientRect()
    const root = document.documentElement
    return {
      left: sidebar.left, sidebar: sidebar.width, gap: graph.left - sidebar.right,
      right: root.clientWidth - graph.right, overflow: root.scrollWidth - root.clientWidth,
    }
  })

  const initial = await margins()
  assert.equal(initial.overflow, 0)
  for (const width of [1728, 2560, 1340]) {
    await page.setViewportSize({ width, height: 900 })
    if (width === 1728) await page.screenshot({ path: 'test-results/activity-wide.png' })
    assert.deepEqual(await margins(), initial, 'Ширина окна ' + width)
    await checkFit(page)
  }
  assert.deepEqual(app.errors, [])
})

scenario('Перетаскивание графа без прокрутки и повторная центровка', async context => {
  const app = await openApp(context)
  const { page } = app
  await app.button('Открыть пример')
  const board = page.locator('.board')
  const current = page.locator('.node[aria-pressed=true]')
  await checkFit(page)
  const view = await board.boundingBox()
  const card = await current.boundingBox()
  const wires = await page.locator('.wires').boundingBox()
  await page.mouse.move(view.x + 9, view.y + 9)
  await page.mouse.down()
  await page.mouse.move(view.x + 104, view.y + 66, { steps: 4 })
  await page.mouse.up()

  const after = await current.boundingBox()
  const moved = await page.locator('.wires').boundingBox()
  assert.ok(Math.abs(after.x - card.x - 95) <= 1 && Math.abs(after.y - card.y - 57) <= 1)
  assert.ok(Math.abs(moved.x - wires.x - 95) <= 1 && Math.abs(moved.y - wires.y - 57) <= 1)
  assert.equal(await current.getAttribute('data-key'), 'codex2')
  await app.button('Вписать граф')
  await checkFit(page)
  const centered = await current.boundingBox()
  assert.ok(Math.abs(centered.x - card.x) <= 1 && Math.abs(centered.y - card.y) <= 1)

  await board.hover()
  await page.mouse.wheel(40, 35)
  await page.waitForFunction(x => document.querySelector('.node[aria-pressed=true]').getBoundingClientRect().x < x - 30, card.x)
  const scrolled = await current.boundingBox()
  assert.ok(Math.abs(scrolled.y - card.y + 35) <= 1)
  await app.button('Вписать граф')
  await checkFit(page)
  assert.deepEqual(app.errors, [])
})

scenario('Вписать весь граф с группами в обеих раскладках', async context => {
  const app = await openApp(context, fakeProfile, 'wide')
  const { page } = app
  await page.setViewportSize({ width: 940, height: 680 })
  const group = page.locator('.node-group[data-group*="probable"]')
  await app.groupAction(group, /^Раскрыть codex2/)
  await app.button('Вписать граф')
  await checkFit(page)
  await page.locator('.trace').screenshot({ path: 'test-results/fit-group.png' })
  await app.button('Расположить вертикально')
  await checkFit(page)
  await app.button('Развернуть граф')
  await checkFit(page)
  await page.setViewportSize({ width: 1360, height: 900 })
  await checkFit(page)
  await app.button('Расположить горизонтально')
  await checkFit(page)
  await app.escape()
  await checkFit(page)
  assert.deepEqual(app.errors, [])
})

for (const width of [1340, 940]) {
  scenario('Масштаб графа при ширине окна ' + width + ' px', async context => {
    const app = await openApp(context)
    const { page } = app
    await page.setViewportSize({ width, height: 800 })
    const scale = page.getByRole('button', { name: 'Сбросить масштаб' })
    const nodeWidth = () => page.locator('.node[data-key="codex2"]').evaluate(el => el.getBoundingClientRect().width)
    const header = () => page.locator('header').evaluate(el => {
      const rect = el.getBoundingClientRect()
      return [rect.width, rect.height, visualViewport.scale]
    })
    await check('Открыть пример', () => app.button('Открыть пример'), 'масштаб доступен в панели', async () => {
      assert.ok(await scale.isVisible())
      assert.equal(await scale.innerText(), '100%')
    })
    const initial = await nodeWidth()
    const wireWidth = () => page.locator('.wires').evaluate(svg => svg.getBoundingClientRect().width)
    const wire = await wireWidth()
    assert.ok(await page.locator('nav').evaluate(el => el.scrollWidth <= el.clientWidth))
    const size = await header()
    await check('Увеличить граф', () => app.button('Увеличить масштаб'), 'узел крупнее, шапка не изменилась', async () => {
      assert.equal(await scale.innerText(), '125%')
      assert.ok(await nodeWidth() > initial)
      assert.ok(Math.abs((await nodeWidth() / initial) - (await wireWidth() / wire)) < 0.01)
      assert.deepEqual(await header(), size)
    })
    await check('Выбрать reviewer на увеличенном графе', () => app.pick('reviewer'), 'виден выбранный участник', async () => {
      assert.match(await page.locator('.detail h2').innerText(), /reviewer/)
      assert.equal(await scale.innerText(), '125%')
    })
    await check('Уменьшить граф', () => app.button('Уменьшить масштаб'), 'вернулся исходный размер', async () => {
      assert.equal(await scale.innerText(), '100%')
      assert.ok(Math.abs(await nodeWidth() - initial) < 1)
    })
    await check('Прокрутить колесо с Ctrl', app.zoomWheel, 'увеличились только узлы и связи', async () => {
      await page.waitForFunction(w => document.querySelector('.node[data-key="codex2"]').getBoundingClientRect().width > w, initial)
      assert.ok(await wireWidth() > wire)
      assert.deepEqual(await header(), size)
    })
    await check('Вписать граф', () => app.button('Вписать граф'), 'граф помещается в панель', async () => {
      assert.ok(await page.locator('.board').evaluate(el =>
        el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1))
      assert.ok(await nodeWidth() <= initial + 1)
    })
    const fitted = await nodeWidth()
    await check('Имитировать жест трекпада WebKit', app.pinch, 'узел крупнее при той же шапке', async () => {
      assert.ok(await nodeWidth() > fitted)
      assert.deepEqual(await header(), size)
    })
    await check('Вернуться к 100%', () => app.button('Сбросить масштаб'), 'выбор сохранён, размер восстановлен', async () => {
      assert.ok(Math.abs(await nodeWidth() - initial) < 1)
      assert.match(await page.locator('.detail h2').innerText(), /reviewer/)
      assert.deepEqual(app.errors, [])
    })
  })
}

scenario('Модель и effort получают независимые цвета в узле и меняются при повторе', async context => {
  const app = await openApp(context)
  const { page } = app
  await app.button('Открыть пример')
  const card = page.locator('.node[data-key="codex2"]')
  const model = card.locator('.model-badge')
  const effort = card.locator('.effort-badge')
  const colors = async badge => badge.evaluate(el => {
    const s = getComputedStyle(el)
    return [s.backgroundColor, s.color, s.borderColor]
  })

  for (const theme of ['светлая', 'тёмная']) {
    await check('Проверить бейджи, тема ' + theme, () => app.seek(90), 'первый выбор модели и effort', async () => {
      assert.equal(await model.innerText(), 'gpt-5.4')
      assert.equal(await effort.innerText(), 'medium')
      assert.match(await card.locator('.usage').innerText(), /36%/)
      assert.match(await card.innerText(), /ток\./)
    })
    const modelColor = await colors(model)
    const effortColor = await colors(effort)
    await app.seek(150)
    assert.equal(await effort.innerText(), 'high')
    assert.deepEqual(await colors(model), modelColor)
    assert.notDeepEqual(await colors(effort), effortColor)
    const high = await colors(effort)
    await app.seek(230)
    assert.equal(await model.innerText(), 'gpt-6')
    assert.notDeepEqual(await colors(model), modelColor)
    assert.deepEqual(await colors(effort), high)
    await app.seek(20)
    assert.equal(await card.locator('.model-badge').count(), 0)
    await app.button('К концу')
    await page.locator('.trace').screenshot({ path: 'test-results/' + (theme === 'светлая' ? 'light' : 'dark') + '.png' })
    await app.button('Сменить тему')
  }
  assert.deepEqual(app.errors, [])
})

scenario('Доступ ко всем уровням широкого графа в узком окне', async context => {
  const app = await openApp(context)
  const { page } = app
  const viewport = { width: 940, height: 680 }
  await page.setViewportSize(viewport)
  const board = page.locator('.board')
  const slider = page.getByRole('slider', { name: 'Горизонтальная прокрутка графа' })
  const last = page.locator('.node[data-key="snapshot"]')
  const position = () => board.evaluate(el => ({
    left: el.scrollLeft, max: el.scrollWidth - el.clientWidth,
    pageOverflow: document.documentElement.scrollWidth - innerWidth,
  }))
  async function checkSelected() {
    assert.equal(await last.getAttribute('aria-pressed'), 'true')
    await page.waitForFunction(() => {
      const area = document.querySelector('.board')
      const box = area.getBoundingClientRect()
      const card = area.querySelector('.node[aria-pressed=true]').getBoundingClientRect()
      return card.left >= box.left - 1 && card.right <= box.left + area.clientWidth + 1
        && card.top >= box.top - 1 && card.bottom <= box.top + area.clientHeight + 1
    })
  }
  async function checkLayout(axis) {
    const centers = await board.locator('.node').evaluateAll(nodes => Object.fromEntries(nodes.map(el => {
      const rect = el.getBoundingClientRect()
      return [el.dataset.key, { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 }]
    })))
    const chain = ['deep', 'planner', 'layout', 'review', 'snapshot']
    for (let i = 1; i < chain.length; i++) {
      const from = centers[chain[i - 1]]
      const to = centers[chain[i]]
      const cross = axis === 'x' ? 'y' : 'x'
      assert.ok(to[axis] - from[axis] > Math.abs(to[cross] - from[cross]), chain[i])
    }
    await checkSelected()
  }

  await check('Открыть пример', () => app.button('Открыть пример'), 'доступен поиск задач', async () => {
    assert.ok(await page.locator('.search').isVisible())
  })
  await check('Найти граф из пяти уровней', () => app.search('5 уровней'), 'есть горизонтальная прокрутка внутри графа', async () => {
    await slider.waitFor()
    const { max, pageOverflow } = await position()
    assert.ok(max > 0)
    assert.equal(pageOverflow, 0)
    assert.ok(Math.abs(Number(await slider.getAttribute('max')) - max) <= 1)
  })
  await check('Переместить ползунок в начало', () => app.horizontal('Home'), 'виден левый край графа', async () => {
    assert.equal((await position()).left, 0)
  })
  await check('Прокрутить колесо с Shift', app.scrollWheel, 'смещается только граф, а ползунок следует за ним', async () => {
    await page.waitForFunction(() => document.querySelector('.board').scrollLeft > 0)
    const { left, pageOverflow } = await position()
    assert.ok(Math.abs(Number(await slider.inputValue()) - left) <= 1)
    assert.equal(pageOverflow, 0)
  })
  await check('Переместить ползунок в конец', () => app.horizontal('End'), 'доступен крайний участник', async () => {
    const { left, max } = await position()
    assert.ok(Math.abs(max - left) <= 1)
    const view = await board.boundingBox()
    const card = await last.boundingBox()
    assert.ok(card.x >= view.x && card.x + card.width <= view.x + view.width + 1)
  })
  await check('Выбрать последнего участника', () => app.pick('snapshot'), 'карточка выделена', async () => {
    await checkSelected()
  })
  await check('Расположить граф вертикально', () => app.button('Расположить вертикально'), 'потомки ниже родителя', () => checkLayout('y'))
  await check('Расположить граф горизонтально', () => app.button('Расположить горизонтально'), 'потомки правее родителя', () => checkLayout('x'))
  await check('Развернуть граф', () => app.button('Развернуть граф'), 'граф занимает всё окно и выбор сохранён', async () => {
    const panel = await page.locator('.trace.expanded').boundingBox()
    assert.ok(panel.width >= viewport.width * 0.95 && panel.height >= viewport.height * 0.95)
    assert.ok(await page.getByRole('button', { name: 'Свернуть граф' }).isVisible())
    await checkSelected()
    await page.screenshot({ path: 'test-results/deep.png' })
  })
  await check('Вписать граф в развёрнутое окно', () => app.button('Вписать граф'), 'видны все пять уровней', async () => {
    await checkSelected()
    assert.equal((await position()).max, 0)
    await page.screenshot({ path: 'test-results/deep-fit.png' })
  })
  await check('Свернуть граф клавишей Escape', app.escape, 'участник выбран в исходной компоновке', async () => {
    assert.equal(await page.locator('.trace.expanded').count(), 0)
    assert.ok((await board.boundingBox()).width < viewport.width)
    await checkSelected()
    assert.ok(await page.locator('.detail').isVisible())
    assert.deepEqual(app.errors, [])
  })
})

scenario('Группы 193 исполнителей, постраничный выбор и сохранение активных участников', async context => {
  const app = await openApp(context, fakeProfile, 'wide')
  const { page } = app
  await page.setViewportSize({ width: 1340, height: 1000 })
  const group = page.locator('.node-group[data-group*="probable"]')
  const cli = page.locator('.node[data-key^="codex2:"]')
  const keys = () => cli.evaluateAll(nodes => nodes.map(n => n.dataset.key))
  const checkBand = async () => {
    assert.equal(await page.locator('.group-band').count(), 1)
    assert.ok(await page.locator('.group-band').evaluate(el => {
      const band = el.getBoundingClientRect()
      const members = document.querySelectorAll('.node-group[aria-expanded=true], .node[data-key^="codex2:"]')
      return members.length === 7 && [...members].every(node => {
        const card = node.getBoundingClientRect()
        return card.left >= band.left && card.top >= band.top && card.right <= band.right && card.bottom <= band.bottom
      })
    }))
  }
  const pinned = async () => {
    assert.ok(await page.locator('.node[data-key="Desktop:191"] [aria-label="В работе"]').isVisible())
    assert.ok(await page.locator('.node[data-key="Desktop:192"] [aria-label="Ошибка"]').isVisible())
  }

  await check('Развернуть граф 193 запусков', () => app.button('Развернуть граф'),
    'видны корень, активный и ошибочный узлы, однотипные участники собраны в шесть групп', async () => {
      assert.equal(await page.locator('.node-group').count(), 6)
      assert.equal(await page.locator('.node[data-key]').count(), 3)
      assert.equal(await group.getAttribute('aria-label'), 'codex2, запусков 130')
      assert.equal(await page.locator('.node-group[data-group*="id"]').getAttribute('aria-label'), 'codex2, запусков 3')
      assert.equal(await page.locator('.node-group[data-group*="native"]').count(), 4)
      assert.equal(await group.getAttribute('aria-expanded'), 'false')
      await pinned()
    })
  await check('Вписать группы', () => app.button('Вписать граф'), 'все группы видны целиком', async () => {
    await checkFit(page)
    await page.screenshot({ path: 'test-results/grouped.png' })
  })
  await check('Раскрыть вероятные запуски', () => app.groupAction(group, /^Раскрыть codex2/),
    'доступны первые шесть исполнителей', async () => {
      assert.equal(await group.getAttribute('aria-expanded'), 'true')
      assert.equal(await cli.count(), 6)
      await checkBand()
      await page.screenshot({ path: 'test-results/expanded-group.png' })
      await pinned()
    })
  const first = await keys()
  await check('Показать следующую страницу', () => app.groupAction(group, /^Следующая страница codex2/),
    'на экране ещё шесть участников без повторов', async () => {
      assert.equal(await cli.count(), 6)
      await checkBand()
      assert.equal(new Set([...first, ...await keys()]).size, 12)
    })
  const chosen = (await keys())[0]
  await check('Выбрать исполнителя на второй странице', () => app.pick(chosen),
    'выбранный узел сохраняется при перестроении', async () => {
      assert.equal(await page.locator('.node[aria-pressed=true]').getAttribute('data-key'), chosen)
    })
  await check('Свернуть группу', () => app.groupAction(group, /^Свернуть codex2/),
    'сохранились выбранный, активный и ошибочный участники', async () => {
      assert.equal(await group.getAttribute('aria-expanded'), 'false')
      assert.equal(await group.getAttribute('aria-label'), 'codex2, запусков 129')
      assert.equal(await page.locator('.group-band').count(), 0)
      assert.deepEqual(await keys(), [chosen])
      await pinned()
    })
  await check('Выйти из развёрнутого режима', app.escape, 'видна информация о выбранной сессии', async () => {
    assert.match(await page.locator('.detail h2').innerText(), /codex2/)
    assert.equal(await page.locator('aside .fork').count(), 1)
    assert.equal(await page.locator('aside .fork').getAttribute('data-key'), chosen)
  })
  await check('Перейти на шкалу времени', () => app.button('Время'),
    'отображаются 193 участника и корневая сессия', async () => {
      assert.equal(await page.locator('.tline').count(), 194)
      assert.deepEqual(app.errors, [])
    })
})

scenario('Порядок сессий при обновлении активности', async context => {
  const now = Date.now()
  function frame(step) {
    const session = (key, title, age, running = false) => {
      const updated = now - age * 1000
      return {
        key, title, created: updated - 60_000, updated,
        turn: { status: running ? 'inProgress' : 'completed', started: updated - 10_000, ended: running ? null : updated },
      }
    }
    const items = [
      session('a10', 'Альфа 10', step ? 1 : 8, true),
      session('a2', 'Альфа 2', 6, true),
      session('parent', 'Сборка приложения', 20),
      { ...session('child', 'Сборка WebKit', step ? 4 : 2, step < 2), parent: 'parent', source: 'agent', role: 'builder' },
      session('recent', 'Загрузка данных', 3),
      session('older', 'Анализ ошибок', 100),
      session('idle', 'Задача без событий', 980, true),
      { ...session('archive', 'Архив', 15), archived: true },
    ]
    return step ? items.reverse() : items
  }

  const app = await openApp(context, fakeProfile, [frame(0), frame(1), frame(2)])
  const { page } = app
  const titles = name => page.getByRole('group', { name, exact: true }).locator('.short').allTextContents()
  const active = ['Альфа 2', 'Альфа 10', 'Сборка приложения']
  const inactive = ['Загрузка данных', 'Анализ ошибок', 'Задача без событий']
  await page.locator('aside').waitFor()
  assert.deepEqual(await titles('Активные'), active)
  assert.deepEqual(await titles('Неактивные'), inactive)

  await check('Обновить время и порядок входных записей', () => app.button('Обновить'),
    'активные остаются по имени, завершённые по времени, выбор сохраняется', async () => {
      assert.deepEqual(await titles('Активные'), active)
      assert.deepEqual(await titles('Неактивные'), inactive)
      assert.equal(await page.locator('aside [aria-current=true] .short').innerText(), 'Сборка приложения')
    })

  await check('Завершить последний активный дочерний запуск', () => app.button('Обновить'),
    'задача переходит в неактивные по времени последнего события', async () => {
      assert.deepEqual(await titles('Активные'), active.slice(0, 2))
      assert.deepEqual(await titles('Неактивные'), [inactive[0], active[2], ...inactive.slice(1)])
      assert.equal(await page.locator('aside [aria-current=true] .short').innerText(), active[2])
      assert.deepEqual(app.errors, [])
    })
})

scenario('Выбор и раскрытие веток в списке сессий независимы', async context => {
  const app = await openApp(context)
  const { page } = app
  const sidebar = page.locator('aside')
  const row = key => sidebar.locator('[data-key="' + key + '"]')
  const selectRow = key => row(key).locator('.tree').click()
  const toggle = key => row(key).locator('button[aria-expanded]').click()
  const children = () => sidebar.locator('.fork .short').allTextContents()
  const selected = () => sidebar.locator('[aria-current=true] .short').innerText()

  await app.button('Открыть пример')
  await check('Выбрать корень кликом по названию', () => sidebar.getByText('Маршрут после паузы', { exact: true }).click(),
    'соседние и дочерние ветки остаются свёрнутыми', async () => {
      assert.deepEqual(await children(), [])
      assert.equal(await selected(), 'Маршрут после паузы')
    })
  await selectRow('csv')
  await check('Раскрыть другую задачу стрелкой', () => toggle('desktop'),
    'открывается один уровень, выбор и текущий граф не меняются', async () => {
      assert.deepEqual(await children(), ['scout', 'codex2', 'builder'])
      assert.equal(await selected(), 'Дубли при импорте CSV')
      assert.equal(await page.locator('h1').innerText(), 'Дубли при импорте CSV')
    })
  await selectRow('codex2')
  assert.deepEqual(await children(), ['scout', 'codex2', 'builder'])
  await check('Свернуть родителя выбранного исполнителя', () => toggle('desktop'),
    'остаётся только выбранный, его данные по-прежнему открыты', async () => {
      assert.deepEqual(await children(), ['codex2'])
      assert.equal(await selected(), 'codex2')
      assert.equal(await row('desktop').locator('button[aria-expanded]').getAttribute('aria-expanded'), 'false')
      assert.equal(await page.locator('.node[aria-pressed=true]').getAttribute('data-key'), 'codex2')
      await page.screenshot({ path: 'test-results/sidebar-selected.png' })
    })
  await toggle('desktop')
  await toggle('codex2')
  await selectRow('reviewer')
  await check('Свернуть всю ветку при выборе внука', () => toggle('desktop'),
    'остаётся непрерывный путь к выбору без соседей', async () => {
      assert.deepEqual(await children(), ['codex2', 'reviewer'])
      assert.equal(await selected(), 'reviewer')
      await app.button('Сменить тему')
      await page.screenshot({ path: 'test-results/sidebar-path.png' })
    })
  await check('Сменить выбор на другую задачу', () => selectRow('csv'),
    'ранее выбранный путь скрывается', async () => {
      assert.deepEqual(await children(), [])
      assert.equal(await selected(), 'Дубли при импорте CSV')
      assert.deepEqual(app.errors, [])
    })
})

scenario('Старые активные сессии и выбор из поиска за границей списка', async context => {
  const now = Date.now()
  const recent = Array.from({ length: 64 }, (_, i) => ({
    title: 'История ' + i, key: 'h' + i, created: now - 100_000, updated: now - i * 1000,
  }))
  const active = ['b', 'a'].map((key, index) => ({
    key, title: 'Одинаковое название', created: now - 720_000, updated: now - 420_000 - index,
    turn: { status: 'inProgress', started: now - 480_000, ended: null },
  }))
  const first = [...recent, ...active]
  const app = await openApp(context, fakeProfile, [first, first.slice().reverse()])
  const { page } = app
  await page.setViewportSize({ width: 940, height: 610 })
  const list = page.locator('aside')
  const ids = () => list.locator('[aria-label="Активные"] .session').evaluateAll(rows => rows.map(row => row.dataset.key))
  await list.waitFor()
  assert.deepEqual(await ids(), ['a', 'b'])
  assert.equal(await list.locator('[aria-label="Неактивные"] .session').count(), 60)
  await app.button('Обновить')
  assert.deepEqual(await ids(), ['a', 'b'])

  await app.search('История 63')
  const chosen = list.locator('[aria-current=true]')
  await chosen.getByText('История 63', { exact: true }).waitFor()
  const rect = await chosen.boundingBox()
  assert.ok(rect.y >= 46 && rect.y + rect.height <= 610)
  assert.ok(await list.evaluate(el => el.scrollWidth <= el.clientWidth))
  assert.deepEqual(app.errors, [])
})

scenario('Повреждённая дата одной сессии не мешает навигации по списку', async context => {
  const app = await openApp(context, fakeProfile, [[
    { key: 'bad-date', title: 'Нет даты', updated: 9_000_000_000_000_000 },
    { key: 'valid', title: 'Рабочая сессия' },
  ]])
  const { page } = app
  await page.locator('aside').waitFor()
  assert.equal(await page.locator('aside [data-key="bad-date"] time').innerText(), '—')
  await page.locator('aside').getByText('Рабочая сессия', { exact: true }).click()
  assert.equal(await page.locator('h1').innerText(), 'Рабочая сессия')
  assert.deepEqual(app.errors, [])
})

scenario('Перетаскивание разделителя не выделяет текст и не мешает потом его скопировать', async context => {
  const { page, button, errors } = await openApp(context)
  await button('Открыть пример')
  const divider = page.getByRole('separator', { name: 'Ширина списка задач' })
  const box = await divider.boundingBox()
  // WebKit can start a selection outside the handle despite user-select: none.
  // Chromium alone does not reproduce it, so also check the initiating event.
  await divider.evaluate(handle => handle.addEventListener('pointerdown', event => {
    window.resizePrevented = event.defaultPrevented
  }, { once: true }))

  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
  await page.mouse.down()
  await page.mouse.move(90, 300, { steps: 8 })
  await page.mouse.move(850, 75, { steps: 8 })
  assert.equal(await page.evaluate(() => getSelection().toString()), '')
  await page.mouse.up()
  assert.equal(await page.evaluate(() => window.resizePrevented), true)
  assert.equal(await page.evaluate(() => getSelection().toString()), '')
  assert.ok(await divider.evaluate(handle => document.activeElement === handle))
  await page.keyboard.press('ArrowLeft')
  assert.equal(await divider.getAttribute('aria-valuenow'), '504')

  const title = await page.locator('h1').boundingBox()
  await page.mouse.move(title.x + 1, title.y + title.height / 2)
  await page.mouse.down()
  await page.mouse.move(title.x + 125, title.y + title.height / 2, { steps: 6 })
  await page.mouse.up()
  assert.match(await page.evaluate(() => getSelection().toString()), /^Маршрут/)
  assert.deepEqual(errors, [])
})

scenario('Изменение ширины списка задач сохраняет выбор и подгоняет граф', async context => {
  const app = await openApp(context)
  const { page } = app
  const divider = page.getByRole('separator', { name: 'Ширина списка задач' })
  const drawer = {
    async dragTo(width) {
      const box = await divider.boundingBox()
      await page.mouse.move(box.x + box.width / 2, box.y + 100)
      await page.mouse.down()
      await page.mouse.move(width, box.y + 140, { steps: 4 })
      await page.mouse.up()
    },
    press: key => divider.press(key),
    reset: () => divider.dblclick(),
    async checkWidth(width) {
      await checkFit(page)
      assert.equal(await divider.getAttribute('aria-valuenow'), String(width))
      assert.equal(await page.locator('aside').evaluate(el => el.getBoundingClientRect().right), width)
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth))
    },
  }
  await app.button('Открыть пример')
  await app.pick('reviewer')
  await app.button('Вписать граф')
  await check('Потянуть разделитель за пределы исходной панели', () => drawer.dragTo(410),
    'список стал шире, выбранный участник сохранился', async () => {
      await drawer.checkWidth(410)
      assert.equal(await page.locator('aside [aria-current=true]').evaluate(el => el.parentElement.dataset.key), 'reviewer')
    })
  await check('Сузить окно до минимума', () => page.setViewportSize({ width: 940, height: 610 }),
    'области графа осталось 700 пикселей', () => drawer.checkWidth(240))
  await check('Попробовать расширить панель на пределе', () => drawer.press('ArrowRight'),
    'временное ограничение не меняет выбранную ширину', () => drawer.checkWidth(240))
  await check('Вернуть исходный размер окна', () => page.setViewportSize({ width: 1340, height: 850 }),
    'восстановлена предпочитаемая ширина', () => drawer.checkWidth(410))
  await check('Сдвинуть разделитель с клавиатуры', () => drawer.press('ArrowLeft'),
    'панель сузилась на один шаг', () => drawer.checkWidth(394))
  await check('Заново открыть приложение', async () => {
    await page.reload()
    await app.button('Открыть пример')
    await app.button('Вписать граф')
  }, 'сохранена ширина после изменения с клавиатуры', () => drawer.checkWidth(394))
  await check('Расширить до предела', () => drawer.press('End'),
    'ширина ограничена сверху', () => drawer.checkWidth(520))
  await check('Сузить до предела', () => drawer.press('Home'),
    'ширина ограничена снизу', () => drawer.checkWidth(216))
  await check('Дважды щёлкнуть по разделителю', drawer.reset,
    'восстановлена исходная ширина', () => drawer.checkWidth(264))
  assert.deepEqual(app.errors, [])
})
