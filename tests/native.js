[(() => {
  const page = document.querySelector('main')
  if (window.checkError) return 'error: ' + window.checkError
  if (!page) return ['loading', document.readyState, location.protocol, document.scripts.length,
    document.getElementById('app')?.childElementCount ?? 'no mount'].join(' ')
  const click = (node, next) => {
    node.click()
    window.checkStep = next
    return next
  }

  const ru = document.documentElement.lang === 'ru'
  const step = window.checkStep
  const sidebar = page.querySelector('aside')
  const row = key => sidebar?.querySelector('[data-key$=":' + key + '"]')
  const disclosure = row('one')?.querySelector('button[aria-expanded]')
  const children = sidebar?.querySelectorAll('.fork')
  if (!step) {
    const choose = page.querySelector('.empty .primary')
    return choose && !choose.disabled ? click(choose, 'choose-profile') : 'waiting for first launch'
  }
  if (step === 'choose-profile') {
    const form = page.querySelector('.profile-form')
    if (!form) return step
    const input = form.querySelector('input')
    input.value = 'Synthetic'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    form.querySelector('[data-color="purple"]').click()
    return click(form.querySelector('button[type=submit]'), 'connect-profile')
  }
  if (step === 'connect-profile') {
    const groups = sidebar?.querySelectorAll('.project')
    if (groups?.length !== 3 || !groups[0].contains(row('alpha')) || !groups[1].contains(row('one'))) {
      return 'reading projects'
    }
    if (groups[1].querySelector('.project-name')?.textContent !== 'Atlas' ||
        groups[1].querySelector('.project-count b')?.textContent !== '1') return 'checking project activity'

    const divider = page.querySelector('[role=separator]')
    window.drawerWidth = divider.parentElement.getBoundingClientRect().width
    divider.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
    window.checkStep = 'resize-drawer'
    return 'resize-drawer'
  }
  if (step === 'resize-drawer') {
    const divider = page.querySelector('[role=separator]')
    const width = divider.parentElement.getBoundingClientRect().width
    if (width <= window.drawerWidth || width !== Number(divider.getAttribute('aria-valuenow'))) {
      return [step, document.visibilityState, 'viewport', document.documentElement.clientWidth,
        'width', window.drawerWidth, width, 'max', divider.getAttribute('aria-valuemax')].join(' ')
    }
    divider.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    return click(page.querySelector('.switcher button:last-child'), 'activity-list')
  }
  if (step === 'activity-list') {
    const active = sidebar?.querySelector(ru ? '[aria-label="Активные"]' : '[aria-label="Active"]')
    if (active?.querySelector('.source-icon[data-color=purple][title=Synthetic]') &&
        active.querySelector('.short')?.textContent === 'Alpha' && active.contains(row('one')) &&
        sidebar.querySelector(ru ? '[aria-label="Неактивные"]' : '[aria-label="Inactive"]')?.contains(row('old')) && children.length === 0) {
      return click(row('old').querySelector('.tree'), 'select-root')
    }
    return 'reading profiles'
  }
  if (step === 'select-root' && page.querySelector('h1')?.textContent === 'Older task' && !children.length) {
    return click(disclosure, 'expand')
  }
  if (step === 'expand' && children.length === 2 && row('old').querySelector('[aria-current=true]')) {
    return click(row('two').querySelector('.tree'), 'select-child')
  }
  if (step === 'select-child' && row('two').querySelector('[aria-current=true]')) {
    return click(disclosure, 'collapse')
  }
  if (step === 'collapse' && children.length === 1 && row('two')?.querySelector('[aria-current=true]') &&
      disclosure.getAttribute('aria-expanded') === 'false') {
    return click(row('one').querySelector('.tree'), 'selected-path')
  }
  if (step === 'selected-path' && children.length === 0) {
    const child = page.querySelector('.node[data-key$=":two"]')
    if (child && page.querySelectorAll('.node').length === 3) {
      const board = page.querySelector('.board')
      const viewport = document.documentElement.clientWidth
      if (page.clientWidth < viewport) return ['unused width', viewport, page.clientWidth].join(' ')
      if (board.scrollWidth > board.clientWidth || board.scrollHeight > board.clientHeight) {
        return ['unexpected overflow', document.visibilityState, viewport, page.clientWidth,
          board.clientWidth, board.clientHeight, board.scrollWidth, board.scrollHeight].join(' ')
      }
      window.initialCard = child.getBoundingClientRect()
      board.dispatchEvent(new WheelEvent('wheel', { deltaX: 36, deltaY: 28, bubbles: true, cancelable: true }))
      window.checkStep = 'pan'
      return 'pan'
    }
  }
  if (step === 'pan') {
    const box = page.querySelector('.node[data-key$=":two"]').getBoundingClientRect()
    if (Math.abs(window.initialCard.x - box.x - 36) < 1 && Math.abs(window.initialCard.y - box.y - 28) < 1) {
      return click(page.querySelector(ru ? '[aria-label="Вписать граф"]' : '[aria-label="Fit graph"]'), 'fit')
    }
  }
  if (step === 'fit') {
    const box = page.querySelector('.node[data-key$=":two"]').getBoundingClientRect()
    if (Math.abs(window.initialCard.x - box.x) < 1 && Math.abs(window.initialCard.y - box.y) < 1) {
      return click(page.querySelector(ru ? '[aria-label="Увеличить масштаб"]' : '[aria-label="Zoom in"]'), 'zoom-in')
    }
  }
  if (step === 'zoom-in') {
    const child = page.querySelector('.node[data-key$=":two"]')
    if (child?.getBoundingClientRect().width > window.initialCard.width) {
      return click(page.querySelector(ru ? '[aria-label="Сбросить масштаб"]' : '[aria-label="Reset zoom"]'), 'zoom-reset')
    }
  }
  if (step === 'zoom-reset') {
    const child = page.querySelector('.node[data-key$=":two"]')
    if (Math.abs(child?.getBoundingClientRect().width - window.initialCard.width) < 1) return click(child, 'child')
  }
  if (step === 'child') {
    const text = page.querySelector('.event p')
    const time = [...page.querySelectorAll('.title-row button')].find(el => el.textContent.includes(ru ? 'Время' : 'Time'))
    if (text?.textContent === 'Local check <img src=x>' && !text.querySelector('img') && time) return click(time, 'timeline')
  }
  if (step === 'timeline' && page.querySelectorAll('.tline').length === 3) {
    return click(document.querySelectorAll('nav button')[2], 'statistics')
  }
  if (step === 'statistics' && page.querySelectorAll('.chart .col').length === 7) {
    if (page.querySelector('.profiles')?.textContent.includes('Synthetic')) {
      return click(document.querySelectorAll('nav button')[4], 'settings')
    }
  }
  if (step === 'settings' && page.querySelector('.item .identity[data-color=purple]')) {
    return click(page.querySelector('.item button'), 'edit')
  }
  if (step === 'edit' && page.querySelector('.profile-form input')?.value === 'Synthetic') {
    return click(page.querySelector('.profile-form .remove'), 'remove')
  }
  if (step === 'remove' && page.querySelector('.profile-form .actions p')) {
    return click(page.querySelector('.profile-form .remove'), 'confirm-removal')
  }
  if (step === 'confirm-removal' && !page.querySelector('[data-source]') && !page.querySelector('.profile-form')) {
    return click(document.querySelectorAll('nav button')[0], 'empty')
  }
  if (step === 'empty' && page.querySelector('.empty .primary')) return 'passed'
  return step
})()]
