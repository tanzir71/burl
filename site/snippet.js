// Keep output out of requests, attributes, page titles and HTML.
const output = document.getElementById('output')
const body = document.getElementById('snippet-body')
const statusLine = document.getElementById('snippet-status')

function readSnippet() {
  output.textContent = ''
  body.hidden = true
  statusLine.textContent = 'This link is incomplete or invalid. Ask for a new copy.'
  if (!location.hash) {
    statusLine.textContent = 'Open the full link shared from Burl, including everything after the #.'
    return
  }
  const hash = location.hash
  if (hash.length > 5471) return
  const parts = /^#v1\.([1-9]\d{0,3})\.([A-Za-z0-9_-]+)$/.exec(hash)
  if (!parts || Number(parts[1]) > 4096) return
  try {
    const raw = atob(parts[2].replaceAll('-', '+').replaceAll('_', '/'))
    if (raw.length !== Number(parts[1])) return
    const bytes = Uint8Array.from(raw, c => c.charCodeAt(0))
    const text = new TextDecoder('utf-8', {fatal: true, ignoreBOM: true}).decode(bytes)
    if (!text.trim() || /[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(text)) return
    output.textContent = text
    body.hidden = false
    statusLine.textContent = 'Shared as plain text. Check any commands before running them.'
  } catch {
    // Keep the invalid-link message. Never echo or log the fragment.
  }
}

readSnippet()
window.addEventListener('hashchange', readSnippet)
document.addEventListener('keydown', event => {
  if (event.altKey && !event.metaKey && !event.ctrlKey && !event.shiftKey &&
      event.code === 'KeyC' && !body.hidden && !event.repeat) {
    event.preventDefault()
    body.querySelector('button').click()
  }
})
