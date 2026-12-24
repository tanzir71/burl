const find = (selector, root = document) => root.querySelector(selector)
const all = (selector, root = document) => root.querySelectorAll(selector)
const theme = matchMedia('(prefers-color-scheme: dark)')
function syncTheme() {
  document.documentElement.dataset.theme = theme.matches ? 'dark' : 'light'
}
syncTheme()
theme.addEventListener('change', syncTheme)

const menu = find('.menu')
menu.onclick = () => menu.setAttribute('aria-expanded', menu.getAttribute('aria-expanded') !== 'true')
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    menu.click()
    menu.focus()
  }
})
all('#links a').forEach(link => link.onclick = () => menu.setAttribute('aria-expanded', false))

let noticeTimer
all('[data-copy]').forEach(button => button.onclick = async () => {
  const notice = find('#notice')
  const source = button.dataset.target ? document.getElementById(button.dataset.target) : find('code', button)
  const text = source ? source.textContent : location.href.split('#')[0]
  try {
    await navigator.clipboard.writeText(text)
    notice.textContent = 'Copied'
  } catch {
    window.prompt('Copy this text', text)
  }
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => notice.textContent = '', 1800)
})

const search = find('input[type=search]')
if (search) {
  search.oninput = () => {
    const term = search.value.trim().toLowerCase()
    all('[data-skill]').forEach(link => link.hidden = !link.textContent.toLowerCase().includes(term))
    all('aside h2, .catalogue h2').forEach(heading => {
      let next = heading.nextElementSibling
      while (next?.hidden && next.matches('a')) next = next.nextElementSibling
      heading.hidden = !next?.matches('a')
    })
    find('aside p').hidden = !!find('aside a[data-skill]:not([hidden])')
  }
  all('button[data-shell]').forEach(button => button.onclick = () => {
    find('.detail').dataset.shell = button.dataset.shell
    all('button[data-shell]').forEach(other => other.setAttribute('aria-pressed', other === button))
  })
}

function previews() {
  const runs = Array.from(all('.replay'), script => JSON.parse(script.textContent))
  const chips = all('[data-run]')
  const mobile = matchMedia('(max-width: 899px)')
  const reduced = matchMedia('(prefers-reduced-motion: reduce)')
  let selected = 0
  let timers = []
  const text = (selector, value) => all(selector).forEach(node => node.textContent = value)
  function render(index, play) {
    timers.forEach(clearTimeout)
    timers = []
    selected = index
    const run = runs[index]
    const short = mobile.matches
    const reveal = (node, ms) => {
      if (!play || reduced.matches || !ms) return
      node.dataset.pending = ''
      timers.push(setTimeout(() => delete node.dataset.pending, ms))
    }
    chips.forEach((chip, i) => chip.setAttribute('aria-pressed', i === index))
    text('[data-title]', run.title)
    text('[data-project]', run.folder)
    text('[data-folder]', run.folder + ', main')
    text('[data-path]', '~/code/' + run.folder)
    text('.request strong', run.prompt)
    text('.request small', run.caption)
    text('.summary strong', run.steps.length + ' steps')
    text('.summary span', run.summary)
    text('.outcome', run.end)
    text('.run span', short ? 'Run' : 'Run, stop where marked')
    const history = find('.history')
    history.replaceChildren()
    for (const [command, time, output] of run.history) {
      const block = document.createElement('div')
      for (const [tag, value] of [['small',time],['strong',command],['pre',output]]) {
        if (!value) continue
        const line = document.createElement(tag)
        line.textContent = value
        block.append(line)
      }
      history.append(block)
    }
    const steps = find('.steps')
    steps.replaceChildren()
    const message = find('.needs-model')
    message.hidden = !run.needsModel
    find('.sheet').hidden = !!run.needsModel
    delete message.dataset.pending
    if (run.needsModel) {
      find('p', message).textContent = run.needsModel
      reveal(message, 350)
    }
    for (const [time, status, label, compact, code, risk, result] of run.steps) {
      const row = find('#step').content.firstElementChild.cloneNode(true)
      const [symbol, title, command, badge, state] = row.children
      row.className = status
      if (status !== 'waiting') {
        const icons = find('#symbols').content.children
        symbol.append(icons[status === 'done' ? 0 : 1].cloneNode(true))
      }
      title.textContent = short && compact ? compact : label
      command.textContent = code
      badge.textContent = short && risk === 'Leaves this machine' ? 'Leaves' : risk
      if (short && risk === 'Reads only') badge.textContent = ''
      badge.className = {'Changes files':'warn','Hard to undo':'danger','Leaves this machine':'leaves','Reads only':'muted'}[risk] || ''
      if (!short && badge.className) {
        const icon = find('.' + badge.className + ' svg', find('#risks').content)
        if (icon) badge.prepend(icon.cloneNode(true))
      }
      state.textContent = result
      reveal(row, time)
      steps.append(row)
    }
    for (const node of all('.sheet .keys, .outcome')) {
      delete node.dataset.pending
      reveal(node, (run.steps.at(-1)?.[0] ?? 350) + 250)
    }
  }
  chips.forEach((chip, i) => chip.onclick = () => {
    chip.scrollIntoView({inline:'nearest', block:'nearest'})
    render(i, true)
  })
  mobile.addEventListener('change', () => render(selected, false))
  reduced.addEventListener('change', () => render(selected, false))
  render(0, false)
}
if (find('.showcase')) previews()
