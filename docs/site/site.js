'use strict'

// One script for every page: each part runs only where its place exists.
const byId = id => document.getElementById(id)
const REPO = 'https://github.com/Linox-IDK/LNX-xsp'
const RAW = 'https://raw.githubusercontent.com/Linox-IDK/LNX-xsp/main/'
const API = 'https://api.github.com/repos/Linox-IDK/LNX-xsp/releases'
const PAGE = 'https://linox-idk.github.io/LNX-xsp/'
const answer = (url, as) => fetch(url).then(r => (r.ok ? r[as]() : Promise.reject()))

// An element with its words set as text, so nothing from outside is read as markup.
function element(tag, text) {
  const e = document.createElement(tag)
  if (text) e.textContent = text
  return e
}

// One choice pressed in a row of choices.
function choices(selector, chosen) {
  document.querySelector(selector)?.addEventListener('click', e => {
    const button = e.target.closest('button')
    if (!button) return
    for (const b of e.currentTarget.children) b.setAttribute('aria-pressed', String(b === button))
    chosen(button)
  })
}

choices('#run .seg', button => {
  for (const a of document.querySelectorAll('.verdict > [data-for]')) a.hidden = a.dataset.for !== button.dataset.card
})

const SHOTS = {
  play: "The launcher's Play page: the Play button, console, resolution and frame cap",
  settings: "The launcher's settings: the ones most players change",
  presets: "The launcher's presets, with the one suggested for the card",
  controls: "The launcher's controls: camera, first person and the controller's light bar",
}
// The close-ups for phones, and their sizes: each page is cut differently.
const CLOSE = {
  play: [880, 1200],
  settings: [914, 940],
  presets: [888, 948],
  controls: [914, 1180],
}
choices('#launcher .seg', button => {
  const name = button.dataset.shot
  const shot = byId('shot')
  shot.src = `site/img/${name}.webp`
  shot.alt = SHOTS[name]
  const [width, height] = CLOSE[name]
  Object.assign(byId('shot-phone'), { srcset: `site/img/phone-${name}.webp`, width, height })
})

// The newest release, so the button never names an old one. Without an answer
// it stays a link to GitHub's own "latest" page.
if (byId('download')) {
  answer(`${API}/latest`, 'json').then(release => {
    const zip = release.assets.find(a => a.name.endsWith('windows-x64.zip'))
    if (!zip || !zip.browser_download_url.startsWith(`${REPO}/releases/download/`)) return
    byId('download').href = zip.browser_download_url
    byId('version').textContent = `Version ${release.tag_name.replace(/^v/, '')}, ${Math.round(zip.size / 2 ** 20)} MB zip. Free and open source.`
  }).catch(() => {})
}

// Sharing: the phone's own share sheet and copying need this; the other choices are plain links.
const app = byId('share-app')
if (app && navigator.share) {
  app.hidden = false
  app.addEventListener('click', () => navigator.share({ title: 'LNX-xsp', url: PAGE }).catch(() => {}))
}
const copy = byId('share-copy')
if (copy && navigator.clipboard) {
  copy.hidden = false
  copy.addEventListener('click', () => navigator.clipboard.writeText(PAGE)
    .then(() => { copy.textContent = 'Link copied' })
    .catch(() => { copy.textContent = PAGE }))
}

// Releases taken off GitHub take their counts with them: these are the last ones seen.
const REMOVED = [{ tag_name: 'v2.1.0', published_at: '2026-12-26T16:24:12Z', count: 17, note: 'removed, it did not start' }]
const day = when => new Date(when).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })

// Every release with its downloads. Without an answer the numbers in the page stay.
if (byId('rows')) {
  answer(`${API}?per_page=100`, 'json').then(releases => {
    const listed = releases.filter(r => !r.draft).map(r => ({
      tag_name: r.tag_name,
      published_at: r.published_at,
      count: r.assets.reduce((sum, a) => sum + a.download_count, 0),
      note: r.prerelease ? 'pre-release' : '',
    }))
    if (!listed.length) return
    const all = listed.concat(REMOVED.filter(old => !listed.some(r => r.tag_name === old.tag_name)))
      .sort((a, b) => b.published_at.localeCompare(a.published_at))
    const total = all.reduce((sum, r) => sum + r.count, 0).toLocaleString('en-GB')
    byId('total').textContent = total
    byId('hero-count').textContent = `${total} downloads so far`
    byId('rows').replaceChildren(...all.map(r => {
      const row = element('tr')
      const name = element('th', r.tag_name.replace(/^v/, ''))
      name.scope = 'row'
      if (r.note) name.append(' ', element('small', r.note))
      row.append(name, element('td', day(r.published_at)), element('td', r.count.toLocaleString('en-GB')))
      return row
    }))
    byId('count-note').textContent = "Counted live from GitHub. These are downloads of each version's zip, not people."
  }).catch(() => {})
}

// "What's new" is the README's own section, so editing that updates this page.
if (byId('new-list')) {
  answer(`${RAW}README.md`, 'text').then(readme => {
    const part = (readme.split(/^## What's new\s*$/m)[1] || '').split(/^## /m)[0]
    const head = part.match(/\*\*LNX-xsp ([\d.]+)\*\* \(([^)]+)\)/)
    const items = part.split(/\r?\n/).filter(line => line.startsWith('- ')).map(line => written(element('li'), line.slice(2)))
    if (!head || !items.length) return
    byId('new-title').textContent = `What's new in ${head[1]}`
    byId('new-date').textContent = `Released ${head[2]}.`
    byId('new-list').replaceChildren(...items)
  }).catch(() => {})
}

// The Markdown inside a line: code, bold and links, each built as an element.
function written(into, text) {
  for (const part of text.split(/(`[^`]*`|\*\*.+?\*\*|\[[^\]]*\]\([^)]*\))/)) {
    if (part.startsWith('`') && part.endsWith('`') && part.length > 1) into.append(element('code', part.slice(1, -1)))
    else if (part.startsWith('**') && part.endsWith('**') && part.length > 4) into.append(written(element('b'), part.slice(2, -2)))
    else if (/^\[[^\]]*\]\([^)]*\)$/.test(part)) {
      const [, words, to] = part.match(/^\[([^\]]*)\]\(([^)]*)\)$/)
      const link = written(element('a'), words)
      // A file named beside the changelog is opened on GitHub.
      link.href = new URL(to, `${REPO}/blob/main/docs/`).href
      if (link.protocol === 'https:') into.append(link)
      else into.append(words)
    } else if (part) into.append(part)
  }
  return into
}

// The changelog file as one closed part for each version, the newest open.
function versions(markdown) {
  const all = []
  let version, list, item, inner, paragraph
  for (const line of markdown.split(/\r?\n/)) {
    let m
    if ((m = line.match(/^## (.*)/))) {
      version = element('details')
      version.open = !all.length
      version.append(element('summary', m[1].replace(/^LNX-xsp /, '')))
      all.push(version)
      list = item = inner = paragraph = null
    } else if (!version) continue
    else if ((m = line.match(/^###+ (.*)/))) {
      version.append(element('h3', m[1]))
      list = item = inner = paragraph = null
    } else if ((m = line.match(/^[-*] (.*)/))) {
      if (!list) version.append(list = element('ul'))
      list.append(item = written(element('li'), m[1]))
      inner = paragraph = null
    } else if (item && (m = line.match(/^\s+[-*] (.*)/))) {
      if (!inner) item.append(inner = element('ul'))
      inner.append(written(element('li'), m[1]))
    } else if (!line.trim()) paragraph = null
    else if (item && /^\s/.test(line)) written((inner?.lastChild || item), ` ${line.trim()}`)
    else {
      if (!paragraph) version.append(paragraph = element('p'))
      else paragraph.append(' ')
      written(paragraph, line.trim())
      list = item = inner = null
    }
  }
  return all
}

if (byId('log')) {
  answer(`${RAW}docs/CHANGELOG.md`, 'text').then(text => {
    const all = versions(text)
    if (all.length) byId('log').replaceChildren(...all)
  }).catch(() => {})
}
