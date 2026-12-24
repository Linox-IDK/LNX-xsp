'use strict'
const { invoke } = window.__TAURI__.core
const page = document.getElementById('page')
const PAGES = [['play', '抜', 'Play'], ['settings', '刃', 'Settings'], ['presets', '型', 'Presets'], ['log', '録', 'Log'], ['files', '蔵', 'Files']]
const SWITCHES = 'Switches'

let S = null // the backend's state
let at = 'play'
let cat = null
let find = ''
let open = null // the preset shown open
let status = { running: false, left: null, run: { going: false, code: null, said: '' } }
let most = 0 // the most shaders seen waiting in this run
const pending = new Map() // option -> new value
const flips = new Map() // switch -> new value, or null for off

/** An element: el('p.note', {title: 'x'}, 'text', child). Text only ever goes in as text. */
function el(what, props, ...kids) {
  const [tag, ...classes] = what.split('.')
  const e = document.createElement(tag)
  if (classes.length) e.className = classes.join(' ')
  for (const [k, v] of Object.entries(props || {})) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v)
    else if (v === true) e.setAttribute(k, '')
    else if (v !== false && v != null) e.setAttribute(k, v)
  }
  e.append(...kids.flat(9).filter(k => k != null && k !== false))
  return e
}

let toastTimer
function toast(text, bad) {
  const t = document.getElementById('toast')
  t.textContent = text
  t.className = bad ? 'on bad' : 'on'
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => { t.className = '' }, bad ? 7000 : 3500)
}
const say = e => { const t = String(e); return t.charAt(0).toUpperCase() + t.slice(1) }
/** Runs a command; what it refuses is said, and gives undefined. */
async function ask(name, args) {
  try { return await invoke(name, args) } catch (e) { toast(say(e) + '.', true) }
}

const rows = () => S.categories.flatMap(c => c.rows)
const rowOf = key => rows().find(r => r.key === key)
const valueOf = row => pending.has(row.key) ? pending.get(row.key) : row.value

function set(row, value) {
  if (value === row.value && !row.unknown) pending.delete(row.key)
  else pending.set(row.key, value)
  bar()
}
function bar() {
  const n = pending.size + flips.size
  document.getElementById('bar').hidden = !n
  document.getElementById('pending').textContent = `${n} ${n === 1 ? 'change' : 'changes'} not saved`
}
async function save() {
  const changes = [...pending].map(([key, value]) => ({ key, value }))
  const switches = [...flips].map(([name, value]) => ({ name, value }))
  if (!changes.length && !switches.length) return true
  const made = await ask('save', { changes, switches })
  if (made === undefined) return false
  pending.clear(); flips.clear(); bar()
  await load()
  toast(made ? 'Saved. The files as they were are in Files, under Copies.' : 'Saved.')
  return true
}
async function load() { S = await invoke('state'); draw() }

// ---- Play ----
function shaderText() {
  if (!S.cache) return 'No folder chosen yet. '
  return { ready: 'Built, no long wait', maybe: 'May build again: the program is newer', cold: 'To be built: the first start is long (about 30 minutes)' }[S.shaders]
}
const building = () => status.running && status.left > 50
function headline() {
  if (S.game_problem) return [say(S.game_problem) + '.', true]
  if (building()) return ['Stay in the menu until the shaders are built, or the world stays black.']
  if (status.running) return ['The game is running. Settings can be saved again when it is closed.']
  if (status.run.code) return [`The game closed with error ${status.run.code}. ${why(status.run.said)}`, true]
  if (S.problem) return [S.problem, true]
  return ['Settings are read at the start. Change them here first, or with F10 in the game.']
}
/** The start script's own explanation, where it gave one. */
function why(said) {
  const lines = (said || '').split('\n').map(l => l.trim()).filter(Boolean)
  const i = lines.findIndex(l => l.startsWith('THE GAME CLOSED WITH ERROR'))
  return (i >= 0 && lines.slice(i + 1).find(l => !l.startsWith('crash log kept'))) || 'The log says what happened.'
}
function ring(left) {
  most = Math.max(most, left)
  const done = 1 - left / most
  const ns = 'http://www.w3.org/2000/svg'
  const svg = document.createElementNS(ns, 'svg')
  svg.setAttribute('viewBox', '-50 -50 100 100')
  const N = 36
  for (let i = 0; i < N; i++) {
    const r = document.createElementNS(ns, 'rect')
    for (const [k, v] of Object.entries({ x: -3, y: -49, width: 6, height: 6, transform: `rotate(${i * 360 / N}) rotate(45 0 -46)` })) r.setAttribute(k, v)
    if (i / N < done) r.setAttribute('class', 'on')
    svg.append(r)
  }
  const t = document.createElementNS(ns, 'text')
  t.setAttribute('y', 6)
  t.textContent = Math.floor(done * 100) + '%'
  svg.append(t)
  return el('div.ring', null, svg, el('p', null, `Building shaders: ${left.toLocaleString('en')} left.`))
}
async function start(safe) {
  if (!S.cache) { toast('Choose where the shader cache goes first.', true); return }
  if (!await save()) return
  most = 0
  if (await ask('play_game', { launch: S.launch, safe }) === undefined) return
  status = { running: true, left: null, run: { going: true, code: null, said: '' } }
  draw()
}
async function launch(change) {
  Object.assign(S.launch, change)
  await ask('set_launch', { launch: S.launch })
  draw()
}
function title() {
  return el('div.name', { role: 'heading', 'aria-level': 1, 'aria-label': 'LNX-XSP' }, el('span.up', { 'aria-hidden': 'true' }, 'LNX-XSP'), el('span.down', { 'aria-hidden': 'true' }, 'LNX-XSP'))
}
function playPage() {
  const [text, bad] = headline()
  const busy = status.running
  const rate = rowOf('frame_rate')
  const missing = S.runtimes.filter(r => !r.there && !r.unused).length
  const kinds = [...new Set(S.runtimes.filter(r => r.there && !r.unused).map(r => r.kind))]
  const fact = (name, ...what) => [el('dt', null, name), el('dd', null, ...what)]
  const button = building() ? ring(status.left)
    : S.game_problem ? el('button.draw', { onclick: chooseGame }, el('b', null, '蔵'), 'CHOOSE THE GAME')
    : el('button.draw', { disabled: busy, onclick: () => start(false) }, el('b', null, '抜刀'), busy ? 'DRAWN · RUNNING' : 'DRAW · PLAY')
  return el('section.play', null, title(), el(bad ? 'p.say.bad' : 'p.say', null, text), button,
    el('div.pick', null,
      el('span', null, 'Console'),
      el('div.seg', null, [[true, 'Series S'], [false, 'Series X']].map(([v, t]) =>
        el('button', { 'aria-pressed': String(v === S.launch.series_s), disabled: busy, onclick: () => launch({ series_s: v }) }, t))),
      el('span', null, 'Resolution'),
      el('select', { disabled: busy, 'aria-label': 'Resolution', onchange: e => launch({ size: e.target.value }) },
        S.sizes.map(s => el('option', { value: s, selected: s === S.launch.size }, s.replace('x', ' × ')))),
      rate && [el('span', null, 'Frame cap'), control(rate, busy)]),
    el('dl.facts', null,
      fact('Card', S.card.name ? `${S.card.name}, ${Math.round(S.card.vram_mb / 1024)} GB` : 'Not found'),
      fact('Upscalers', kinds.length ? kinds.join(' and ') + ' ready' : 'None found', missing > 0 && `, ${missing} ${missing === 1 ? 'file' : 'files'} missing`),
      fact('Shaders', shaderText(), !S.cache && [el('button.link', { onclick: () => cache(true) }, 'Use the package folder'), ' or ', el('button.link', { onclick: () => cache(false) }, 'choose another')]),
      S.safe && !busy && fact('Trouble?', el('button.link', { onclick: () => start(true) }, 'Start without the extra switches')),
      !busy && status.run.code && fact('Last run', el('button.link', { onclick: () => go('log') }, 'Read the log'))))
}
async function chooseGame() { if (await ask('choose_game')) await load() }
async function cache(here) { if (await ask('choose_cache', { here })) await load() }

// ---- Settings ----
const nice = v => ({ dlss: 'DLSS', fsr: 'FSR', 'dlss-rr': 'DLSS-RR', mvfg: 'MVFG', xess: 'XeSS' })[v] || (/^[a-z]{2}/.test(v) ? v[0].toUpperCase() + v.slice(1) : v)
function control(row, off) {
  const value = valueOf(row)
  const locked = off || !!row.locked
  if (row.number) {
    return el('input.field', { value: value === 'default' ? '' : value, placeholder: 'Default', inputmode: 'numeric', maxlength: 7, 'aria-label': row.label, disabled: locked,
      oninput: e => { e.target.value = e.target.value.replace(/\D|^0+/g, ''); set(row, e.target.value || 'default'); mark(e.target, row) } })
  }
  const items = [...(row.default !== null ? ['default'] : []), ...row.choices]
  if (items.length > 40) {
    // Steps of a scale: a slider, and a way back to the default.
    const i = row.choices.indexOf(value)
    const shown = el('span', null, nice(value))
    const slider = el('input', { type: 'range', min: 0, max: row.choices.length - 1, value: i < 0 ? Math.max(0, row.choices.indexOf('100%')) : i, 'aria-label': row.label, disabled: locked,
      oninput: e => { const v = row.choices[e.target.value]; shown.textContent = v; set(row, v); mark(e.target, row) } })
    return el('div.scale', null, shown, slider, el('button.link', { disabled: locked, onclick: () => { set(row, 'default'); draw() } }, 'Default'))
  }
  if (items.length <= 4 && items.join('').length < 34) {
    return el('div.seg', { role: 'group', 'aria-label': row.label }, items.map(v =>
      el('button', { 'aria-pressed': String(v === value), disabled: locked, onclick: () => { set(row, v); draw() } }, nice(v))))
  }
  return el('select', { 'aria-label': row.label, disabled: locked, onchange: e => { set(row, e.target.value); draw() } },
    items.map(v => el('option', { value: v, selected: v === value }, nice(v))))
}
/** The mark of a changed row, without drawing the page again under the control in use. */
function mark(input, row) { input.closest('.row')?.classList.toggle('changed', pending.has(row.key)) }

function settingRow(row) {
  return el('div.row' + (pending.has(row.key) ? '.changed' : ''), null,
    el('strong', null, row.label),
    el('p.about', null, row.about.replace(/ Takes effect at the next start\.?/, '')),
    row.locked && el('p.note', null, row.locked),
    row.unknown && !pending.has(row.key) && el('p.note', null, `The file says "${row.unknown}", which is not a value it takes. In use instead: ${row.value}.`),
    el('div.ctl', null, control(row), row.default !== null && !row.locked && el('small', null, 'Default: ' + row.default)))
}
function switchRow(s) {
  const now = flips.has(s.name) ? flips.get(s.name) : (s.on ? s.value : null)
  const put = v => { if (v === (s.on ? s.value : null)) flips.delete(s.name); else flips.set(s.name, v); bar() }
  const text = el('input.field', { value: now ?? s.value, disabled: now === null, 'aria-label': s.name + ' value',
    oninput: e => { put(e.target.value); e.target.closest('.row').classList.toggle('changed', flips.has(s.name)) } })
  return el('div.row' + (flips.has(s.name) ? '.changed' : ''), null,
    el('strong', null, s.name), s.note && el('p.about', null, s.note),
    el('div.ctl', null, el('div.seg', { role: 'group', 'aria-label': s.name },
      el('button', { 'aria-pressed': String(now === null), onclick: () => { put(null); draw() } }, 'Off'),
      el('button', { 'aria-pressed': String(now !== null), onclick: () => { put(s.on ? s.value : text.value || '1'); draw() } }, 'On')), text))
}
function settingsList() {
  const list = el('div.scroll', { id: 'list' })
  const words = find.toLowerCase().split(/\s+/).filter(Boolean)
  const hit = t => words.every(w => t.toLowerCase().includes(w))
  if (words.length) {
    let n = 0
    for (const c of S.categories) {
      const found = c.rows.filter(r => hit(`${r.label} ${r.key} ${r.about} ${c.name}`))
      if (found.length) list.append(el('h2', null, c.name), ...found.map(settingRow))
      n += found.length
    }
    const sw = S.switches.filter(s => hit(`${s.name} ${s.note}`))
    if (sw.length) list.append(el('h2', null, SWITCHES), ...sw.map(switchRow))
    if (!n && !sw.length) list.append(el('p.lead', null, 'No setting matches. Try one word, such as shadow or DLSS.'))
  } else if (cat === SWITCHES) {
    list.append(el('p.lead', { style: 'padding:0 0 8px 14px' }, 'The lines of bin\\extra-env.txt: fixes and tests, read at each start. Off keeps the line in the file with # in front. Some change the shaders, which then build again.'),
      ...S.switches.map(switchRow))
  } else {
    list.append(...S.categories.find(c => c.name === cat).rows.map(settingRow))
  }
  list.dataset.of = cat + '/' + find
  return list
}
function settingsPage() {
  cat = cat || S.categories[1].name
  const count = c => c.rows.filter(r => pending.has(r.key)).length
  const tab = (name, n) => el('button', { 'aria-current': String(!find && name === cat), onclick: () => { cat = name; find = ''; draw() } }, name, n ? el('i', null, String(n)) : null)
  return el('section.sheet', null,
    el('input.search', { type: 'search', id: 'search', value: find, placeholder: 'Search every setting', 'aria-label': 'Search every setting',
      oninput: e => { find = e.target.value; document.getElementById('list').replaceWith(settingsList()) } }),
    S.settings_blocked && el('p.say.bad', null, say(S.settings_blocked) + '.'),
    el('div.split', null,
      el('div.cats', null, S.categories.filter(c => c.rows.length).map(c => tab(c.name, count(c))), tab(SWITCHES, flips.size)),
      settingsList()))
}

// ---- Presets ----
function presetsPage() {
  open = open || S.presets.find(p => p.suggested)?.id
  const inUse = p => p.changes.every(c => { const r = rowOf(c.key); return !r || valueOf(r) === c.value }) && (p.series_s === null || p.series_s === S.launch.series_s)
  const line = (label, old, now) => [el('dt', null, label), old === now ? el('dd', null, nice(now)) : el('dd.new', null, el('s', null, nice(old)), nice(now))]
  const box = on => on ? 'Series S' : 'Series X'
  return el('section.blades', null,
    el('h1', null, 'Choose your blade'),
    el('p.lead', null, `Made for your ${S.card.name || 'card'}. A preset fills in the settings it lists. Nothing is written until you save, and each one can still be changed on its own.`),
    el('div.rack', null, S.presets.map(p => {
      const used = inUse(p)
      const word = used ? 'In use' : p.suggested ? 'Suggested' : null
      if (p.id !== open) {
        return el('button.card', { onclick: () => { open = p.id; draw() } }, el('i'),
          el('div.shut', null, el('b', { 'aria-hidden': 'true' }, p.kanji), el('span', null, p.name), word && el('em', null, word)))
      }
      return el('div.card.open', null, el('i'), el('div.inner', null,
        el('div.head', null, el('b', { 'aria-hidden': 'true' }, p.kanji), el('div', null, el('h1', null, p.name), word && el('em', null, word === 'Suggested' ? 'Suggested for this card' : word))),
        el('p', null, p.about),
        el('dl', null, p.series_s !== null && line('Console', box(S.launch.series_s), box(p.series_s)),
          p.changes.map(c => { const r = rowOf(c.key); return r ? line(r.label, valueOf(r), c.value) : [] })),
        el('button.blade', { disabled: used || status.running, onclick: () => usePreset(p) }, used ? 'In use' : `Use ${p.name}`)))
    })))
}
async function usePreset(p) {
  let held = 0
  for (const c of p.changes) {
    const row = rowOf(c.key)
    if (row?.locked) held++
    else if (row) set(row, c.value)
  }
  if (p.series_s !== null) await launch({ series_s: p.series_s })
  draw()
  toast(held ? `${p.name} is filled in, but extra-env.txt fixes ${held} of its settings. Save to keep it.` : `${p.name} is filled in. Save to keep it.`)
}

// ---- Log ----
let logText = null
let onlyBad = false
async function loadLog() {
  logText = await invoke('read_log', { whole: false }).then(l => l.text, e => say(e) + '.')
  if (at !== 'log') return
  draw()
  const p = document.querySelector('pre')
  p.scrollTop = p.scrollHeight
}
function logPage() {
  const lines = (logText || '').split('\n').filter(l => !onlyBad || /\b(WARN|ERROR)\b|panicked/.test(l))
  const kind = l => /\bERROR\b|panicked/.test(l) ? 'span.e' : /\bWARN\b/.test(l) ? 'span.w' : 'span'
  const filter = (t, v) => el('button', { 'aria-pressed': String(onlyBad === v), onclick: () => { onlyBad = v; draw() } }, t)
  return el('section.sheet', null, el('h1', null, 'Log'),
    el('p.lead', null, 'The end of the last run. Your Windows user name and PC name are taken out here and in what you copy.'),
    el('div.tools', null,
      el('button.blade', { onclick: copyLog }, 'Copy log'),
      el('button.plain', { onclick: async () => { const f = await ask('clean_log'); if (f) toast(`Whole log saved as ${f}, without names.`) } }, 'Save whole log'),
      el('button.plain', { onclick: () => ask('open', { what: 'logs' }) }, 'Open folder'),
      el('button.plain', { onclick: loadLog }, 'Refresh'),
      el('div.seg', null, filter('All', false), filter('Warnings and errors', true))),
    el('pre', { tabindex: 0 }, logText === null ? 'Reading…' : lines.length ? lines.map(l => el(kind(l), null, l + '\n')) : 'No warnings or errors in this part of the log.'))
}
async function copyLog() {
  const l = await ask('read_log', { whole: true })
  if (!l) return
  try { await navigator.clipboard.writeText(l.text) } catch {
    const t = el('textarea', { style: 'position:fixed;opacity:0' })
    t.value = l.text
    document.body.append(t); t.select(); document.execCommand('copy'); t.remove()
  }
  toast('Log copied, without names: its start and its last 3,000 lines.')
}

// ---- Files ----
async function choosePackage() {
  if (!await ask('choose_package')) return
  pending.clear(); flips.clear(); bar(); logText = null
  await load()
}
function filesPage() {
  const link = (t, f) => el('button.link', { onclick: f }, t)
  const place = (name, path, what, more) => el('div.place', null, el('span', null, name), el('span', { title: path || '' }, path || 'Not chosen yet'),
    el('div', null, more, what && link('Open', () => ask('open', { what }))))
  return el('section.sheet', null, el('h1', null, 'Files'), el('div.scroll', null,
    el('h2', null, 'Folders'),
    place('Package', S.root, 'package', link('Change', choosePackage)),
    place('Game', S.game, S.game && 'game', link(S.game ? 'Change' : 'Choose', chooseGame)),
    place('Shader cache', S.cache, S.cache && 'cache'),
    place('Saves', 'The launcher never writes your saves', 'saves'),
    place('Copies', 'Settings files as they were before your last 20 saves here', 'copies'),
    place('Keys', 'bin\\bindings.ini', 'keys'),
    el('h2', null, 'DLSS and FSR'),
    el('table', null, S.runtimes.map(r => el('tr', null, el('td', null, r.kind + ' ' + r.name),
      r.there ? el(r.unused ? 'td.no' : 'td', null, r.version || 'There') : el(r.unused ? 'td.no' : 'td.miss', null, 'Missing'),
      el('td.no', null, r.unused ? 'Not used: ' + r.unused : r.file)))),
    S.last_start.length > 0 && [el('h2', null, 'What the last start found'), el('ul.last', null, S.last_start.map(l => el('li', null, l)))]))
}

function welcome() {
  return el('section.play', null, title(),
    el('p.say', null, 'Choose the folder you unpacked the package to: the one with play.cmd. A launcher put in that folder finds it by itself.'),
    el('button.draw', { onclick: choosePackage }, el('b', null, '蔵'), 'CHOOSE THE FOLDER'))
}

// ---- The window ----
function draw() {
  const list = document.getElementById('list')
  const held = list && { of: list.dataset.of, top: list.scrollTop, cats: document.querySelector('.cats').scrollTop }
  const pages = { play: playPage, settings: settingsPage, presets: presetsPage, log: logPage, files: filesPage }
  page.replaceChildren(S.root ? pages[at]() : welcome())
  const now = document.getElementById('list')
  if (now && held) {
    document.querySelector('.cats').scrollTop = held.cats
    if (held.of === now.dataset.of) now.scrollTop = held.top
  }
  document.body.classList.toggle('wide', !!S.root && at !== 'play')
  document.getElementById('tabs').replaceChildren(...(S.root ? PAGES : []).map(([id, kanji, name]) =>
    el('button', { role: 'tab', 'aria-selected': String(id === at), onclick: () => go(id) }, el('b', { 'aria-hidden': 'true' }, kanji), name)))
}
function go(id) {
  if (id === at) return
  at = id
  if (id === 'log') { logText = null; loadLog() }
  draw()
  const cut = document.getElementById('cut')
  cut.classList.remove('go'); void cut.offsetWidth; cut.classList.add('go')
}
async function poll() {
  const s = await invoke('status').catch(() => null)
  if (!s) return
  const changed = JSON.stringify(status) !== JSON.stringify(s)
  const ended = status.running && !s.running
  status = s
  if (ended) await load()
  else if (changed && (at === 'play' || at === 'presets') && !page.querySelector('select:focus')) draw()
}
async function picture() {
  const bytes = await invoke('art')
  if (!bytes.byteLength) return
  const img = document.getElementById('art')
  img.src = URL.createObjectURL(new Blob([bytes]))
  await img.decode()
  document.body.classList.add('pictured')
  const c = document.getElementById('credit')
  c.textContent = S.credit
  c.hidden = !S.credit
}

document.getElementById('save').addEventListener('click', save)
document.getElementById('undo').addEventListener('click', () => { pending.clear(); flips.clear(); bar(); draw() })
document.getElementById('window').addEventListener('click', e => {
  const what = e.target.closest('button')?.dataset.do
  if (what) window.__TAURI__.window.getCurrentWindow()[what]()
})
document.addEventListener('keydown', e => {
  if (e.ctrlKey && e.key === 's') { e.preventDefault(); save() }
  if (e.ctrlKey && e.key === 'f' && S?.root) { e.preventDefault(); go('settings'); document.getElementById('search').focus() }
})
document.addEventListener('contextmenu', e => e.preventDefault())

load().then(() => {
  if (S.root && PAGES.some(([id]) => id === S.page)) go(S.page)
  picture().catch(() => {})
  poll()
  setInterval(poll, 2000)
})
