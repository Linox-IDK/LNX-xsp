'use strict'
const { invoke } = window.__TAURI__.core
const page = document.getElementById('page')
const PLACES = [['play', '抜', 'Play'], ['settings', '刃', 'Settings'], ['mods', '改', 'Mods'], ['help', '助', 'Help & tools']]
const MOST = 'Most used', PRESETS = 'Presets', KEYS = 'Keybinds', SWITCHES = 'Switches'
/** What `--page` takes besides a page's own name. */
const SHORT = { presets: PRESETS, keys: KEYS, tools: 'Check this PC', log: 'Last run', files: 'Files', shaders: 'Shaders', report: 'Report a problem', photos: 'Photos' }

let S = null // the backend's state
let newer = null // a release newer than this one
let updating = false
let at = 'play'
let cat = MOST // the page open in Settings
let inTool = 'Guide' // the page open in Help & tools
let find = '' // what is searched for: its results stand in place of the page
const been = [] // the pages before this one, for Back
const leftAt = {} // the page each place of the settings was left at
let open = null // the preset shown open
let status = { running: false, left: null, minutes: null, job: null, run: { going: false, code: null, said: '' } }
let most = 0 // the most shaders seen waiting in this run
const pending = new Map() // option -> new value
const flips = new Map() // switch -> new value, or null for off
const bound = new Map() // key binding -> its keys, 'A, B'
const modded = new Map() // preset of the mod menu -> new value, '' for none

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
function question(title, body, yes, other, no = 'Cancel') {
  const d = document.getElementById('ask')
  return new Promise(done => {
    const end = v => { d.oncancel = null; d.close(); done(v) }
    d.replaceChildren(el('h1', null, title), ...[body].flat(9).filter(Boolean).map(b => typeof b === 'string' ? el('p', null, b) : b),
      el('div.foot', null, el('button.blade', { onclick: () => end('yes') }, yes), other && el('button.plain', { onclick: () => end('other') }, other),
        el('button.link', { onclick: () => end(null) }, no)))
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
  const n = pending.size + flips.size + bound.size + modded.size
  document.getElementById('bar').hidden = !n
  document.getElementById('pending').textContent = `${n} ${n === 1 ? 'change' : 'changes'} not saved`
}
async function save() {
  const changes = [...pending].map(([key, value]) => ({ key, value }))
  const switches = [...flips].map(([name, value]) => ({ name, value }))
  const keys = [...bound].map(([key, value]) => ({ key, value }))
  const mods = [...modded].map(([key, value]) => ({ key, value }))
  if (!changes.length && !switches.length && !keys.length && !mods.length) return true
  const made = await ask('save', { changes, switches, bound: keys, mods })
  if (made === undefined) return false
  drop()
  await load()
  toast(made ? 'Saved. The files as they were are kept: Help & tools, Files, Copies.' : 'Saved.')
  return true
}
function drop() { pending.clear(); flips.clear(); bound.clear(); modded.clear(); bar() }
async function load() { S = await invoke('state'); draw() }

// ---- Play ----
function shaderText() {
  if (!S.cache) return 'No folder chosen yet. '
  return { ready: 'Built, no long wait', maybe: 'May build again: the program is newer', cold: 'To be built: the first start is long (about 30 minutes)' }[S.shaders]
}
const building = () => status.running && status.left > 50
function headline() {
  if (!S.can_play) return ['This is Linux: settings, presets, keys, logs and reports work here. The game itself starts on Windows only.']
  if (S.game_problem) return [say(S.game_problem) + '.', true]
  if (building()) return ['Stay in the menu until the shaders are built, or the world stays black.' + (status.minutes ? ` About ${status.minutes} min left.` : '')]
  if (status.running) return ['The game is running. Settings can be saved again when it is closed.']
  const reason = status.run.reason
  if (reason) return [`${reason.title} ${reason.todo}`, true]
  if (status.run.code) return [(/^NOT STARTED: /m.test(status.run.said) ? 'The game was not started. ' : 'The game closed with an error. ') + why(status.run.said), true]
  if (S.problem) return [S.problem, true]
  return ['Settings are read at the start. Change them here first, or with F10 in the game.']
}
/** The button that goes with why the game stopped. */
const CURES = {
  memory: ["Open Windows' memory settings", async () => { const said = await ask('fix', { what: 'memory' }); if (said) toast(said) }],
  presets: ['Choose a lighter preset', () => to(PRESETS)],
  nvidia: ['Open the NVIDIA setting', () => to('NVIDIA setting')],
  driver: ['Get the newest driver', () => ask('open_page', { what: 'driver' })],
  check: ['Check this PC', () => to('Check this PC')],
  report: ['Make a report', () => to('Report a problem')]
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
const NVIDIA = 'The game needs one setting of the NVIDIA driver: the shader heap bit (0x001ABC0F = 0x40000000), for the game only. Without it the graphics card can reset and the game closes.'
const ADMIN = 'Windows will ask for administrator rights, because driver settings need them. Nothing else is changed, the old value is kept, and it can be taken out again under Help & tools.'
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
  if (!await warned()) return
  most = 0
  if (await ask('play_game', { launch: S.launch, how }) === undefined) return
  status = { ...status, running: true, left: null, minutes: null, run: { going: true, code: null, said: '' } }
}
const LEVELS = { low: 'Low', medium: 'Medium', high: 'High', extreme: 'Extreme' }
const warnList = all => el('ul.warns', null, all.map(w => el('li', null, el('b', { class: w.level }, LEVELS[w.level]), el('span', null, w.text))))
/** Says what the PC is short of, if anything; false when the player cancels the start. */
async function warned() {
  const all = await ask('warnings')
  if (!all?.length) return true
  const list = warnList(all)
  const heading = all.length === 1 ? 'One warning before you play' : `${all.length} warnings before you play`
  if (!all.some(w => w.fix === 'nvidia')) return await question(heading, list, 'Start anyway', null, 'Cancel start') === 'yes'
  // What can be put right here comes first: its page has the button that sets it.
  const v = await question(heading, list, 'Fix NVIDIA setting', 'Start anyway', 'Cancel start')
  if (v === 'yes') to('NVIDIA setting')
  return v === 'other'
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
    : !S.can_play ? el('button.draw', { disabled: true }, el('b', null, '抜刀'), 'WINDOWS ONLY')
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
        el('button', { 'aria-pressed': String(v === S.launch.intro), disabled: busy, onclick: () => launch({ intro: v }) }, t))),
      el('span', null, 'Preset'),
      el('button.plain', { onclick: () => to(PRESETS) }, S.presets.find(usedPreset)?.name || 'Your own settings')),
    el('dl.facts', null,
      newer && !busy && fact('New version', el('button.blade', { onclick: updateNow }, `Update to ${newer.version}`)),
      fact('Card', S.card.name ? `${S.card.name}, ${Math.round(S.card.vram_mb / 1024)} GB` : 'Not found'),
      fact('Upscalers', kinds.length ? kinds.join(' and ') + ' ready' : 'None found', missing > 0 && `, ${missing} ${missing === 1 ? 'file' : 'files'} missing`),
      fact('Shaders', shaderText(), !S.cache && el('button.link', { onclick: () => moveCache(false) }, 'Choose the folder')),
      S.launch.wide && fact('Ultrawide', 'The mod is on. ', el('button.link', { onclick: () => to('Ultrawide mod') }, 'Change')),
      S.driver && fact('Driver', S.driver + ' ', el('button.link', { onclick: () => ask('open_page', { what: 'driver' }) }, "Open NVIDIA's page")),
      !busy && S.can_play && !!status.run.reason?.fix && fact('What to do', el('button.plain', { onclick: CURES[status.run.reason.fix][1] }, CURES[status.run.reason.fix][0])),
      !busy && S.can_play && !S.game_problem && fact('Trouble?', S.safe && [el('button.link', { onclick: () => start('safe') }, 'Safe start'), ', '], el('button.link', { onclick: () => start('detailed') }, 'start with a detailed log'), ', ', el('button.link', { onclick: () => to('Check this PC') }, 'check this PC'), ', ', el('button.link', { onclick: copyInfo }, 'copy my PC info')),
      !busy && !!status.run.code && fact('Last run', el('button.link', { onclick: () => to('Last run') }, 'Read the log'))))
}
/** Asks, downloads and puts in the newer release, then starts the launcher again. */
async function updateNow() {
  const v = await question(`Update to ${newer.version}?`, [
    `The new package is downloaded from GitHub (${Math.round(newer.size / 2 ** 20)} MB), checked, and put into this folder.`,
    "Your game folder, settings, keys, saves and shader cache stay. The files it replaces are kept in update-backup, in the package's folder.",
  ], 'Update')
  if (v !== 'yes') return
  const d = document.getElementById('ask'), line = el('p', null, 'Downloading…')
  d.replaceChildren(el('h1', null, 'Updating'), line, el('p', null, 'Leave this window open.'))
  d.oncancel = e => e.preventDefault()
  d.showModal()
  updating = true
  const watch = setInterval(async () => {
    const got = await invoke('update_progress')
    if (got) line.textContent = got < newer.size ? `Downloading: ${Math.floor(got * 100 / newer.size)}%` : 'Putting it in…'
  }, 500)
  try {
    await invoke('update_install')
    line.textContent = 'Done. The launcher starts again now.'
    await invoke('update_restart')
  } catch (e) {
    d.close()
    toast(say(e) + '.', true)
  } finally {
    clearInterval(watch)
    updating = false
  }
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
    const slider = el('input', { type: 'range', min: 0, max: row.choices.length - 1, value: i >= 0 ? i : [row.default, '100%'].map(v => row.choices.indexOf(v)).find(at => at >= 0) ?? 0, 'aria-label': row.label, disabled: locked,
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

function settingRow(row, whose) {
  if (row.key === 'ds_lightbar') return padRow()
  const c = whose && S.categories.find(c => c.rows.includes(row))
  return el('div.row' + (pending.has(row.key) ? '.changed' : ''), null,
    el('strong', null, row.label),
    el('p.about', null, row.about.replace(/ Takes effect at the next start\.?/, '')),
    c && el('p.whose', null, el('button.link', { onclick: () => to(c.name) }, `${c.place} › ${c.name}`)),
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
/** The light bar of a DualShock 4 or DualSense: a colour wheel while one is connected. The colour is
 * the LARP_DS_LIGHTBAR line of extra-env.txt; the game's own option goes back to default, or it would win. */
const PAD_LINE = 'LARP_DS_LIGHTBAR', MAGENTA = 'ff0090'
const hex = rgb => rgb.map(v => Math.round(v).toString(16).padStart(2, '0')).join('')
/** Hue in turns, saturation and value 0 to 1. */
const fromHsv = (h, s, v) => [5, 3, 1].map(n => { const k = (n + h * 6) % 6; return 255 * v * (1 - s * Math.max(0, Math.min(k, 4 - k, 1))) })
function toHsv(c) {
  const [r, g, b] = [0, 2, 4].map(i => parseInt(c.slice(i, i + 2), 16) / 255)
  const v = Math.max(r, g, b), d = v - Math.min(r, g, b)
  const h = !d ? 0 : v === r ? (g - b) / d : v === g ? 2 + (b - r) / d : 4 + (r - g) / d
  return [((h / 6) + 1) % 1, v ? d / v : 0, v]
}
function padColour() {
  if (flips.has(PAD_LINE)) return flips.get(PAD_LINE) ?? MAGENTA
  const line = S.switches.find(s => s.name === PAD_LINE && s.on)
  const named = { magenta: MAGENTA, blue: '0040ff', red: 'ff0000', green: '00ff40', white: 'ffffff', off: 'off' }
  return named[rowOf('ds_lightbar')?.value] ?? line?.value ?? MAGENTA
}
function pickPadColour(value) {
  const row = rowOf('ds_lightbar'), line = S.switches.find(s => s.name === PAD_LINE && s.on)
  if (value === (line?.value ?? MAGENTA) && !(row && row.value !== 'default')) flips.delete(PAD_LINE)
  else flips.set(PAD_LINE, value)
  if (row) set(row, flips.has(PAD_LINE) ? 'default' : row.value)
  invoke('pad_light', { colour: value }).catch(() => {})
  bar()
}
function colourWheel(off) {
  const size = 180, r = size / 2
  const canvas = el('canvas.wheel', { width: size, height: size, tabindex: 0, 'aria-label': 'Colour wheel' })
  const g = canvas.getContext('2d')
  let [h, s, v] = toHsv(padColour() === 'off' ? MAGENTA : padColour())
  if (v < .1) v = 1
  const disc = g.createImageData(size, size)
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
    const dx = x + .5 - r, dy = y + .5 - r, far = Math.hypot(dx, dy) / r
    if (far > 1) continue
    disc.data.set([...fromHsv((Math.atan2(dy, dx) / (2 * Math.PI) + 1) % 1, far, 1), 255], (y * size + x) * 4)
  }
  const swatch = el('span.swatch'), name = el('small')
  const show = () => {
    const now = padColour()
    g.putImageData(disc, 0, 0)
    if (now !== 'off') {
      const a = h * 2 * Math.PI
      g.beginPath(); g.arc(r + Math.cos(a) * s * (r - 6), r + Math.sin(a) * s * (r - 6), 6, 0, 2 * Math.PI)
      g.lineWidth = 3; g.strokeStyle = '#000'; g.stroke(); g.lineWidth = 1.5; g.strokeStyle = '#fff'; g.stroke()
    }
    swatch.style.background = now === 'off' ? 'transparent' : '#' + now
    name.textContent = now === 'off' ? 'Left alone' : '#' + now.toUpperCase()
  }
  const take = () => { pickPadColour(hex(fromHsv(h, s, v))); show(); canvas.closest('.row')?.classList.toggle('changed', flips.has(PAD_LINE)) }
  const at = e => {
    const box = canvas.getBoundingClientRect(), dx = e.clientX - box.left - box.width / 2, dy = e.clientY - box.top - box.height / 2
    h = (Math.atan2(dy, dx) / (2 * Math.PI) + 1) % 1
    s = Math.min(1, Math.hypot(dx, dy) / (box.width / 2))
    take()
  }
  if (!off) {
    canvas.onpointerdown = e => { canvas.setPointerCapture(e.pointerId); at(e) }
    canvas.onpointermove = e => { if (canvas.hasPointerCapture(e.pointerId)) at(e) }
    canvas.onkeydown = e => {
      const turn = { ArrowLeft: -.02, ArrowRight: .02 }[e.key], out = { ArrowUp: .05, ArrowDown: -.05 }[e.key]
      if (!turn && !out) return
      e.preventDefault(); e.stopPropagation()
      h = (h + (turn || 0) + 1) % 1; s = Math.max(0, Math.min(1, s + (out || 0))); take()
    }
  }
  const bright = el('input', { type: 'range', min: 10, max: 100, value: Math.round(v * 100), disabled: off, 'aria-label': 'Brightness',
    oninput: e => { v = e.target.value / 100; take() } })
  show()
  return el('div.picker', null, canvas, el('label', null, 'Brightness', bright), el('div.chosen', null, swatch, name),
    el('div.seg', null, el('button', { disabled: off, onclick: () => { pickPadColour(MAGENTA); draw() } }, 'Magenta'),
      el('button', { disabled: off, onclick: () => { pickPadColour('off'); draw() } }, 'Off')))
}
function padRow() {
  const box = el('div.ctl', null, el('small', null, 'Looking for a controller'))
  let seen
  const look = async () => {
    const pad = await ask('playstation_pad')
    if (!box.isConnected) return
    if (pad !== seen) {
      seen = pad
      if (pad) invoke('pad_light', { colour: padColour() }).catch(() => {})
      box.replaceChildren(pad ? colourWheel(false) : el('p.note', null, 'No PlayStation controller detected'), pad ? el('small', null, pad + ' connected') : el('small', null, 'Connect a DualShock 4 or DualSense to pick a colour.'))
    }
    setTimeout(look, 2000)
  }
  setTimeout(look)
  return el('div.row' + (flips.has(PAD_LINE) ? '.changed' : ''), null,
    el('strong', null, 'PlayStation light bar'),
    el('p.about', null, 'The colour of a DualShock 4 or DualSense. The police lights take over during a chase, then your colour comes back.'),
    box)
}

/** The pages of the settings, place by place, as in the menu over the game (F10); the presets and the switches are here alone. */
function settingPages() {
  const all = []
  for (const [place] of S.places) {
    const of = S.categories.filter(c => c.place === place && c.rows.length)
    if (place === S.places[0][0]) all.push({ place, name: MOST, about: 'What most players change. Each one is in its own category too.' }, { place, name: PRESETS, about: 'A whole set, made for your card' })
    for (const c of of) {
      all.push({ place, name: c.name, about: c.about, n: c.rows.filter(r => pending.has(r.key)).length })
      if (c.name === 'Controls') all.push({ place, name: KEYS, about: 'Keyboard and mouse', n: bound.size })
    }
    if (place === 'Fixes') all.push({ place, name: SWITCHES, about: 'Fixes and tests read at each start', n: flips.size })
  }
  return all
}
function settingRows() {
  if (cat === MOST) return S.most_used.map(rowOf).filter(Boolean).map(r => settingRow(r, true))
  if (cat === SWITCHES) {
    return [el('p.lead.first', null, 'The lines of bin\\extra-env.txt. Off keeps the line in the file with # in front. Some change the shaders, which then build again.'), S.switches.map(switchRow)]
  }
  return S.categories.find(c => c.name === cat).rows.map(r => settingRow(r))
}
function settingsPage() {
  const pages = settingPages()
  const here = pages.find(p => p.name === cat) || pages[0]
  cat = here.name
  leftAt[here.place] = cat
  const changed = place => pages.some(p => p.place === place && p.n)
  const door = place => leftAt[place] || pages.find(p => p.place === place).name
  const own = { [PRESETS]: presetsPage, [KEYS]: keysPage }[cat]
  return el(cat === PRESETS ? 'section.sheet.broad' : 'section.sheet', null,
    el('nav.places', { 'aria-label': 'Settings' }, S.places.map(([name, kanji]) =>
      el('button', { 'aria-current': String(name === here.place), onclick: () => to(door(name)) }, el('b', { 'aria-hidden': 'true' }, kanji), name, changed(name) && el('i', { title: 'Has changes that are not saved' })))),
    S.settings_blocked && el('p.say.bad', null, say(S.settings_blocked) + '.'),
    split(el('nav.rail', { 'aria-label': here.place }, pages.filter(p => p.place === here.place).map(p =>
      el('button', { 'aria-current': String(p === here), onclick: () => to(p.name) }, el('span', null, p.name, p.n > 0 && el('i', null, String(p.n))), el('small', null, p.about)))),
    own ? own() : el('div.scroll', null, settingRows())))
}
/** The pages of a place down the side, and the open one with its name over it. */
function split(rail, ...body) {
  const name = at === 'settings' ? cat : inTool
  return el('div.split', null, rail, el('div.pane', { 'data-of': name }, el('h1', null, name), ...body))
}

// ---- Search ----
/** Words a page of Help & tools is looked for by, besides its name. */
const WORDS = { Guide: 'help start first how', 'Check this PC': 'crash closes gpu card resizable bar fix copy info specs discord', 'Restore a save': 'backup copy lost progress undo saves', Mods: 'acheron menu god mode money weapons weather wanted cheat trainer', 'NVIDIA setting': 'driver profile heap crash reset', 'Last run': 'log errors fps', 'Report a problem': 'bug issue send logs', Shaders: 'cache move compile build folder', Files: 'folder saves game package backup copies dlss fsr', Photos: 'pictures camera phone snapshot selfie gallery export jpg', 'Share settings': 'export import friend', 'Ultrawide mod': '21:9 32:9 wide' }
function resultsPage() {
  const words = find.toLowerCase().split(/\s+/).filter(Boolean)
  const hit = t => words.every(w => t.toLowerCase().includes(w))
  const list = el('div.scroll', null)
  const put = (name, rows, go) => { if (rows.length) list.append(el('h2', null, go ? el('button.link', { onclick: () => to(go) }, name) : name), ...rows) }
  const pages = settingPages()
  const doors = [...pages.map(p => p.name), ...Object.keys(TOOLS), 'Mods'].filter(n => hit(`${n} ${WORDS[n] || ''}`))
  if (doors.length) list.append(el('div.tools', null, doors.map(n => el('button.plain', { onclick: () => to(n) }, n))))
  // Names first, then where only the explanation has the words.
  const told = []
  for (const c of S.categories) {
    const named = c.rows.filter(r => hit(`${r.label} ${r.key.replaceAll('_', ' ')} ${c.name}`))
    put(`${c.place} › ${c.name}`, named.map(r => settingRow(r)), c.name)
    told.push(...c.rows.filter(r => !named.includes(r) && hit(`${r.label} ${r.about}`)))
  }
  put('Controls › ' + KEYS, S.keys.filter(a => hit(a.label)).map(keyRow), KEYS)
  put('Fixes › ' + SWITCHES, S.switches.filter(s => hit(`${s.name} ${s.note}`)).map(switchRow), SWITCHES)
  for (const g of S.mods.groups) put(`Mods › ${g.name}`, g.features.filter(f => hit(`${f.name} ${f.about} mod menu`)).map(modRow), 'Mods')
  put('Named in the explanation', told.map(r => settingRow(r, true)))
  if (!list.children.length) list.append(el('p.lead', null, 'Nothing matches. Try one word, such as shadow or DLSS.'))
  return el('section.sheet', null, el('div.pane', { 'data-of': 'find ' + find }, el('h1', null, 'Found'), list))
}

// ---- Presets ----
const usedPreset = p => p.changes.every(c => { const r = rowOf(c.key); return !r || valueOf(r) === c.value }) && (p.series_s === null || p.series_s === S.launch.series_s)
function presetsPage() {
  open = open || S.presets.find(p => p.suggested)?.id
  const line = (label, old, now) => [el('dt', null, label), old === now ? el('dd', null, nice(now)) : el('dd.new', null, el('s', null, nice(old)), nice(now))]
  const box = on => on ? 'Series S' : 'Series X'
  return el('div.blades', null,
    el('p.lead', null, `Made for your ${S.card.name || 'card'}. A preset fills in the settings it lists. Nothing is written until you save, and each one can still be changed on its own.`),
    el('div.rack', null, S.presets.map(p => {
      const used = usedPreset(p)
      const word = used ? 'In use' : p.suggested ? 'Suggested' : null
      if (p.id !== open) {
        return el('button.card', { onclick: () => { open = p.id; draw() } }, el('i'),
          el('div.shut', null, el('b', { 'aria-hidden': 'true' }, p.kanji), el('span', null, p.name), word && el('em', null, word)))
      }
      return el('div.card.open', null, el('i'), el('div.inner', null,
        el('div.head', null, el('b', { 'aria-hidden': 'true' }, p.kanji), el('div', null, el('h2.big', null, p.name), word && el('em', null, word === 'Suggested' ? 'Suggested for this card' : word))),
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
  return [
    el('p.lead', null, 'For mouse and keyboard. F9 and F10 open the panels over the game, F2 frees the mouse, F6 is first person.'),
    off && valueOf(off) === 'off' && el('p.say.bad', null, 'Mouse and keyboard are off. ', el('button.link', { onclick: () => { set(off, 'on'); draw() } }, 'Turn them on')),
    el('div.tools', null, el('button.plain', { onclick: firstKeys }, 'Back to the usual keys'), el('button.plain', { onclick: () => ask('open', { what: 'keys' }) }, 'Open the file')),
    el('div.scroll', null, el('h2', null, 'Mouse'), S.tunes.map(tuneRow), groups.map(g => [el('h2', null, g), S.keys.filter(a => a.group === g).map(keyRow)]))]
}
function firstKeys() {
  const [actions, tunes] = S.first_keys
  for (const a of actions) { const is = S.keys.find(x => x.name === a.name).keys.join(', '); const v = a.keys.join(', '); if (v === is) bound.delete(a.name); else bound.set(a.name, v) }
  for (const t of tunes) { if (t.value === S.tunes.find(x => x.name === t.name).value) bound.delete(t.name); else bound.set(t.name, t.value) }
  bar(); draw()
  toast(bound.size ? 'The usual keys are filled in. Save to keep them.' : 'These are the usual keys already.')
}

// ---- Mods ----
function modRow(f) {
  const now = modded.has(f.preset) ? modded.get(f.preset) : f.value
  const put = v => { if (v === f.value) modded.delete(f.preset); else modded.set(f.preset, v); bar(); draw() }
  return el('div.row' + (modded.has(f.preset) ? '.changed' : ''), null, el('strong', null, f.name), el('p.about', null, f.about),
    el('div.ctl', null, !f.preset ? el('small', null, 'In the menu')
      : f.values.length ? el('select', { 'aria-label': f.name, onchange: e => put(e.target.value) }, f.values.map(([v, t]) => el('option', { value: v, selected: v === now }, t)))
      : el('div.seg', { role: 'group', 'aria-label': f.name }, [['', 'Off'], ['on', 'On']].map(([v, t]) => el('button', { 'aria-pressed': String(v === now), onclick: () => put(v) }, t)))))
}
function modsPage() {
  const m = S.mods
  const again = button('Look again', load)
  const folder = button('Open the folder', () => ask('open', { what: 'mods' }))
  return el('section.sheet', null, el('div.pane', { 'data-of': 'Mods' }, el('h1', null, m.there ? 'Acheron' : 'Acheron Mod menu missing'),
    !m.there ? el('div.scroll.panel', null,
      p('The mod menu is not part of this package. The game runs the same without it.'),
      p('If you have it, put Acheron.dll and Acheron.json into bin\\mods, a folder beside the game\'s program.'),
      el('div.tools', null, again, folder))
      : el('div.scroll', null,
        m.problem && el('p.say.bad', null, say(m.problem) + '.'),
        el('p.lead.first', null, `For single player. ${m.key || 'F4'} opens it in the game. What you choose here is on from the start; everything can be changed in the menu.`),
        m.groups.map(g => [el('h2', null, g.name), g.features.map(modRow)]),
        el('div.tools', null, again, folder, m.version && el('small', null, 'Version ' + m.version)))))
}

// ---- Tools ----
const known = {} // what the tools found: kept while the page is open
const p = (...t) => el('p', null, ...t)
const button = (text, f, main) => el(main ? 'button.blade' : 'button.plain', { onclick: async e => { const b = e.currentTarget; b.disabled = true; try { await f() } finally { b.disabled = false } } }, text)
async function look(name, what) { known[what] = undefined; if (at === 'help') draw(); known[what] = await invoke(name).catch(e => ({ error: say(e) + '.' })); if (at === 'help') draw() }

const FIX = {
  unblock: ['Remove the marks', () => repair('unblock')], driver: ["Open NVIDIA's page", () => ask('open_page', { what: 'driver' })],
  card: ['Use the strong card', async () => { if (await question('Use the strong graphics card?', ['Windows is told to start LNX-xsp\'s own program and the game on the high-performance card.', 'This is the setting under Windows Settings, Display, Graphics. It is for your account only and needs no administrator.'], 'Set it')) await repair('card') }]
}
const lookAtPc = () => Promise.all([look('check_pc', 'pc'), look('warnings', 'warns')])
async function repair(what) { const said = await ask('fix', { what }); if (said) { toast(said); await lookAtPc() } }
function checkTool() {
  const all = known.pc, warns = known.warns?.length ? known.warns : null
  return [p('For a game that closes at once. It looks at Windows, the package\'s files, your graphics cards and their settings. Looking changes nothing; each fix is a button of its own.'),
    ...(warns ? [el('h2', null, 'Warnings before you play'), warnList(warns), el('h2', null, 'Checks')] : []),
    !all ? p('Looking…') : all.error ? p(all.error) : el('ul.found', null, all.map(f => el(`li.${f.mark}`, null, el(`i.${f.mark}`), f.text, f.fix && button(FIX[f.fix][0], FIX[f.fix][1])))),
    all && !all.error && !warns && !all.some(f => f.mark === 'bad') && p('Nothing wrong was found. If the game still closes, make a report.'),
    el('div.tools', null, button('Look again', lookAtPc), button('NVIDIA setting', () => to('NVIDIA setting')), button('Copy my PC info', copyInfo), button('Report a problem', () => to('Report a problem')))]
}
function nvidiaTool() {
  const s = known.nvidia
  const word = { none: 'No NVIDIA driver was found, so there is nothing to set.', set: 'It is set. Nothing to do.', missing: 'It is missing.', unknown: 'The driver could not be asked.' }
  const write = async remove => {
    const body = remove ? ['The old value is put back. Without the setting the game may close with a graphics card error.', 'Windows will ask for administrator rights, because driver settings need them.'] : [NVIDIA, ADMIN]
    if (!await question(remove ? 'Take the setting out?' : 'Set the NVIDIA setting?', body, remove ? 'Take it out' : 'Set it')) return
    const now = await ask('nvidia_write', { remove })
    if (now) toast(!remove ? 'The setting is in.' : now.state === 'set' ? 'There was nothing to put back: it was not set from here.' : 'The old value is back.')
    await look('nvidia_status', 'nvidia')
  }
  return [p(NVIDIA), p('It is looked at before every start, and you are asked if it is missing.'),
    p(el('strong', null, !s ? 'Asking the driver…' : s.error || word[s.state]), s?.why && s.state !== 'none' ? ' ' + s.why : ''),
    s && !s.error && s.state !== 'none' && el('div.tools', null, s.state !== 'set' && button('Set it', () => write(false), true), s.state !== 'missing' && button('Take it out', () => write(true)), button('Look again', () => look('nvidia_status', 'nvidia'))),
    s?.state === 'unknown' || s?.state === 'missing' ? p('If it does not stay: turn off automatic game optimization in the NVIDIA App.') : null]
}
function shaderTool() {
  const o = known.shaders
  return [
    status.running
      ? p(el('strong', null, status.left > 50 ? `${status.left.toLocaleString('en')} still to build. ` : status.left === null ? 'The game is starting. ' : 'Nothing left to build. '),
        status.left > 50 ? (status.minutes ? `About ${status.minutes} min left. ` : 'The time left is known in a minute. ') + 'Stay in the menu until then, or the world stays black.' : '')
      : p(el('strong', null, { ready: 'Next start: ready. ', maybe: 'Next start: maybe a build. ', cold: 'Next start: builds all shaders. ' }[o?.shaders] || 'Looking… '), o?.why || o?.error || ''),
    o?.switches?.length > 0 && p('Switches that change the shaders, in use now: ' + o.switches.join(', ') + '. Another value of one builds them all again.'),
    el('div.tools', null, button('Waiting at the start', () => to('At the start')), button('The switches', () => to(SWITCHES)), button('Look again', () => look('shader_outlook', 'shaders'))),
    el('h2', null, 'Where they are kept'), p(S.cache || 'Not chosen yet.'),
    el('div.tools', null, button(S.cache ? 'Move, or use another folder' : 'Choose the folder', () => moveCache(false), true), S.cache && button('To the package folder', () => moveCache(true)), S.cache && button('Open', () => ask('open', { what: 'cache' }))),
    p('A folder that already holds a cache can be picked too: it is then used as it is. Close the game first.')]
}
function shareTool() {
  return [p('Your settings and keys as one file, for a friend or another PC. Your screen size and switches made for one card are left out, and so are saves.'),
    el('div.tools', null, button('Save to a file', async () => { if (!await save()) return; const f = await ask('settings_export'); if (f) toast(`Saved as ${f}.`) }, true), button('Use a file', useFile)),
    p('Using a file shows first what it would change. The files as they were are kept: Files, Copies.')]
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
  return [p('VI-Ultrawide, made by outcome, fills ultrawide screens. It is experimental here, is not part of this package, and sets the size itself. Most ultrawide screens do well without it: pick your size on the Play page.'),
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
  return [p('Your words and the logs go into one zip. You see it before anything is sent.'),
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
// ---- Photos ----
const shots = new Map() // a photo's mark -> its picture, as a blob's address
const picked = new Set() // the marks of those to export together
const when = ph => new Date(ph.taken).toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' })
const two = n => String(n).padStart(2, '0')
const fileName = ph => { const d = new Date(ph.taken); return `Photo ${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}.${two(d.getMinutes())}.${two(d.getSeconds())}` }
/** Gives the picture its address, read from the game's file the first time. */
async function develop(img, ph) {
  if (!shots.has(ph.mark)) shots.set(ph.mark, invoke('photo', { id: ph.id }).then(b => URL.createObjectURL(new Blob([b], { type: 'image/jpeg' }))))
  try { img.src = await shots.get(ph.mark) } catch { shots.delete(ph.mark); img.alt = 'This photo cannot be read' }
}
/** Only what is in sight is read. */
const seen = new IntersectionObserver(all => { for (const e of all) if (e.isIntersecting) { seen.unobserve(e.target); develop(e.target, e.target.photo) } }, { rootMargin: '300px' })
async function lookAtPhotos() {
  await look('photo_list', 'photos')
  const marks = new Set((known.photos?.photos || []).map(ph => ph.mark))
  for (const [mark, url] of shots) if (!marks.has(mark)) { shots.delete(mark); url.then(URL.revokeObjectURL, () => {}) }
  const n = picked.size
  for (const mark of picked) if (!marks.has(mark)) picked.delete(mark)
  if (n !== picked.size) countPicked()
}
/** The marks of what is picked and the buttons over them, without drawing the page again under the focus. */
function countPicked() {
  const all = known.photos?.photos || []
  for (const e of page.querySelectorAll('.shot')) { const on = picked.has(e.dataset.mark); e.classList.toggle('on', on); e.querySelector('.pin').setAttribute('aria-checked', String(on)) }
  const b = page.querySelector('#export')
  if (!b) return
  b.disabled = !picked.size
  b.textContent = picked.size ? `Export ${many(picked.size, 'photo')}` : 'Export'
  page.querySelector('#every').textContent = picked.size === all.length ? 'Pick none' : 'Pick all'
}
const pick = ph => { if (!picked.delete(ph.mark)) picked.add(ph.mark); countPicked() }
/** Saves photos where the player says. Gives what to tell, or null if they changed their mind. */
const exportPhotos = list => invoke('photo_export', { photos: list.map(ph => [ph.id, fileName(ph)]) })
function photosTool() {
  const all = known.photos?.photos
  const again = button('Look again', lookAtPhotos)
  if (!known.photos) return [p('Looking…')]
  if (known.photos.error) return [p(known.photos.error), el('div.tools', null, again)]
  const lost = known.photos.broken > 0 && p(`${many(known.photos.broken, 'photo')} of the game cannot be read: the file is damaged or not finished.`)
  if (!all.length) {
    return [el('div.none', null, el('b', { 'aria-hidden': 'true' }, '写'), el('strong', null, 'No photos yet'), p('Photos you take with the phone in the game are shown here, ready to export.')), lost, el('div.tools', null, again)]
  }
  const out = async e => {
    const b = e.currentTarget
    b.disabled = true
    try { const said = await exportPhotos(all.filter(ph => picked.has(ph.mark))); if (said) { picked.clear(); toast(said) } } catch (e) { toast(say(e) + '.', true) } finally { countPicked() }
  }
  const grid = el('div.shots', { role: 'group', 'aria-label': 'Photos', onkeydown: walkPhotos }, all.map((ph, i) => {
    const img = el('img', { alt: '', draggable: 'false' })
    img.photo = ph
    if (shots.has(ph.mark)) develop(img, ph); else seen.observe(img)
    return el('div.shot' + (picked.has(ph.mark) ? '.on' : ''), { 'data-mark': ph.mark },
      el('button.frame', { tabindex: i ? -1 : 0, 'aria-label': 'Photo of ' + when(ph), onclick: () => enlarge(all, all.indexOf(ph)), onfocus: e => { for (const b of grid.querySelectorAll('.frame')) b.tabIndex = b === e.target ? 0 : -1 } }, img, el('span', null, when(ph))),
      el('button.pin', { role: 'checkbox', tabindex: -1, 'aria-checked': String(picked.has(ph.mark)), 'aria-label': 'Pick the photo of ' + when(ph), title: 'Pick (Space)', onclick: () => pick(ph) }))
  }))
  return [p('Taken with the phone in the game, newest first. Click one to see it large. To export several, pick them by their corner, or with Space.'),
    el('div.tools', null, el('button.blade', { id: 'export', disabled: !picked.size, onclick: out }, picked.size ? `Export ${many(picked.size, 'photo')}` : 'Export'),
      el('button.plain', { id: 'every', onclick: () => { if (picked.size === all.length) picked.clear(); else for (const ph of all) picked.add(ph.mark); countPicked() } }, picked.size === all.length ? 'Pick none' : 'Pick all'), again),
    lost, grid]
}
/** The arrow keys go from photo to photo, and Space picks one. */
function walkPhotos(e) {
  const all = [...e.currentTarget.querySelectorAll('.frame')]
  const i = all.indexOf(e.target)
  if (i < 0 || e.altKey || e.ctrlKey) return
  if (e.key === ' ') { e.preventDefault(); if (!e.repeat) e.target.nextSibling.click(); return }
  const wide = all.filter(b => b.getBoundingClientRect().top === all[0].getBoundingClientRect().top).length
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -wide, ArrowDown: wide, Home: -i, End: all.length - 1 - i }[e.key]
  if (step === undefined) return
  e.preventDefault()
  all[i + step]?.focus()
}
/** One photo, large, with those before and after it. */
function enlarge(all, i) {
  const d = document.getElementById('ask')
  const img = el('img')
  const name = el('span'), said = el('p.said', { role: 'status' })
  const step = by => el('button.plain', { 'aria-label': by < 0 ? 'Newer photo' : 'Older photo', onclick: () => show(i + by) }, by < 0 ? '‹' : '›')
  const newer = step(-1), older = step(1)
  const show = to => {
    if (!all[to]) return
    i = to
    const ph = all[i]
    // A picture of its own each time: a slow one before it cannot come in after it.
    const next = el('img', { alt: 'Photo of ' + when(ph) })
    d.querySelector('img').replaceWith(next)
    develop(next, ph)
    name.textContent = `${when(ph)}, ${ph.width} × ${ph.height}`
    said.textContent = ''
    newer.disabled = !i; older.disabled = i === all.length - 1
    if (d.open && !d.contains(document.activeElement)) save.focus()
  }
  const save = button('Export', async () => {
    said.textContent = ''
    try { const text = await exportPhotos([all[i]]); if (text) said.textContent = text } catch (e) { said.textContent = say(e) + '.' }
  }, true)
  const end = () => { d.close(); d.classList.remove('photo'); d.onkeydown = d.oncancel = d.onclick = null; page.querySelectorAll('.frame')[i]?.focus() }
  d.replaceChildren(img, el('div.foot', null, save, newer, older, name, el('button.link', { onclick: end }, 'Close')), said)
  d.classList.add('photo')
  d.oncancel = e => { e.preventDefault(); end() }
  d.onclick = e => { if (e.target === d) end() }
  d.onkeydown = e => { const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (by && !e.altKey) { e.preventDefault(); show(i + by) } }
  show(i)
  d.showModal()
  save.focus()
}
/** The pages of Help & tools: what draws each, and what it looks up when it is opened. */
const TOOLS = {
  Guide: [guidePage],
  'Check this PC': [checkTool, lookAtPc],
  'NVIDIA setting': [nvidiaTool, () => look('nvidia_status', 'nvidia')],
  'Last run': [logPage, () => { logText = null; loadLog() }],
  'Report a problem': [reportTool],
  'Restore a save': [restoreTool, () => look('save_copies', 'saves')],
  Files: [filesPage],
  Photos: [photosTool, lookAtPhotos],
  Shaders: [shaderTool, () => look('shader_outlook', 'shaders')],
  'Share settings': [shareTool],
  'Ultrawide mod': [wideTool]
}
const HELP = [['Start here', ['Guide']], ['Something is wrong', ['Check this PC', 'NVIDIA setting', 'Last run', 'Restore a save', 'Report a problem']], ['This package', ['Files', 'Shaders', 'Share settings', 'Ultrawide mod']], ['From the game', ['Photos']]]
function helpPage() {
  return el('section.sheet', null, split(
    el('nav.rail', { 'aria-label': 'Help & tools' }, HELP.map(([group, names]) => [el('h2', null, group),
      names.map(name => el('button', { 'aria-current': String(name === inTool), onclick: () => to(name) }, el('span', null, name)))])),
    inTool === 'Last run' ? logPage() : el('div.scroll.panel', null, TOOLS[inTool][0]())))
}

// ---- Guide ----
function guidePage() {
  const link = (text, f) => el('button.link', { onclick: typeof f === 'string' ? () => to(f) : f }, text)
  const row = (name, ...what) => [el('dt', null, name), el('dd', null, ...what)]
  return [
    el('h2', null, 'The first start'),
    p('Choose the game\'s folder, then where the shader cache goes, and press Play. The game holds at its menu while it builds its shaders: about 30 minutes the first time, seconds later. Stay in the menu until then.'),
    el('h2', null, 'In the game'),
    el('dl.sum', null, row('F10', 'Settings and keys'), row('F9', 'Frame rate and memory'), row('F2', 'Frees the mouse'), row('F6', 'First person')),
    el('h2', null, 'If something is wrong'),
    el('dl.sum', null,
      row('It closes at once', link('Check this PC', 'Check this PC'), ', then ', link('the NVIDIA setting', 'NVIDIA setting'), '.'),
      row('After an update', 'Try the safe start on the ', link('Play page', () => go({ at: 'play' })), '. It leaves out bin\\extra-env.txt, every default switch and the ultrawide mod. If that helps, turn the switches back on one at a time.'),
      row('Out of memory', 'Close big programs, and make the Windows page file bigger (32768 MB).'),
      row('Stutters', 'Pick a lighter ', link('preset', PRESETS), ', or lower the texture detail.'),
      row('Still wrong', link('Make a report', 'Report a problem'), '. You see it before it is sent.')),
    el('h2', null, 'Where things are'),
    el('dl.sum', null,
      row('Game folder', link('Files', 'Files')), row('Shader cache', link('Shaders', 'Shaders')),
      row('Fixes', 'Every line of bin\\extra-env.txt is under ', link('Settings, Fixes, Switches', SWITCHES), '.'),
      row('How it went', link('Last run', 'Last run'), ' sums it up: frame rate, memory, errors.'),
      row('Your saves', 'The start copies them first, and the last 5 copies stay. ', link('Restore a save', 'Restore a save'), ' puts one back.')),
    el('h2', null, 'This launcher'),
    p('It works on this PC only. It asks GitHub whether there is a newer version when it opens, and the start script asks once a day (LARP_NO_UPDATE_CHECK=1 turns both off). Anything else it does online comes after a click that says so: an update, the ultrawide mod and sending a report. ', link('All versions', () => ask('open_page', { what: 'releases' })))]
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
  if (at !== 'help' || inTool !== 'Last run' || find) return
  draw()
  const p = document.querySelector('pre')
  p.scrollTop = p.scrollHeight
}
function logPage() {
  const lines = (logText || '').split('\n').filter(l => !onlyBad || /\b(WARN|ERROR)\b|panicked/.test(l))
  const kind = l => /\bERROR\b|panicked/.test(l) ? 'span.e' : /\bWARN\b/.test(l) ? 'span.w' : 'span'
  const filter = (t, v) => el('button', { 'aria-pressed': String(onlyBad === v), onclick: () => { onlyBad = v; draw() } }, t)
  return [
    el('p.lead', null, 'How a run went, and the end of its log. Your Windows user name and PC name are taken out here and in what you copy.'),
    el('div.tools', null,
      el('select', { 'aria-label': 'Which run', onchange: e => { logName = e.target.value; logText = null; loadLog() } }, logNames.map(n => el('option', { value: n, selected: n === logName }, runName(n)))),
      el('button.blade', { onclick: copyLog }, 'Copy log'),
      el('button.plain', { onclick: async () => { const f = await ask('clean_log', { which: logName }); if (f) toast(`Whole log saved as ${f}, without names.`) } }, 'Save whole log'),
      el('button.plain', { onclick: () => ask('open', { what: 'logs' }) }, 'Open folder'),
      el('button.plain', { onclick: loadLog }, 'Refresh'),
      el('div.seg', null, filter('All', false), filter('Warnings and errors', true))),
    lastRun && el('dl.sum', null, lastRun.map(([name, text, bad]) => [el('dt', null, name), el(bad ? 'dd.bad' : 'dd', null, text)])),
    el('pre', { tabindex: 0 }, logText === null ? 'Reading…' : lines.length ? lines.map(l => el(kind(l), null, l + '\n')) : 'No warnings or errors in this part of the log.')]
}
function runName(n) {
  const [, y, m, d, h, i] = n.match(/(\d{4})(\d\d)(\d\d)-(\d\d)(\d\d)/) || []
  return n === 'play.log' ? 'Last run' : `${n.startsWith('crashes') ? 'Crash' : /-err/.test(n) ? 'Errors of' : 'Run until'} ${y}-${m}-${d} ${h}:${i}`
}
async function copyLog() {
  const l = await ask('read_log', { which: logName, whole: true })
  if (!l) return
  await toClipboard(l.text)
  toast('Log copied, without names: its start and its last 3,000 lines.')
}
async function toClipboard(text) {
  try { await navigator.clipboard.writeText(text) } catch {
    const t = el('textarea', { style: 'position:fixed;opacity:0' })
    t.value = text
    document.body.append(t); t.select(); document.execCommand('copy'); t.remove()
  }
}
async function copyInfo() {
  const text = await ask('pc_info', { launch: S.launch })
  if (!text) return
  await toClipboard(text)
  toast('PC info copied. Paste it where you ask for help.')
}

// ---- Restore a save ----
const savedAt = secs => new Date(secs * 1000).toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' })
/** The day and time a copy was made, from its folder's name. */
const madeAt = name => {
  const [, y, mo, d, h, mi] = name.match(/(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})\d{2}$/)
  return savedAt(new Date(y, mo - 1, d, h, mi) / 1000)
}
const size = n => n < 2 ** 20 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 2 ** 20).toFixed(1)} MB`
async function restoreSave(c) {
  if (!await question('Restore this save?', [`Your saves go back to how they were on ${madeAt(c.name)}. Close the game first.`, 'Your saves of now are copied before, and show up here, so you can go back. Settings are not changed.'], 'Restore')) return
  if (await ask('save_restore', { name: c.name }) === undefined) return
  toast('Saves restored.')
  await look('save_copies', 'saves')
}
function restoreTool() {
  const all = known.saves
  return [p('The game\'s saves are copied before each start, and the last 5 copies stay. So restore soon after something goes wrong: every start pushes the oldest one out.'),
    !all ? p('Looking…') : all.error ? p(all.error) : !all.length ? p('No copies yet. The first one is made the second time you start the game.') : el('div', null, all.map(c => el('div.copy', null,
      el('div', null, el('strong', null, madeAt(c.name)),
        el('span', null, `${c.before_restore ? 'Before a restore' : 'Before a start'} · ${many(c.files, 'file')}, ${size(c.bytes)}`, c.changed && ` · last saved ${savedAt(c.changed)}`)),
      button('Restore', () => restoreSave(c))))),
    el('div.tools', null, button('Look again', () => look('save_copies', 'saves')), button('Open the copies', () => ask('open', { what: 'backups' })))]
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
  return [
    el('h2', null, 'Folders'),
    place('Package', S.root, 'package', link('Change', choosePackage)),
    place('Game', S.game, S.game && 'game', [link(S.game ? 'Change' : 'Choose', () => chooseGame(false)), link('Pick its program', () => chooseGame(true))]),
    place('Shader cache', S.cache, S.cache && 'cache', link(S.cache ? 'Move' : 'Choose', () => moveCache(false))),
    place('Saves', 'The game\'s own progress', 'saves'),
    place('Save copies', 'Your saves before each of the last 5 starts', 'backups', el('button.link', { onclick: () => to('Restore a save') }, 'Restore')),
    place('Copies', 'Settings files as they were before your last 20 saves here', 'copies'),
    place('Keys', 'bin\\bindings.ini', 'keys'),
    place('Start options', 'options.ini', 'options'),
    el('h2', null, 'DLSS and FSR'),
    el('table', null, S.runtimes.map(r => el('tr', null, el('td', null, r.kind + ' ' + r.name),
      r.there ? el(r.unused ? 'td.no' : 'td', null, r.version || 'There') : el(r.unused ? 'td.no' : 'td.miss', null, 'Missing'),
      el('td.no', null, r.unused ? 'Not used: ' + r.unused : r.file)))),
    S.last_start.length > 0 && [el('h2', null, 'What the last start found'), el('ul.last', null, S.last_start.map(l => el('li', null, l)))]]
}

function welcome() {
  return el('section.play', null, title(),
    S.zipped
      ? el('p.say.bad', null, 'This was started from inside the zip. Close it, right-click the zip, choose "Extract All…", and start the launcher from the new folder.')
      : el('p.say', null, 'Choose the folder you unpacked the package to: the one with the bin folder in it. A launcher in that folder finds it by itself.'),
    el('button.draw', { onclick: choosePackage }, el('b', null, '蔵'), 'CHOOSE THE FOLDER'))
}

// ---- The window ----
const scrollers = '.scroll, .rail, pre'
function draw() {
  document.querySelector('header .mark').textContent = S?.blood ? 'LNX-XSP (blood)' : 'LNX-XSP'
  const tops = new Map([...page.querySelectorAll(scrollers)].map(e => [e.className, e.scrollTop]))
  const of = () => page.querySelector('.pane')?.dataset.of
  const was = of()
  page.replaceChildren(!S.root ? welcome() : find ? resultsPage() : { play: playPage, settings: settingsPage, mods: modsPage, help: helpPage }[at]())
  if (was && was === of()) for (const e of page.querySelectorAll(scrollers)) if (tops.has(e.className)) e.scrollTop = tops.get(e.className)
  document.body.classList.toggle('wide', !!S.root && (at !== 'play' || !!find))
  document.getElementById('tabs').replaceChildren(...(S.root ? PLACES : []).map(([id, kanji, name]) =>
    el('button', { 'aria-current': String(id === at && !find), onclick: () => go({ at: id }) }, el('b', { 'aria-hidden': 'true' }, kanji), name)))
  document.getElementById('finder').hidden = !S.root
  const back = document.getElementById('return')
  back.hidden = !S.root
  back.disabled = !been.length && !find
  slash?.follow()
}
const where = () => ({ at, cat, inTool })
const pageName = w => w.at === 'play' ? 'Play' : w.at === 'mods' ? 'Mods' : w.at === 'settings' ? w.cat : w.inTool
/** All pages in one row: what is further on comes in from the left edge, what was before from the right. */
const place = w => PLACES.findIndex(([id]) => id === w.at) * 1000 + (w.at === 'settings' ? settingPages().findIndex(p => p.name === w.cat) : w.at === 'help' ? HELP.flatMap(g => g[1]).indexOf(w.inTool) : 0)

/** Opens the page of that name, wherever it is. */
function to(name) { go(name === 'Mods' ? { at: 'mods' } : name in TOOLS ? { at: 'help', inTool: name } : { at: 'settings', cat: name }) }
function go(next, back) {
  const was = where()
  const now = { ...was, ...next }
  const same = pageName(now) === pageName(was) && now.at === was.at
  if (same && !find) return
  if (!back && !same) { been.push(was); if (been.length > 50) been.shift() }
  // What changes: the whole page, the sheet under the places, or the page beside the rail.
  const group = w => settingPages().find(p => p.name === w.cat)?.place
  const part = find || now.at !== was.at || [was, now].some(w => w.at === 'settings' && w.cat === PRESETS) ? ':scope > *' : now.at === 'settings' && group(now) !== group(was) ? '.split' : '.pane'
  const forward = place(now) > place(was)
  const old = page.querySelector(part)
  const rect = old?.getBoundingClientRect()
  const tops = old && [...old.querySelectorAll(scrollers)].map(e => [e, e.scrollTop])
  find = document.getElementById('find').value = ''
  at = now.at; cat = now.cat; inTool = now.inTool
  const running = slash?.early(part, forward)
  if (!running) { slash?.end(); slash = null }
  draw()
  if (!running && old) { wipe(part, old, rect, forward); for (const [e, top] of tops) e.scrollTop = top }
  if (at === 'help') TOOLS[inTool][1]?.()
}
function goBack() {
  if (find) { search(''); return }
  const last = been.pop()
  if (last) go(last, true)
}
function search(text) {
  find = text.trim()
  const field = document.getElementById('find')
  if (!text) field.value = ''
  slash?.end(); slash = null
  draw()
}

/**
 * The page change: a blade goes across, the new page behind it and the old one before it, and lands on the
 * sheet's red edge, to which it is parallel. What the blade has passed can be clicked, and going elsewhere never waits for it. As in the menu over the game.
 */
const still = matchMedia('(prefers-reduced-motion: reduce)')
const WIPE = { duration: 240, easing: 'cubic-bezier(.33, 1, .68, 1)' }
let slash = null
function wipe(part, old, rect, forward) {
  const fresh = () => page.querySelector(part)
  if (!fresh()) return
  if (still.matches) { fresh().animate([{ opacity: 0 }, { opacity: 1 }], { duration: 120, easing: 'ease-out' }); return }
  const box = page.getBoundingClientRect()
  const { left, top, height } = rect
  const edge = innerWidth * .09 // how far the sheet's edge falls to the left on its way down
  const lean = edge / box.height * height
  const thick = 26
  const full = part.startsWith(':') && (old.matches('.broad') || fresh().matches('.broad'))
  const sheet = page.querySelector('.sheet') || (old.matches('.sheet') ? old : null)
  // The blade's foot on this part's lower side, at its start and its end.
  const from = left - lean - thick
  const till = full || !sheet ? innerWidth : box.width * (innerWidth <= 1120 ? .88 : .8) - edge + (box.bottom - rect.bottom) / box.height * edge
  const [a, b] = forward ? [from, till] : [till, from]
  // One side of the blade: left of it, or right.
  const side = (foot, right) => { const x = foot - left, far = right ? 9999 : -9999; return `polygon(${far}px 0, ${x + lean}px 0, ${x}px ${height}px, ${far}px ${height}px)` }
  const clip = right => [{ clipPath: side(a, right) }, { clipPath: side(b, right) }]
  for (const e of [old, ...old.querySelectorAll('[id]')]) e.removeAttribute('id')
  const layer = el('div.leaving', { inert: true, 'aria-hidden': 'true', style: `left:${left}px;top:${top}px;width:${rect.width}px;height:${height}px` }, old)
  const blade = el('div.slash', { 'aria-hidden': 'true', style: `top:${top}px;height:${height}px;left:${left}px` }, el(forward ? 'i' : 'i.back'))
  document.body.append(layer, blade)
  const tilt = x => ({ transform: `translateX(${x - left + lean / 2 - thick / 2}px) skewX(${-Math.atan(lean / height)}rad)` })
  const runs = [old.animate(clip(forward), { ...WIPE, fill: 'forwards' }), blade.firstChild.animate([tilt(a), tilt(b)], { ...WIPE, fill: 'forwards' })]
  let shown = null
  const me = {
    /** The page may be drawn anew on the way: what is there now is what comes in. */
    follow() {
      const e = fresh()
      if (!e) return
      const t = runs[1].currentTime
      shown?.cancel()
      shown = e.animate(clip(!forward), WIPE)
      if (t) shown.currentTime = t
    },
    /** In its first half another page is simply put behind the blade, which goes on. */
    early: (p, way) => p === part && way === forward && runs[1].currentTime < WIPE.duration / 2,
    /** Is the new page to be seen at this point already? */
    passed(x, y) {
      const foot = a + (b - a) * (runs[1].effect.getComputedTiming().progress ?? 1)
      const at = foot + lean * (1 - (y - top) / height)
      return y >= top && (forward ? x < at : x > at + thick)
    },
    end() { layer.remove(); blade.remove(); shown?.cancel() }
  }
  slash = me
  me.follow()
  runs[1].finished.then(() => { if (slash === me) { me.end(); slash = null } }, () => {})
}
// The browser finds what is under the pointer as if the blade had not moved yet. A press behind it therefore
// ends the wipe, and is handed on to what is to be seen there.
document.addEventListener('pointerdown', down => {
  if (!slash?.passed(down.clientX, down.clientY)) return
  slash.end(); slash = null
  const under = e => document.elementFromPoint(e.clientX, e.clientY)?.closest('button, a, select, input, textarea')
  const meant = under(down)
  if (!meant || meant.contains(down.target)) return
  document.addEventListener('pointerup', up => {
    if (under(up) !== meant) return
    meant.focus()
    if (meant.matches('select')) meant.showPicker()
    else meant.click()
  }, { once: true })
}, true)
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
    if (at === 'help') TOOLS[inTool][1]?.()
  } else if (ended) await load()
  else if (changed && (at === 'play' || (at === 'settings' && cat === PRESETS) || (at === 'help' && inTool === 'Shaders')) && !page.querySelector('select:focus')) draw()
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
  if (what === 'close' && updating) { toast('The update is being put in. Wait for it.', true); return }
  if (what === 'close' && status.job?.going) { toast('The shader cache is being moved. Wait for it, or press Stop first.', true); return }
  if (what) window.__TAURI__.window.getCurrentWindow()[what]()
})
const field = document.getElementById('find')
field.addEventListener('input', () => search(field.value))
document.getElementById('return').addEventListener('click', goBack)
for (const what of ['site', 'kofi']) document.getElementById(what).addEventListener('click', () => ask('open_page', { what }))
// The mouse's back button.
document.addEventListener('mouseup', e => { if (e.button === 3 && !document.getElementById('ask').open) { e.preventDefault(); goBack() } })
document.addEventListener('keydown', e => {
  if (document.getElementById('ask').open || !S?.root) return
  if (e.ctrlKey && e.key === 's') { e.preventDefault(); save() }
  if (e.ctrlKey && e.key === 'f') { e.preventDefault(); field.focus(); field.select() }
  if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); goBack() }
  if (e.key === 'Escape') { if (find) { e.preventDefault(); search('') } else if (document.activeElement === field) field.blur() }
})
document.addEventListener('contextmenu', e => e.preventDefault())

load().then(() => {
  const first = SHORT[S.page] || S.page
  if (S.root && PLACES.some(([id]) => id === first)) at = first
  else if (S.root && first in TOOLS) [at, inTool] = ['help', first]
  else if (S.root && settingPages().some(p => p.name === first)) [at, cat] = ['settings', first]
  if (at !== 'play') { draw(); if (at === 'help') TOOLS[inTool][1]?.() }
  picture().catch(() => {})
  poll()
  if (S.root) invoke('update_check').then(found => { newer = found; if (newer && at === 'play') draw() }).catch(() => {})
})
