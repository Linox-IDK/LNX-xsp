'use strict'

// One choice pressed in a row of choices.
function press(group, button) {
  for (const b of group.children) b.setAttribute('aria-pressed', String(b === button))
}

document.querySelector('#run .seg').addEventListener('click', e => {
  const button = e.target.closest('button')
  if (!button) return
  press(e.currentTarget, button)
  for (const answer of document.querySelectorAll('.verdict > [data-for]')) answer.hidden = answer.dataset.for !== button.dataset.card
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
document.querySelector('#launcher .seg').addEventListener('click', e => {
  const button = e.target.closest('button')
  if (!button) return
  press(e.currentTarget, button)
  const shot = document.getElementById('shot')
  shot.src = `site/img/${button.dataset.shot}.webp`
  shot.alt = SHOTS[button.dataset.shot]
  const phone = document.getElementById('shot-phone')
  const [width, height] = CLOSE[button.dataset.shot]
  Object.assign(phone, { srcset: `site/img/phone-${button.dataset.shot}.webp`, width, height })
})

// The newest release, so the button never names an old one. Without an answer
// it stays a link to GitHub's own "latest" page.
fetch('https://api.github.com/repos/Linox-IDK/LNX-xsp/releases/latest')
  .then(r => (r.ok ? r.json() : Promise.reject()))
  .then(release => {
    const zip = release.assets.find(a => a.name.endsWith('windows-x64.zip'))
    if (!zip || !zip.browser_download_url.startsWith('https://github.com/Linox-IDK/LNX-xsp/releases/download/')) return
    document.getElementById('download').href = zip.browser_download_url
    document.getElementById('version').textContent = `Version ${release.tag_name.replace(/^v/, '')}, ${Math.round(zip.size / 2 ** 20)} MB zip. Free and open source.`
  })
  .catch(() => {})

// Sharing: the phone's own share sheet and copying need this; the other choices are plain links.
const PAGE = 'https://linox-idk.github.io/LNX-xsp/'
if (navigator.share) {
  const app = document.getElementById('share-app')
  app.hidden = false
  app.addEventListener('click', () => navigator.share({ title: 'LNX-xsp', url: PAGE }).catch(() => {}))
}
if (navigator.clipboard) {
  const copy = document.getElementById('share-copy')
  copy.hidden = false
  copy.addEventListener('click', () => navigator.clipboard.writeText(PAGE)
    .then(() => { copy.textContent = 'Link copied' })
    .catch(() => { copy.textContent = PAGE }))
}

// One table row, built as text so that nothing from outside is read as markup.
function element(tag, text) {
  const e = document.createElement(tag)
  e.textContent = text
  return e
}

// Releases taken off GitHub take their counts with them: these are the last ones seen.
const REMOVED = [{ tag_name: 'v2.1.0', published_at: '2026-12-26T16:24:12Z', count: 17, note: 'removed, it did not start' }]
const day = when => new Date(when).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })

// Every release with its downloads. Without an answer the numbers in the page stay.
fetch('https://api.github.com/repos/Linox-IDK/LNX-xsp/releases?per_page=100')
  .then(r => (r.ok ? r.json() : Promise.reject()))
  .then(releases => {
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
    document.getElementById('total').textContent = total
    document.getElementById('hero-count').textContent = `${total} downloads so far`
    document.getElementById('rows').replaceChildren(...all.map(r => {
      const row = document.createElement('tr')
      const name = element('th', r.tag_name.replace(/^v/, ''))
      name.scope = 'row'
      if (r.note) name.append(' ', element('small', r.note))
      row.append(name, element('td', day(r.published_at)), element('td', r.count.toLocaleString('en-GB')))
      return row
    }))
    document.getElementById('count-note').textContent = "Counted live from GitHub. These are downloads of each version's zip, not people."
  })
  .catch(() => {})

// "What's new" is the README's own section, so editing that updates this page.
fetch('https://raw.githubusercontent.com/Linox-IDK/LNX-xsp/main/README.md')
  .then(r => (r.ok ? r.text() : Promise.reject()))
  .then(readme => {
    const part = (readme.split(/^## What's new\s*$/m)[1] || '').split(/^## /m)[0]
    const head = part.match(/\*\*LNX-xsp ([\d.]+)\*\* \(([^)]+)\)/)
    const plain = text => text.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/`/g, '')
    const items = part.split(/\r?\n/).filter(line => line.startsWith('- ')).map(line => {
      const item = document.createElement('li')
      const [, title, rest] = plain(line.slice(2)).match(/^(?:\*\*(.+?)\*\*)?(.*)$/)
      if (title) item.append(element('b', title.replace(/\*\*/g, '')))
      item.append(rest.replace(/\*\*/g, ''))
      return item
    })
    if (!head || !items.length) return
    document.getElementById('new-title').textContent = `What's new in ${head[1]}`
    document.getElementById('new-date').textContent = `Released ${head[2]}.`
    document.getElementById('new-list').replaceChildren(...items)
  })
  .catch(() => {})
