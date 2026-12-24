'use strict'
const { invoke } = window.__TAURI__.core
const page = document.getElementById('page')
const PAGES = [['play', '抜', 'Play'], ['settings', '刃', 'Settings'], ['presets', '型', 'Presets'], ['keys', '鍵', 'Keys'], ['tools', '具', 'Tools'], ['log', '録', 'Log'], ['files', '蔵', 'Files'], ['help', '助', 'Help']]
const SWITCHES = 'Switches'

let S = null // the backend's state
let at = 'play'
let cat = null
let find = ''
let open = null // the preset shown open
let status = { running: false, left: null, minutes: null, job: null, run: { going: false, code: null, said: '' } }
let most = 0 // the most shaders seen waiting in this run
const pending = new Map() // option -> new value
const flips = new Map() // switch -> new value, or null for off
const bound = new Map() // key binding -> its keys, 'A, B'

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

/** A question in the window's middle. Gives 'yes', 'other', or null for Cancel. */
function question(title, body, yes, other) {
  const d = document.getElementById('ask')
  return new Promise(done => {
    const end = v => { d.oncancel = null; d.close(); done(v) }
    d.replaceChildren(el('h1', null, title), ...[body].flat(9).filter(Boolean).map(b => typeof b === 'string' ? el('p', null, b) : b),
      el('div.foot', null, el('button.blade', { onclick: () => end('yes') }, yes), other && el('button.plain', { onclick: () => end('other') }, other),
        el('button.link', { onclick: () => end(null) }, 'Cancel')))
    d.oncancel = () => end(null)
    d.showModal()
  })
}
const gb = n => (n / 2 ** 30).toFixed(n < 2 ** 30 * 10 ? 1 : 0) + ' GB'
const many = (n, one, more) => `${n.toLocaleString('en')} ${n === 1 ? one : more || one + 's'}`

const rows = () => S.categories.flatMap(c => c.rows)
const rowOf = key => rows().find(r => r.key === key)
const valueOf = row => pending.has(row.key) ? pending.get(row.key) : row.value

function set(row, value) {
  if (value === row.value && !row.unknown) pending.delete(row.key)
  else pending.set(row.key, value)
  bar()
}
function bar() {
  const n = pending.size + flips.size + bound.size
  document.getElementById('bar').hidden = !n
  document.getElementById('pending').textContent = `${n} ${n === 1 ? 'change' : 'changes'} not saved`
}
async function save() {
  const changes = [...pending].map(([key, value]) => ({ key, value }))
  const switches = [...flips].map(([name, value]) => ({ name, value }))
  const keys = [...bound].map(([key, value]) => ({ key, value }))
  if (!changes.length && !switches.length && !keys.length) return true
  const made = await ask('save', { changes, switches, bound: keys })
  if (made === undefined) return false
  drop()
  await load()
  toast(made ? 'Saved. The files as they were are in Files, under Copies.' : 'Saved.')
  return true
}
function drop() { pending.clear(); flips.clear(); bound.clear(); bar() }
async function load() { S = await invoke('state'); draw() }

// ---- Play ----
function shaderText() {
  if (!S.cache) return 'No folder chosen yet. '
  return { ready: 'Built, no long wait', maybe: 'May build again: the program is newer', cold: 'To be built: the first start is long (about 30 minutes)' }[S.shaders]
}
const building = () => status.running && status.left > 50
function headline() {
  if (S.game_problem) return [say(S.game_problem) + '.', true]
  if (building()) return ['Stay in the menu until the shaders are built, or the world stays black.' + (status.minutes ? ` About ${status.minutes} min left.` : '')]
  if (status.running) return ['The game is running. Settings can be saved again when it is closed.']
  if (status.run.code) return [(/^NOT STARTED: /m.test(status.run.said) ? 'The game was not started. ' : `The game closed with error ${status.run.code}. `) + why(status.run.said), true]
  if (S.problem) return [S.problem, true]
  return ['Settings are read at the start. Change them here first, or with F10 in the game.']
}
/** The start script's own explanation, where it gave one. */
function why(said) {
  const lines = (said || '').split('\n').map(l => l.trim()).filter(Boolean)
  const not = lines.find(l => l.startsWith('NOT STARTED: '))
  if (not) return say(not.slice(13)) + '.'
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
const NVIDIA = 'The game needs one setting of the NVIDIA driver: the shader heap bit (0x001ABC0F = 0x40000000), for larp.exe only. Without it the graphics card can reset and the game closes.'
const ADMIN = 'Windows will ask for administrator rights, because driver settings need them. Nothing else is changed, the old value is kept, and Tools can take it out again.'
let starting = false
async function start(how) {
  if (starting) return
  starting = true
  draw()
  try { await begin(how) } finally { starting = false; draw() }
}
async function begin(how) {
  if (!S.cache && !await moveCache(false)) return
  if (!await save()) return
  const nv = await ask('nvidia_status')
  if (nv?.state === 'missing' && !nv.refused) {
    const v = await question('One NVIDIA setting is missing', [NVIDIA, 'A clean driver install removes it. ' + ADMIN], 'Set it, then play', 'Play without it')
    if (!v) return
    if (v === 'other') await ask('nvidia_refuse')
    else if (await ask('nvidia_write', { remove: false }) === undefined) return
  }
  most = 0
  if (await ask('play_game', { launch: S.launch, how }) === undefined) return
  status = { ...status, running: true, left: null, minutes: null, run: { going: true, code: null, said: '' } }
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
  const busy = status.running || starting
  const rate = rowOf('frame_rate')
  const missing = S.runtimes.filter(r => !r.there && !r.unused).length
  const kinds = [...new Set(S.runtimes.filter(r => r.there && !r.unused).map(r => r.kind))]
  const fact = (name, ...what) => [el('dt', null, name), el('dd', null, ...what)]
  const button = building() ? ring(status.left)
    : S.game_problem ? el('button.draw', { onclick: () => chooseGame(false) }, el('b', null, '蔵'), 'CHOOSE THE GAME')
    : el('button.draw', { disabled: busy, onclick: () => start('usual') }, el('b', null, '抜刀'), starting ? 'ONE MOMENT' : busy ? 'DRAWN · RUNNING' : 'DRAW · PLAY')
  return el('section.play', null, title(), el(bad ? 'p.say.bad' : 'p.say', null, text), button,
    el('div.pick', null,
      el('span', null, 'Console'),
      el('div.seg', null, [[true, 'Series S'], [false, 'Series X']].map(([v, t]) =>
        el('button', { 'aria-pressed': String(v === S.launch.series_s), disabled: busy, onclick: () => launch({ series_s: v }) }, t))),
      el('span', null, 'Resolution'),
      el('select', { disabled: busy, 'aria-label': 'Resolution', onchange: e => launch({ size: e.target.value }) },
        S.sizes.map(s => el('option', { value: s, selected: s === S.launch.size }, s.replace('x', ' × ') + (tooBig(s) ? ' (bigger than your screen)' : '')))),
      rate && [el('span', null, 'Frame cap'), control(rate, busy)],
      el('span', null, 'Intro video'),
      el('div.seg', null, [[false, 'Skip'], [true, 'Keep']].map(([v, t]) =>
        el('button', { 'aria-pressed': String(v === S.launch.intro), disabled: busy, onclick: () => launch({ intro: v }) }, t)))),
    el('dl.facts', null,
      fact('Card', S.card.name ? `${S.card.name}, ${Math.round(S.card.vram_mb / 1024)} GB` : 'Not found'),
      fact('Upscalers', kinds.length ? kinds.join(' and ') + ' ready' : 'None found', missing > 0 && `, ${missing} ${missing === 1 ? 'file' : 'files'} missing`),
      fact('Shaders', shaderText(), !S.cache && el('button.link', { onclick: () => moveCache(false) }, 'Choose the folder')),
      S.launch.wide && fact('Ultrawide', 'The mod is on. ', el('button.link', { onclick: () => tool('Ultrawide mod') }, 'Change')),
      S.driver && fact('Driver', S.driver + ' ', el('button.link', { onclick: () => ask('open_page', { what: 'driver' }) }, "Open NVIDIA's page")),
      !busy && !S.game_problem && fact('Trouble?', S.safe && [el('button.link', { onclick: () => start('safe') }, 'Safe start'), ', '], el('button.link', { onclick: () => start('detailed') }, 'start with a detailed log'), ', ', el('button.link', { onclick: () => tool('Check this PC') }, 'check this PC')),
      !busy && status.run.code && fact('Last run', el('button.link', { onclick: () => go('log') }, 'Read the log'))))
}
const tooBig = size => { const [w, h] = size.split('x'); const d = window.devicePixelRatio; return w > Math.round(screen.width * d) + 1 || h > Math.round(screen.height * d) + 1 }
async function chooseGame(program) { if (await ask('choose_game', { program })) await load() }
/** Picks another folder for the shader cache, says what that means, and does it. True once a folder is in use. */
async function moveCache(here) {
  if (!S.cache && !here) {
    const v = await question('Where should the shader cache go?', 'It holds what is built from the game\'s shaders and grows to several GB. A fast drive with room is best.', 'Use the package folder', 'Choose another folder')
    if (!v) return false
    here = v === 'yes'
  }
  const p = await ask('cache_pick', { here })
  if (!p) return false
  const room = p.free === null ? '' : `, ${gb(p.free)} free there`
  let v = 'yes'
  if (p.kind === 'move') {
    v = await question('Move the shader cache?', [`${gb(p.bytes)} in ${many(p.files, 'file')} go to ${p.to}${room}.`,
      'Every file is copied and read back first. Only when all of them are right is the new folder used' + (p.removable ? ', and only then are the old files removed.' : '. The old folder holds more than the cache, so it is left as it is.'),
      'Your saves are somewhere else and are not touched.'], p.removable ? 'Copy, check, remove the old' : 'Copy and check', p.removable && 'Copy and keep the old')
  } else if (!S.cache && here) {
    // Just chosen, and nothing is moved.
  } else if (p.kind === 'reuse') {
    v = await question('Use the cache in this folder?', [`${p.to} has a shader cache already${p.built ? ', and it is complete' : ''}. It is used as it is.`, p.from && `The present one stays in ${p.from}.`], 'Use it')
  } else {
    v = await question('Use this folder?', `The shader cache goes to ${p.to}${room}. It grows to several GB.`, 'Use it')
  }
  if (!v || await ask('cache_go', { to: p.to, kind: p.kind, remove: v === 'yes' }) === undefined) return false
  if (p.kind === 'move') { poll(); return false }
  while ((await invoke('status'))?.job?.going) await new Promise(r => setTimeout(r, 100))
  await poll()
  return !!S.cache
}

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

// ---- Keys ----
const keysOf = a => bound.has(a.name) ? bound.get(a.name).split(', ').filter(Boolean) : a.keys
function bind(a, keys) {
  const now = keys.join(', ')
  if (now === a.keys.join(', ')) bound.delete(a.name); else bound.set(a.name, now)
  bar(); draw()
}
/** Waits for a key, a mouse button or the wheel; gives its name as the game writes it. */
function catchKey(label) {
  const d = document.getElementById('ask')
  return new Promise(done => {
    const listen = new AbortController()
    const end = name => { listen.abort(); d.close(); done(name) }
    const on = (type, f) => d.addEventListener(type, e => { e.preventDefault(); f(e) }, { signal: listen.signal, passive: false })
    d.replaceChildren(el('h1', null, label), el('p', null, 'Press a key, or use a mouse button or the wheel inside the box.'),
      el('div.catch', { tabindex: -1 }, 'Waiting…'), el('div.foot', null, el('button.link', { onclick: () => end(null) }, 'Cancel')))
    on('cancel', () => {})
    on('keydown', e => {
      const code = e.keyCode
      const name = (code >= 48 && code <= 57) || (code >= 65 && code <= 90) ? String.fromCharCode(code) : S.key_names.find(k => k[1] === code)?.[0]
      if (name) end(name)
      else if (code > 0 && code < 255) end('0x' + code.toString(16).toUpperCase().padStart(2, '0'))
    })
    const box = d.querySelector('.catch')
    box.addEventListener('mousedown', e => { e.preventDefault(); end(['Mouse1', 'Mouse3', 'Mouse2', 'Mouse4', 'Mouse5'][e.button]) })
    box.addEventListener('wheel', e => { e.preventDefault(); end(e.deltaY < 0 ? 'WheelUp' : 'WheelDown') })
    d.showModal()
    box.focus()
  })
}
function keyRow(a) {
  const keys = keysOf(a)
  const twice = S.keys.filter(b => b !== a && a.name !== 'Handbrake' && b.name !== 'Handbrake' && keysOf(b).some(k => keys.includes(k))).map(b => b.label)
  return el('div.row' + (bound.has(a.name) ? '.changed' : ''), null, el('strong', null, a.label),
    !keys.length && a.name !== 'Handbrake' && !a.name.startsWith('Look') && el('p.note', null, 'No key'),
    twice.length > 0 && el('p.note', null, `The same key is on: ${twice.join('; ')}`),
    el('div.ctl', null, el('div.keys', null,
      keys.map(k => el('span.key', null, k, el('button', { 'aria-label': `Remove ${k} from ${a.label}`, onclick: () => bind(a, keys.filter(x => x !== k)) }, '×'))),
      el('button', { onclick: async () => { const k = await catchKey(a.label); if (k && !keys.includes(k)) bind(a, [...keys, k]) } }, 'Add'))))
}
function tuneRow(t) {
  const now = bound.get(t.name) ?? t.value
  const put = v => { if (v === t.value) bound.delete(t.name); else bound.set(t.name, v); bar() }
  return el('div.row' + (bound.has(t.name) ? '.changed' : ''), null, el('strong', null, t.label), el('p.about', null, t.about),
    el('div.ctl', null, t.flag
      ? el('div.seg', { role: 'group', 'aria-label': t.label }, [['0', 'Off'], ['1', 'On']].map(([v, n]) => el('button', { 'aria-pressed': String(v === now), onclick: () => { put(v); draw() } }, n)))
      : el('input.field', { value: now, inputmode: 'decimal', maxlength: 8, 'aria-label': t.label,
        oninput: e => { put(e.target.value.trim()); e.target.closest('.row').classList.toggle('changed', bound.has(t.name)) } })))
}
function keysPage() {
  const off = rowOf('keyboard')
  const groups = [...new Set(S.keys.map(a => a.group))]
  const list = el('div.scroll', { id: 'list' }, el('h2', null, 'Mouse'), S.tunes.map(tuneRow), groups.map(g => [el('h2', null, g), S.keys.filter(a => a.group === g).map(keyRow)]))
  list.dataset.of = 'keys'
  return el('section.sheet', null, el('h1', null, 'Keys'),
    el('p.lead', null, 'What each key does, for mouse and keyboard. F9 and F10 open the panels over the game, F2 frees the mouse, F6 is first person.'),
    off && valueOf(off) === 'off' && el('p.say.bad', null, 'Mouse and keyboard are off. ', el('button.link', { onclick: () => { set(off, 'on'); draw() } }, 'Turn them on')),
    el('div.tools', null, el('button.plain', { onclick: firstKeys }, 'Back to the usual keys'), el('button.plain', { onclick: () => ask('open', { what: 'keys' }) }, 'Open the file')),
    list)
}
function firstKeys() {
  const [actions, tunes] = S.first_keys
  for (const a of actions) { const is = S.keys.find(x => x.name === a.name).keys.join(', '); const v = a.keys.join(', '); if (v === is) bound.delete(a.name); else bound.set(a.name, v) }
  for (const t of tunes) { if (t.value === S.tunes.find(x => x.name === t.name).value) bound.delete(t.name); else bound.set(t.name, t.value) }
  bar(); draw()
  toast(bound.size ? 'The usual keys are filled in. Save to keep them.' : 'These are the usual keys already.')
}

// ---- Tools ----
let inTool = 'Check this PC'
const known = {} // what the tools found: kept while the page is open
function tool(name) { inTool = name; if (at === 'tools') { draw(); TOOLS[name][1]?.() } else go('tools') }
const p = (...t) => el('p', null, ...t)
const button = (text, f, main) => el(main ? 'button.blade' : 'button.plain', { onclick: async e => { const b = e.currentTarget; b.disabled = true; try { await f() } finally { b.disabled = false } } }, text)
async function look(name, what) { known[what] = undefined; if (at === 'tools') draw(); known[what] = await invoke(name).catch(e => ({ error: say(e) + '.' })); if (at === 'tools') draw() }

const FIX = {
  unblock: ['Remove the marks', () => repair('unblock')], driver: ["Open NVIDIA's page", () => ask('open_page', { what: 'driver' })],
  card: ['Use the strong card', async () => { if (await question('Use the strong graphics card?', ['Windows is told to start larp.exe and the game on the high-performance card.', 'This is the setting under Windows Settings, Display, Graphics. It is for your account only and needs no administrator.'], 'Set it')) await repair('card') }]
}
async function repair(what) { const said = await ask('fix', { what }); if (said) { toast(said); await look('check_pc', 'pc') } }
function checkTool() {
  const all = known.pc
  return [el('h2', null, 'Check this PC'), p('For a game that closes at once. It looks at Windows, the package\'s files, your graphics cards and their settings. Looking changes nothing; each fix is a button of its own.'),
    !all ? p('Looking…') : all.error ? p(all.error) : el('ul.found', null, all.map(f => el(`li.${f.mark}`, null, el(`i.${f.mark}`), f.text, f.fix && button(FIX[f.fix][0], FIX[f.fix][1])))),
    all && !all.error && !all.some(f => f.mark === 'bad') && p('Nothing wrong was found. If the game still closes, make a report.'),
    el('div.tools', null, button('Look again', () => look('check_pc', 'pc')), button('NVIDIA setting', () => tool('NVIDIA setting')), button('Report a problem', () => tool('Report a problem')))]
}
function nvidiaTool() {
  const s = known.nvidia
  const word = { none: 'No NVIDIA driver was found, so there is nothing to set.', set: 'It is set. Nothing to do.', missing: 'It is missing.', unknown: 'The driver could not be asked.' }
  const write = async remove => {
    const body = remove ? ['The old value is put back for larp.exe. Without the setting the game may close with a graphics card error.', 'Windows will ask for administrator rights, because driver settings need them.'] : [NVIDIA, ADMIN]
    if (!await question(remove ? 'Take the setting out?' : 'Set the NVIDIA setting?', body, remove ? 'Take it out' : 'Set it')) return
    const now = await ask('nvidia_write', { remove })
    if (now) toast(!remove ? 'The setting is in.' : now.state === 'set' ? 'There was nothing to put back: it was not set from here.' : 'The old value is back.')
    await look('nvidia_status', 'nvidia')
  }
  return [el('h2', null, 'NVIDIA setting'), p(NVIDIA), p('It is looked at before every start, and you are asked if it is missing.'),
    p(el('strong', null, !s ? 'Asking the driver…' : s.error || word[s.state]), s?.why && s.state !== 'none' ? ' ' + s.why : ''),
    s && !s.error && s.state !== 'none' && el('div.tools', null, s.state !== 'set' && button('Set it', () => write(false), true), s.state !== 'missing' && button('Take it out', () => write(true)), button('Look again', () => look('nvidia_status', 'nvidia'))),
    s?.state === 'unknown' || s?.state === 'missing' ? p('If it does not stay: turn off automatic game optimization in the NVIDIA App.') : null]
}
function shaderTool() {
  const o = known.shaders
  return [el('h2', null, 'Shaders'),
    status.running
      ? p(el('strong', null, status.left > 50 ? `${status.left.toLocaleString('en')} still to build. ` : status.left === null ? 'The game is starting. ' : 'Nothing left to build. '),
        status.left > 50 ? (status.minutes ? `About ${status.minutes} min left. ` : 'The time left is known in a minute. ') + 'Stay in the menu until then, or the world stays black.' : '')
      : p(el('strong', null, { ready: 'Next start: ready. ', maybe: 'Next start: maybe a build. ', cold: 'Next start: builds all shaders. ' }[o?.shaders] || 'Looking… '), o?.why || o?.error || ''),
    o?.switches?.length > 0 && p('Switches that change the shaders, in use now: ' + o.switches.join(', ') + '. Another value of one builds them all again.'),
    el('div.tools', null, button('Waiting at the start', () => { cat = 'Start'; find = ''; go('settings') }), button('The switches', () => { cat = SWITCHES; find = ''; go('settings') }), button('Look again', () => look('shader_outlook', 'shaders'))),
    el('h2', null, 'Where they are kept'), p(S.cache || 'Not chosen yet.'),
    el('div.tools', null, button(S.cache ? 'Move, or use another folder' : 'Choose the folder', () => moveCache(false), true), S.cache && button('To the package folder', () => moveCache(true)), S.cache && button('Open', () => ask('open', { what: 'cache' }))),
    p('A folder that already holds a cache can be picked too: it is then used as it is. Close the game first.')]
}
function shareTool() {
  return [el('h2', null, 'Share settings'), p('Your settings and keys as one file, for a friend or another PC. Your screen size and switches made for one card are left out, and so are saves.'),
    el('div.tools', null, button('Save to a file', async () => { if (!await save()) return; const f = await ask('settings_export'); if (f) toast(`Saved as ${f}.`) }, true), button('Use a file', useFile)),
    p('Using a file shows first what it would change. The files as they were go to Files, under Copies.')]
}
async function useFile() {
  const f = await ask('import_pick')
  if (!f) return
  const n = f.settings.length + f.keys.length
  const left = f.skipped.length > 0 && p(`Left out, because this version does not know them: ${f.skipped.join('; ')}`)
  if (!n) { await question('Nothing to change', ['The file has the settings you have already.', left], 'All right'); return }
  if (!await question(`Use ${many(n, 'setting')} of this file?`, [el('dl.sum', null, [...f.settings, ...f.keys].map(([name, old, now]) => [el('dt', null, name), el('dd', null, `${nice(old || 'none')} → ${nice(now || 'none')}`)])), left], 'Use them')) return
  if (await ask('import_go', { file: f.file }) === undefined) return
  drop(); await load(); toast('The settings of the file are in use.')
}
function wideTool() {
  const w = S.wide
  const on = v => launch({ wide: v })
  return [el('h2', null, 'Ultrawide mod'), p('VI-Ultrawide, made by outcome, fills ultrawide screens. It is experimental here, is not part of this package, and sets the size itself. Most ultrawide screens do well without it: pick your size on the Play page.'),
    p(el('strong', null, !w.there ? 'Not downloaded. ' : S.launch.wide ? 'On at the next start. ' : 'Downloaded, off. '), 'If the game closes at the start with it on, turn it off.'),
    w.other && p('Another dxgi.dll is in the bin folder. It is left alone, and the mod cannot be used beside it.'),
    el('div.tools', null, w.there
      ? el('div.seg', { role: 'group', 'aria-label': 'Ultrawide mod' }, [[false, 'Off'], [true, 'On']].map(([v, t]) => el('button', { 'aria-pressed': String(v === S.launch.wide), disabled: status.running, onclick: () => on(v) }, t)))
      : button('Download it', async () => {
        if (!await question('Download the ultrawide mod?', ['One file, dxgi.dll version 0.1.6, comes from its author\'s page on GitHub. It is someone else\'s work, under their terms.', 'It is kept only if it is exactly the file known to this launcher.'], 'Download')) return
        if (await ask('wide_get') === undefined) return
        await load(); await on(true); toast('Downloaded, and on at the next start.')
      }, true),
    button("The mod's page", () => ask('open_page', { what: 'wide' })), w.there && button('Its settings', () => ask('open', { what: 'wide' })))]
}

const words = { what: '', doing: '', often: 'every time' }
function reportTool() {
  const r = known.report
  const area = (key, id) => el('textarea', { id, maxlength: 3500, oninput: e => { words[key] = e.target.value } }, words[key])
  if (r) {
    return [el('h2', null, 'Look at it first'), p('Nothing has left this PC. Your Windows user name, the PC\'s name and mail addresses are taken out. This is all of it:'),
      el('dl.sum', null, r.text.map(([n, t]) => [el('dt', null, n), el('dd', null, t)]), el('dt', null, 'Files'), el('dd', null, `${r.files.join(', ')} (${(r.bytes / 2 ** 20).toFixed(1)} MB as a zip)`)),
      el('div.tools', null, S.can_send && r.text.length > 2 && button('Send to the developer', sendReport, true), button('Save the zip', async () => { if (await ask('report_save', { id: r.id })) toast('Saved. Hand it on yourself.') }, !S.can_send || r.text.length <= 2),
        button('Read the files', () => ask('open', { what: 'report' })), button('Back', () => { known.report = null; draw() })),
      !S.can_send && p('This package has no address for reports. Save the zip and add it to an ', el('button.link', { onclick: () => ask('open_page', { what: 'issues' }) }, 'issue on GitHub'), '.')]
  }
  const make = async w => { const made = await ask('report_make', { words: w }); if (made) { known.report = made; draw() } }
  return [el('h2', null, 'Report a problem'), p('Your words and the logs go into one zip. You see it before anything is sent.'),
    el('label.ask', { for: 'r1' }, 'What happened?', el('small', null, 'What you saw or what broke, and any error message. At least 15 words.')), area('what', 'r1'),
    el('label.ask', { for: 'r2' }, 'What were you doing right before it, and where?', el('small', null, 'As: driving in the city at night, after changing a setting. At least 8 words.')), area('doing', 'r2'),
    el('label.ask', null, 'How often?'), el('div.seg', null, ['every time', 'often', 'once so far'].map(o => el('button', { 'aria-pressed': String(o === words.often), onclick: () => { words.often = o; draw() } }, nice(o)))),
    el('div.tools', null, button('Make the report', () => make([words.what, words.doing, words.often]), true), button('Only the logs, as a zip', () => make(null)))]
}
async function sendReport() {
  const r = known.report
  if (!await question('Send this report?', [`Your words and ${many(r.files.length, 'file')} go to the developer over the internet, to a private channel. It cannot be called back.`, el('p', null, 'Report ' + r.id)], 'Send it')) return
  if (await ask('report_send', { id: r.id }) === undefined) return
  known.report = null; words.what = words.doing = ''
  draw()
  await question('Sent', `Thank you. If you are asked for it, the report's number is ${r.id}.`, 'All right')
}
const TOOLS = {
  'Check this PC': [checkTool, () => look('check_pc', 'pc')],
  'NVIDIA setting': [nvidiaTool, () => look('nvidia_status', 'nvidia')],
  Shaders: [shaderTool, () => look('shader_outlook', 'shaders')],
  'Share settings': [shareTool],
  'Ultrawide mod': [wideTool],
  'Report a problem': [reportTool]
}
function toolsPage() {
  return el('section.sheet', null, el('h1', null, 'Tools'), el('div.split', { style: 'margin-top:14px' },
    el('div.cats', null, Object.keys(TOOLS).map(name => el('button', { 'aria-current': String(name === inTool), onclick: () => tool(name) }, name))),
    el('div.panel', null, TOOLS[inTool][0]())))
}

// ---- Help ----
function helpPage() {
  const to = (text, f) => el('button.link', { onclick: f }, text)
  const row = (name, ...what) => [el('dt', null, name), el('dd', null, ...what)]
  return el('section.sheet', null, el('h1', null, 'Help'), el('div.panel', null,
    el('h2', null, 'The first start'),
    p('Choose the game\'s folder, then where the shader cache goes, and press Play. The game holds at its menu while it builds its shaders: about 30 minutes the first time, seconds later. Stay in the menu until then.'),
    el('h2', null, 'In the game'),
    el('dl.sum', null, row('F10', 'Settings and keys'), row('F9', 'Frame rate and memory'), row('F2', 'Frees the mouse'), row('F6', 'First person')),
    el('h2', null, 'If something is wrong'),
    el('dl.sum', null,
      row('It closes at once', to('Check this PC', () => tool('Check this PC')), ', then ', to('the NVIDIA setting', () => tool('NVIDIA setting')), '.'),
      row('After an update', 'Try the safe start on the ', to('Play page', () => go('play')), '. It leaves out bin\\extra-env.txt, every default switch and the ultrawide mod. If that helps, turn the switches back on one at a time.'),
      row('Out of memory', 'Close big programs, and make the Windows page file bigger (32768 MB).'),
      row('Stutters', 'Pick a lighter ', to('preset', () => go('presets')), ', or lower the texture detail.'),
      row('Still wrong', to('Make a report', () => tool('Report a problem')), '. You see it before it is sent.')),
    el('h2', null, 'Where things are'),
    el('dl.sum', null,
      row('Game folder', to('Files', () => go('files'))), row('Shader cache', to('Tools, Shaders', () => tool('Shaders'))),
      row('Fixes', 'Every line of bin\\extra-env.txt is under ', to('Settings, Switches', () => { cat = SWITCHES; find = ''; go('settings') }), '.'),
      row('Last run', to('Log', () => go('log')), ' sums it up: frame rate, memory, errors.'),
      row('Your saves', 'The start copies them first; the last 5 copies are in ', to('save-backups', () => ask('open', { what: 'backups' })), '. The launcher never writes them.')),
    el('h2', null, 'This launcher'),
    p('It works on this PC only. It goes online for two things, each after a click that says so: the ultrawide mod and sending a report. The start script also asks GitHub once a day whether there is a newer version (LARP_NO_UPDATE_CHECK=1 turns that off). ', to('All versions', () => ask('open_page', { what: 'releases' })))))
}

// ---- Log ----
let logText = null
let logName = 'play.log'
let logNames = ['play.log']
let lastRun = null
let onlyBad = false
async function loadLog() {
  logNames = await invoke('logs').catch(() => ['play.log'])
  if (!logNames.includes(logName)) logName = 'play.log'
  lastRun = await invoke('last_run', { which: logName }).catch(() => null)
  logText = await invoke('read_log', { which: logName, whole: false }).then(l => l.text, e => say(e) + '.')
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
    el('p.lead', null, 'How a run went, and the end of its log. Your Windows user name and PC name are taken out here and in what you copy.'),
    el('div.tools', null,
      el('select', { 'aria-label': 'Which run', onchange: e => { logName = e.target.value; logText = null; loadLog() } }, logNames.map(n => el('option', { value: n, selected: n === logName }, runName(n)))),
      el('button.blade', { onclick: copyLog }, 'Copy log'),
      el('button.plain', { onclick: async () => { const f = await ask('clean_log', { which: logName }); if (f) toast(`Whole log saved as ${f}, without names.`) } }, 'Save whole log'),
      el('button.plain', { onclick: () => ask('open', { what: 'logs' }) }, 'Open folder'),
      el('button.plain', { onclick: loadLog }, 'Refresh'),
      el('button.plain', { onclick: () => tool('Report a problem') }, 'Report a problem'),
      el('div.seg', null, filter('All', false), filter('Warnings and errors', true))),
    lastRun && el('dl.sum', null, lastRun.map(([name, text, bad]) => [el('dt', null, name), el(bad ? 'dd.bad' : 'dd', null, text)])),
    el('pre', { tabindex: 0 }, logText === null ? 'Reading…' : lines.length ? lines.map(l => el(kind(l), null, l + '\n')) : 'No warnings or errors in this part of the log.'))
}
function runName(n) {
  const [, y, m, d, h, i] = n.match(/(\d{4})(\d\d)(\d\d)-(\d\d)(\d\d)/) || []
  return n === 'play.log' ? 'Last run' : `${n.startsWith('crashes') ? 'Crash' : /-err/.test(n) ? 'Errors of' : 'Run until'} ${y}-${m}-${d} ${h}:${i}`
}
async function copyLog() {
  const l = await ask('read_log', { which: logName, whole: true })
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
  drop(); logText = null
  await load()
}
function filesPage() {
  const link = (t, f) => el('button.link', { onclick: f }, t)
  const place = (name, path, what, more) => el('div.place', null, el('span', null, name), el('span', { title: path || '' }, path || 'Not chosen yet'),
    el('div', null, more, what && link('Open', () => ask('open', { what }))))
  return el('section.sheet', null, el('h1', null, 'Files'), el('div.scroll', null,
    el('h2', null, 'Folders'),
    place('Package', S.root, 'package', link('Change', choosePackage)),
    place('Game', S.game, S.game && 'game', [link(S.game ? 'Change' : 'Choose', () => chooseGame(false)), link('Pick its program', () => chooseGame(true))]),
    place('Shader cache', S.cache, S.cache && 'cache', link(S.cache ? 'Move' : 'Choose', () => moveCache(false))),
    place('Saves', 'The launcher never writes your saves', 'saves'),
    place('Save copies', 'Your saves before each of the last 5 starts', 'backups'),
    place('Copies', 'Settings files as they were before your last 20 saves here', 'copies'),
    place('Keys', 'bin\\bindings.ini', 'keys'),
    place('Start options', 'options.ini', 'options'),
    el('h2', null, 'DLSS and FSR'),
    el('table', null, S.runtimes.map(r => el('tr', null, el('td', null, r.kind + ' ' + r.name),
      r.there ? el(r.unused ? 'td.no' : 'td', null, r.version || 'There') : el(r.unused ? 'td.no' : 'td.miss', null, 'Missing'),
      el('td.no', null, r.unused ? 'Not used: ' + r.unused : r.file)))),
    S.last_start.length > 0 && [el('h2', null, 'What the last start found'), el('ul.last', null, S.last_start.map(l => el('li', null, l)))]))
}

function welcome() {
  return el('section.play', null, title(),
    S.zipped
      ? el('p.say.bad', null, 'This was started from inside the zip. Close it, right-click the zip, choose "Extract All…", and start the launcher from the new folder.')
      : el('p.say', null, 'Choose the folder you unpacked the package to: the one with the bin folder in it. A launcher in that folder finds it by itself.'),
    el('button.draw', { onclick: choosePackage }, el('b', null, '蔵'), 'CHOOSE THE FOLDER'))
}

// ---- The window ----
function draw() {
  const list = document.getElementById('list')
  const cats = () => document.querySelector('.cats') || {}
  const held = list && { of: list.dataset.of, top: list.scrollTop, cats: cats().scrollTop }
  const panel = document.querySelector('.panel')?.scrollTop
  const pages = { play: playPage, settings: settingsPage, presets: presetsPage, keys: keysPage, tools: toolsPage, log: logPage, files: filesPage, help: helpPage }
  page.replaceChildren(S.root ? pages[at]() : welcome())
  const now = document.getElementById('list')
  if (now && held) {
    cats().scrollTop = held.cats || 0
    if (held.of === now.dataset.of) now.scrollTop = held.top
  }
  const again = document.querySelector('.panel')
  if (again && panel) again.scrollTop = panel
  document.body.classList.toggle('wide', !!S.root && at !== 'play')
  document.getElementById('tabs').replaceChildren(...(S.root ? PAGES : []).map(([id, kanji, name]) =>
    el('button', { role: 'tab', 'aria-selected': String(id === at), onclick: () => go(id) }, el('b', { 'aria-hidden': 'true' }, kanji), name)))
}
function go(id) {
  if (id === at) return
  at = id
  if (id === 'log') { logText = null; loadLog() }
  draw()
  if (id === 'tools') TOOLS[inTool][1]?.()
  const cut = document.getElementById('cut')
  cut.classList.remove('go'); void cut.offsetWidth; cut.classList.add('go')
}
let polling = null
async function poll() {
  clearTimeout(polling)
  const s = await invoke('status').catch(() => null)
  // Whatever goes wrong with one answer, the next is still asked for.
  if (s) await took(s).catch(e => console.warn(e))
  clearTimeout(polling)
  polling = setTimeout(poll, status.job?.going ? 400 : 2000)
}
async function took(s) {
  const plain = ({ job, ...rest }) => JSON.stringify(rest)
  const changed = plain(status) !== plain(s)
  const ended = status.running && !s.running
  status = s
  showJob(s.job)
  const job = s.job
  if (job && !job.going) {
    s.job = null
    await invoke('cache_seen')
    await load()
    toast(say(job.said) + (/[.]$/.test(job.said) ? '' : '.'), !job.good)
    if (at === 'tools') TOOLS[inTool][1]?.()
  } else if (ended) await load()
  else if (changed && (at === 'play' || at === 'presets' || (at === 'tools' && inTool === 'Shaders')) && !page.querySelector('select:focus')) draw()
}
function showJob(job) {
  const box = document.getElementById('job')
  box.hidden = !job?.going
  if (!job?.going) return
  const part = job.total ? job.done / job.total : 0
  box.querySelector('span').textContent = job.step === 2 ? 'Removing the old files' : `Copying and checking the shader cache: ${Math.floor(part * 100)}%`
  box.querySelector('progress').value = part
  box.querySelector('button').hidden = job.step === 2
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
document.getElementById('undo').addEventListener('click', () => { drop(); draw() })
document.querySelector('#job button').addEventListener('click', () => ask('cache_stop'))
document.getElementById('window').addEventListener('click', e => {
  const what = e.target.closest('button')?.dataset.do
  if (what === 'close' && status.job?.going) { toast('The shader cache is being moved. Wait for it, or press Stop first.', true); return }
  if (what) window.__TAURI__.window.getCurrentWindow()[what]()
})
document.addEventListener('keydown', e => {
  if (document.getElementById('ask').open) return
  if (e.ctrlKey && e.key === 's') { e.preventDefault(); save() }
  if (e.ctrlKey && e.key === 'f' && S?.root) { e.preventDefault(); go('settings'); document.getElementById('search').focus() }
})
document.addEventListener('contextmenu', e => e.preventDefault())

load().then(() => {
  if (S.root && PAGES.some(([id]) => id === S.page)) go(S.page)
  picture().catch(() => {})
  poll()
})
