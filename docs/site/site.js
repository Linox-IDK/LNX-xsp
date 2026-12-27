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
  document.getElementById('shot-link').href = shot.src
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
