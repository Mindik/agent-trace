import type { Detail, Entry, Project, Run, Snapshot } from './model'

// Times below are seconds from the beginning of a synthetic seven-minute trace.
type Line = [number, 'user' | 'commentary' | 'final_answer', string]
  | [number, 'command', string, string, number]
interface Session {
  key: string
  title: string
  start: number
  end?: number
  profile?: 'Desktop' | 'codex2'
  parent?: string
  project?: string
  write?: boolean
  archived?: boolean
  tokens: number
  used: number | null
  turns?: [number, string, string][]
}

export function demo(now: number, language: 'en' | 'ru' = 'ru'): { snapshot: Snapshot; details: Record<string, Detail> } {
  const runs: Run[] = []
  const details: Record<string, Detail> = {}
  const at = (second: number) => now + (second - 420) * 1000
  const localized = (ru: string, en: string) => language === 'ru' ? ru : en
  const editor = { id: 'studio', name: localized('Редактор', 'Editor'), position: 2 }
  const projects: Record<string, Project> = {
    desktop: { id: 'routes', name: localized('Навигация', 'Navigation'), position: 0 },
    deep: { id: 'trace', name: 'AgentTrace', position: 1 },
    csv: editor, updates: editor,
  }

  function add(session: Session, lines: Line[]) {
    const { key, title, start, end, profile = 'Desktop', parent = null, project = 'trail-map' } = session
    const cwd = '~/work/' + project
    const agent = parent !== null && key !== 'codex2'
    const ownerPath = runs.find(r => r.key === parent)?.agent_path ?? '/root'
    const turns = session.turns ?? [[start, 'gpt-6', 'high']]
    const settings = turns.map(([time, model, effort]) => ({
      at: at(time), ordinal: (time - start) * 2, model, effort, cwd,
    }))
    const latest = settings[settings.length - 1]!
    const ended = end == null ? null : at(end)

    runs.push({
      key, title, profile, profile_id: profile, parent, cwd,
      project: projects[key] ?? null,
      source: agent ? 'agent' : profile === 'Desktop' ? 'desktop' : 'exec',
      evidence: agent ? 'native' : parent ? 'id' : null,
      role: agent ? key : null, agent_path: agent ? ownerPath + '/' + key : '/root',
      mode: session.write ? 'workspace-write' : 'read-only',
      branch: project === 'trail-map' ? 'fix/pause-route' : 'main',
      created: at(start), updated: ended ?? now, archived: session.archived ?? false,
      model: latest.model, effort: latest.effort, tokens: session.tokens,
      turn: {
        status: ended == null ? 'inProgress' : 'completed', started: latest.at, ended,
        duration: ended == null ? null : ended - latest.at,
      },
    })

    const events = lines.map(([time, kind, text, output, duration], index): Entry => ({
      id: key + '-' + index, ordinal: (time - start) * 2 + 1, at: at(time), text,
      kind: kind === 'command' || kind === 'user' ? kind : 'assistant',
      phase: kind === 'commentary' || kind === 'final_answer' ? kind : null,
      output: output ?? null, duration: duration ?? null, cwd: kind === 'command' ? cwd : null,
      exit: kind === 'command' ? 0 : null, status: kind === 'command' ? 'completed' : null,
    }))

    details[key] = {
      events, settings, more: false, available: true, handoffs: [],
      context: session.used == null ? null : { used: session.used, limit: 128_000 },
    }
  }

  const check = localized(
    'Проверь, почему после паузы пропадает маршрут. Что происходит, если сервер не прислал новый план? Файлы не меняй.',
    'Find out why the route disappears after a pause. What happens if the server omits the route plan? Leave the files unchanged.',
  )
  const finding = localized(
    'При возобновлении навигации resetRoute() очищает план. Если ID расчёта прежний, сервер может не прислать план повторно. В этом случае стоит сохранить маршрут.',
    'When navigation resumes, resetRoute() clears the plan. The server may omit the plan if the calculation ID is unchanged. Keep the current route in that case.',
  )
  add({
    key: 'desktop', title: localized('Маршрут после паузы', 'Route after a pause'),
    start: 0, write: true, tokens: 84_500, used: 72_960,
  }, [
    [0, 'user', localized(
      'После паузы в навигации с карты пропадает пеший маршрут. Найди причину, исправь и проверь.',
      'The hiking route disappears from the map when I resume navigation. Find the cause, fix it and test the fix.',
    )],
    [5, 'commentary', localized(
      'Сверю контракт API с тем, как приложение восстанавливает маршрут.',
      'I’ll compare the API contract with how the app restores the route.',
    )],
    [67, 'command', 'codex2 exec --json --sandbox read-only "' + check + '"',
      '{"type":"thread.started","thread_id":"codex2"}\n' + finding, 200_000],
    [270, 'commentary', localized(
      'Причина подтверждена. Проверяю, что при выборе другой тропы старый маршрут исчезает.',
      'I’ve confirmed the cause. I’m checking that choosing another trail clears the old route.',
    )],
    [402, 'command', 'git diff --stat', 'src/route.ts       |  6 ++++--\ntests/route.spec.ts | 14 ++++++++++++++', 67],
    [414, 'commentary', localized('Правка готова, жду результаты тестов.', 'The fix is ready. I’m waiting for the test results.')],
  ])
  add({
    key: 'scout', title: localized('Контракт API', 'API contract'), parent: 'desktop',
    start: 8, end: 105, turns: [[8, 'gpt-5.4', 'low']], tokens: 19_360, used: 14_500,
  }, [
    [16, 'command', 'rg -n "routePlan" src/api', 'src/api/trail.ts:23:  routePlan?: RoutePlan', 89],
    [32, 'commentary', localized(
      'Поле плана необязательное, проверяю примеры ответов.',
      'The route plan is optional. I’m checking sample responses.',
    )],
  ])
  add({
    key: 'builder', title: localized('Правка маршрута', 'Route fix'), parent: 'desktop',
    start: 235, write: true, turns: [[235, 'gpt-6.3-astra', 'xhigh']], tokens: 60_800, used: 42_100,
  }, [
    [259, 'commentary', localized(
      'Перед сбросом плана проверяю, изменился ли ID тропы или расчёта.',
      'I’m checking whether the trail ID or calculation ID changed before clearing the plan.',
    )],
    [338, 'command', 'npm test -- route', 'PASS tests/route.spec.ts\n6 tests passed', 3120],
    [390, 'commentary', localized(
      'Добавил тест на повторный расчёт. Запускаю остальные проверки.',
      'I’ve added a test for route recalculation. I’m running the remaining checks.',
    )],
  ])
  add({
    key: 'codex2', title: localized('Проверка сброса', 'Route reset check'), profile: 'codex2', parent: 'desktop',
    start: 68, end: 266, tokens: 83_540, used: 46_080,
    turns: [[68, 'gpt-5.4', 'medium'], [119, 'gpt-5.4', 'high'], [210, 'gpt-6', 'high']],
  }, [
    [68, 'user', check],
    [80, 'command', 'rg -n "resetRoute" src/', 'src/route.ts:106: resetRoute()\nsrc/trail.ts:48: resetRoute()', 82],
    [92, 'commentary', localized(
      'Нашёл два места сброса маршрута. Проверяю обработчик выхода из паузы.',
      'I found two places that clear the route. I’m checking the resume handler.',
    )],
    [133, 'command', 'sed -n "105,107p" src/route.ts', 'function resume() {\n  resetRoute()\n}', 49],
    [176, 'commentary', localized(
      'При выходе из паузы маршрут сбрасывается всегда. Проверяю поведение при новом расчёте.',
      'Resuming navigation always clears the route. I’m checking what happens on recalculation.',
    )],
    [265, 'final_answer', finding],
  ])
  add({
    key: 'reviewer', title: localized('Проверка API', 'API review'), profile: 'codex2', parent: 'codex2',
    start: 85, end: 200, turns: [[85, 'gpt-5.4', 'medium']], tokens: 12_800, used: 9500,
  }, [
    [97, 'commentary', localized('Проверяю переход между двумя планами.', 'I’m checking how the app switches between plans.')],
    [135, 'command', 'rg -n "calculationId" tests/route.spec.ts', '55:  expect(plan.calculationId).toBe(nextId)', 61],
  ])

  function message(time: number, owner: string, agent: string, text: string, reply = false) {
    const path = runs.find(r => r.key === agent)!.agent_path!
    const sender = runs.find(r => r.key === owner)!.agent_path!
    const handoff = {
      timestamp: new Date(at(time)).toISOString(), from: reply ? path : sender, to: reply ? sender : path, text,
    }
    details[owner]!.handoffs.push(handoff)
    details[agent]!.handoffs.push(handoff)
  }

  message(8, 'desktop', 'scout', localized(
    'Проверь, обязательно ли поле маршрута в ответе сервера.',
    'Check whether the server must include the route plan in the response.',
  ))
  message(85, 'codex2', 'reviewer', localized(
    'Проверь, есть ли сценарий с той же тропой и новым расчётом.',
    'Check whether the tests cover recalculating the route on the same trail.',
  ))
  message(104, 'desktop', 'scout', localized(
    'Сервер может пропустить план, если он остался прежним.',
    'The server can omit the plan if it hasn’t changed.',
  ), true)
  message(199, 'codex2', 'reviewer', localized(
    'При новом расчёте нужно сбросить старый план.',
    'The app needs to clear the old plan when it recalculates the route.',
  ), true)
  message(235, 'desktop', 'builder', localized(
    'Сохрани план при прежнем ID расчёта. При смене тропы старый маршрут сбрасывай.',
    'Keep the plan if the calculation ID is unchanged. Clear the route when the hiker picks another trail.',
  ))

  // A nested branch for checking layout, handoff direction and selection.
  const path = [
    ['deep', localized('Проверка графа · 5 уровней', 'Graph check · 5 levels'), 'desktop', 'gpt-6', 'high',
      localized('Проверь, как граф показывает длинную цепочку исполнителей.', 'Check how the graph displays a long chain of agents.')],
    ['planner', localized('План проверки', 'Test plan'), 'deep', 'gpt-6.3-astra', 'xhigh',
      localized('Проверь, как меняется расположение при повороте.', 'Check how the layout changes when you switch orientation.')],
    ['layout', localized('Раскладка дерева', 'Tree layout'), 'planner', 'gpt-5.4', 'medium',
      localized('Рассчитай координаты узлов обеих раскладок.', 'Calculate the node positions in both layouts.')],
    ['review', localized('Проверка границ', 'Bounds check'), 'layout', 'gpt-6', 'high',
      localized('Проверь, не перекрываются ли узлы в конце ветки.', 'Check for overlapping nodes at the end of the branch.')],
    ['snapshot', localized('Снимок последнего узла', 'Final node screenshot'), 'review', 'gpt-5.4', 'low',
      localized('Проверь видимость последнего узла в узком окне.', 'Check that the last node is visible in a narrow window.')],
  ] as const
  for (const [level, [key, title, owner, model, effort, text]] of path.entries()) {
    const start = -1800 + level * 20
    const end = -1420 - level * 20
    const result = level === path.length - 1
      ? localized('Последний узел виден целиком. Подпись и показатели помещаются.', 'The entire last node is visible, including its label and metrics.')
      : localized('Проверка пройдена. Все пять уровней доступны в обеих раскладках.', 'The check passed. All five levels are accessible in both layouts.')
    add({ key, title, project: 'agent-trace', parent: level ? owner : undefined, start, end,
      turns: [[start, model, effort]], tokens: 48000 - level * 6000, used: 29000 - level * 3200,
    }, [
      [start + 1, level ? 'commentary' : 'user', level
        ? localized('Сверяю координаты узлов с границами области графа.', 'I’m checking that the nodes fit within the graph area.')
        : text],
      [end, 'final_answer', result],
    ])
    if (level) {
      message(start, owner, key, text)
      message(end, owner, key, result, true)
    }
  }

  const history = [
    ['csv', localized('Дубли при импорте CSV', 'Duplicate CSV rows'), 'shelf', 1,
      localized('Повторный импорт теперь пропускает строки с тем же ключом.', 'Reimporting a file now skips rows with duplicate keys.')],
    ['theme', localized('Новая тема редактора', 'New editor theme'), 'studio', 4,
      localized('Тёмная тема учитывает системную настройку.', 'The editor now follows the system dark mode setting.')],
    ['search', localized('Поиск по истории', 'History search'), 'catalog', 25,
      localized('Поиск находит задачи без учёта регистра.', 'Task search is now case-insensitive.')],
    ['linux', localized('Сборка для Linux', 'Linux build'), 'shelf', 49,
      localized('Сборка прошла. Проверил содержимое пакета.', 'The build passed. I verified the package contents.')],
    ['updates', localized('Проверка обновлений', 'Update check'), 'studio', 75,
      localized('При отсутствии сети показывается время последней проверки.', 'When offline, the app shows the time of the last update check.')],
    ['queue', localized('Очередь уведомлений', 'Notification queue'), 'portal', 122,
      localized('Уведомления отправляются в порядке поступления.', 'The app sends notifications in the order they arrive.')],
    ['sync', localized('Ускорение синхронизации', 'Faster sync'), 'catalog', 198,
      localized('Повторная синхронизация обрабатывает только изменения.', 'Each sync now processes only changes since the previous sync.')],
  ] as const

  for (const [key, title, project, hours, result] of history) {
    const start = -hours * 3600
    add({
      key, title, project, start, end: start + 188, archived: key === 'sync',
      profile: key === 'theme' || key === 'linux' ? 'codex2' : 'Desktop',
      tokens: 94_000 + hours * 650, used: key === 'sync' ? null : 32_000 + hours * 125,
    }, [
      [start, 'user', localized(`Проверь задачу «${title}» в проекте ${project}.`, `Check the task “${title}” in ${project}.`)],
      [start + 186, 'final_answer', result],
    ])
  }

  const snapshot: Snapshot = {
    runs, revision: 1,
    sources: [
      { id: 'Desktop', name: 'Desktop', icon: 'device-desktop', color: 'blue', directory: '~/.codex', state: 'ready' },
      { id: 'codex2', name: 'codex2', icon: 'terminal', color: 'purple', directory: '~/.codex-cli', state: 'ready' },
    ],
  }
  return { snapshot, details }
}
