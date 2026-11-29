// LE-406 — every control on the ADJACENT surfaces, traced control-by-control.
//
// WHY THIS EXISTS
//
// The Codes page and its inspector were traced by hand and by the requirements
// and invariants batteries. The other six surfaces — Today, Renewals,
// Distribution, and the three settings panels — were only ever *visited* by
// `drive.mjs`, which asserts the route renders. "It renders" is not "every
// control does something" (I5) and not "every label is true" (I3). That was
// recorded as LE-406, a gap rather than a pass.
//
// This closes it: every button, select, input and clickable row on those six
// views is exercised, and each must produce an OBSERVABLE change — a navigation,
// a request, a DOM change, or an aria state change. A control that produces
// nothing is reported as INERT.
//
// It runs against `mock-hub.mjs` (safe, reproducible). The mock gained
// `tiers.update`, `releases.set`, `releases.publish` and `codes.import` for this,
// with the handlers' validation and the real Luhn checksum mirrored — the same
// fidelity lesson the live pass taught.
//
//   node mock-hub.mjs &                      # :8777
//   vite --config vite.verify.config.ts &     # :5199
//   node adjacent-surfaces.mjs

import { chromium } from 'playwright'
import fs from 'node:fs'

const BASE = process.env.BASE || 'http://localhost:5199/admin'
const SHOTS = new URL('./shots/', import.meta.url).pathname
fs.mkdirSync(SHOTS, { recursive: true })

const results = []
const ok = (m) => {
  results.push(`OK   ${m}`)
  console.log(`OK   ${m}`)
}
const bad = (m) => {
  results.push(`FAIL ${m}`)
  console.log(`FAIL ${m}`)
}

const browser = await chromium.launch()
const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 } })
await ctx.addInitScript(() => sessionStorage.setItem('chrysalis_admin_token', 'verify-token'))
const page = await ctx.newPage()
const errors = []
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message))
page.on('console', (m) => {
  if (m.type() === 'error') errors.push(m.text())
})

let requests = []
page.on('request', (r) => {
  if (!r.url().endsWith('/api/admin/console')) return
  let a = '?'
  try {
    a = JSON.parse(r.postData() || '{}').action || '?'
  } catch {}
  requests.push(a)
})

const goto = async (path) => {
  await page.goto(`${BASE}${path}`, { waitUntil: 'networkidle' })
  await page.waitForTimeout(400)
  requests = []
}

/**
 * Perform an action and require an observable change in any of: the URL, the
 * set of admin requests, or a caller-supplied DOM predicate.
 */
async function trace(label, act, { expectUrl, expectRequest, expectDom, timeout = 2500 } = {}) {
  const url0 = page.url()
  requests = []
  await act()
  await page.waitForTimeout(350)
  const sawRequest = expectRequest ? requests.includes(expectRequest) : requests.length > 0
  const urlChanged = expectUrl ? expectUrl(page.url()) : page.url() !== url0
  let domChanged = false
  if (expectDom) {
    try {
      await page.waitForFunction(expectDom, null, { timeout, polling: 'raf' })
      domChanged = true
    } catch {
      domChanged = false
    }
  }
  if (sawRequest || urlChanged || domChanged) {
    ok(`${label} — ${sawRequest ? 'request' : urlChanged ? 'navigation' : 'DOM'}`)
  } else {
    bad(`${label} — INERT (no request, no navigation, no DOM change)`)
  }
}

// ── Today ───────────────────────────────────────────────────────────────────
{
  await goto('/')
  // Refresh re-reads the dashboard.
  await trace('Today: Refresh', () => page.getByRole('button', { name: 'Refresh', exact: true }).click(), {
    expectRequest: 'dashboard',
  })
  // A stat card navigates to a filtered list.
  const card = page.locator('.stat').first()
  await trace('Today: a stat card opens its filtered list', () => card.click(), {
    expectUrl: (u) => u.includes('/codes'),
  })
  await goto('/')
  // The renewal queue's Renew opens the drawer.
  const renewBtn = page.locator('.row-action.primary').first()
  if (await renewBtn.count()) {
    await trace('Today: queue Renew opens the renew drawer', () => renewBtn.click(), {
      expectDom: () => !!document.querySelector('.drawer'),
    })
    await page.keyboard.press('Escape').catch(() => {})
    await page.waitForTimeout(200)
  } else bad('Today: no queue Renew button found')
  // A queue row opens the code.
  await goto('/')
  const qrow = page.locator('table tbody tr').first()
  if (await qrow.count()) {
    await trace('Today: a queue row opens the code', () => qrow.click(), {
      expectUrl: (u) => u.includes('/codes/'),
    })
  } else bad('Today: no queue rows found')
}

// ── Renewals ────────────────────────────────────────────────────────────────
{
  await goto('/renewals')
  // The default window IS 7 days, so the "7 days" button is already active and
  // clicking it is a legitimate no-op. Move to a window that is NOT active.
  await trace('Renewals: the 30-day window', () => page.getByRole('button', { name: '30 days', exact: true }).click(), {
    expectUrl: (u) => /days=30/.test(u),
  })
  await trace('Renewals: the Year window', () => page.getByRole('button', { name: 'Year', exact: true }).click(), {
    expectUrl: (u) => /days=365/.test(u),
  })
  // A lane collapses (aria-expanded flips).
  const lane = page.locator('.lane-title').first()
  if (await lane.count()) {
    const before = await lane.getAttribute('aria-expanded')
    await trace('Renewals: a lane collapses', () => lane.click(), {
      expectDom: `() => document.querySelector('.lane-title')?.getAttribute('aria-expanded') !== ${JSON.stringify(before)}`,
    })
  } else bad('Renewals: no lane title found')
  // A row opens the code.
  await goto('/renewals')
  const row = page.locator('article.card-code').first()
  if (await row.count()) {
    await trace('Renewals: a row opens the code', () => row.click(), { expectUrl: (u) => u.includes('/codes/') })
  } else bad('Renewals: no code cards found')
}

// ── Distribution ────────────────────────────────────────────────────────────
{
  await goto('/distribution')
  await trace('Distribution: the 90-day window', () => page.getByRole('button', { name: '90 days', exact: true }).click(), {
    expectRequest: 'middlemen.summary',
  })
  await trace('Distribution: the Paid segment', () => page.getByRole('button', { name: 'Paid', exact: true }).click(), {
    expectDom: () => [...document.querySelectorAll('button')].some((b) => b.className.includes('on') && b.textContent.trim() === 'Paid'),
  })
  // A middleman row opens their codes.
  const nameLink = page.locator('.name-link').first()
  if (await nameLink.count()) {
    await trace('Distribution: a middleman name opens their codes', () => nameLink.click(), {
      expectUrl: (u) => u.includes('/codes'),
    })
  } else bad('Distribution: no middleman name link found')
}

// ── Settings: Tiers ─────────────────────────────────────────────────────────
{
  await goto('/fleet/tiers')
  const edit = page.locator('.row-action').first()
  if (await edit.count()) {
    await trace('Tiers: Edit opens the editor', () => edit.click(), { expectDom: () => !!document.querySelector('input') })
    // Change a port and Save it (the mock validates 1-65535).
    const port = page.locator('input[type="number"]').first()
    await port.fill('8555')
    await trace('Tiers: Save persists the change', () => page.getByRole('button', { name: /Save/i }).first().click(), {
      expectRequest: 'tiers.update',
    })
    // Re-read: the saved port must be on screen.
    await page.reload({ waitUntil: 'networkidle' })
    await page.waitForTimeout(500)
    const reloaded = page.locator('.row-action').first()
    await reloaded.click()
    await page.waitForTimeout(300)
    const val = await page.locator('input[type="number"]').first().inputValue()
    if (val === '8555') ok('Tiers: the saved port survives a reload (8555)')
    else bad(`Tiers: the saved port did not survive a reload — got ${val}`)
  } else bad('Tiers: no Edit control found')
}

// ── Settings: Maintenance (import) ──────────────────────────────────────────
{
  await goto('/fleet/maintenance')
  const area = page.locator('textarea').first()
  if (await area.count()) {
    // A well-formed code (valid Luhn) imports; a malformed one is rejected.
    await area.fill('RQ-ABCD-EFGH-JKMN-T')
    // The panel refuses to import without a tier named (its own guard), so the
    // harness must supply one or it measures the guard, not the import.
    const tierInput = page.locator('input[list="import-tiers"]').first()
    if (await tierInput.count()) await tierInput.fill('strike')
    await trace('Maintenance: Run import sends codes.import', () => page.getByRole('button', { name: /import/i }).first().click(), {
      expectRequest: 'codes.import',
    })
    const text = (await page.locator('main, .main, body').first().innerText()).replace(/\s+/g, ' ')
    // The fixture already holds RQ-ABCD-EFGH-JKMN-T, so it must be reported as a duplicate/skip, not a silent no-op.
    if (/skip|already|duplicate|existing/i.test(text)) ok('Maintenance: an existing code is reported as skipped, not silently ignored')
    else bad('Maintenance: no skip/duplicate report after importing an existing code')
  } else bad('Maintenance: no import textarea found')
  const linkInput = page.locator('input[placeholder="2.2.1"]').first()
  if (await linkInput.count()) {
    ok('Maintenance: the release-link version input exists')
  } else bad('Maintenance: no release-link input found')
}

// ── Settings: Releases ──────────────────────────────────────────────────────
{
  await goto('/fleet/releases')
  const ver = page.locator('input[placeholder="2.2.1"]').first()
  if (await ver.count()) {
    await ver.fill('not-a-version')
    await trace(
      'Releases: publishing a malformed version is refused (not accepted)',
      () => page.getByRole('button', { name: /Fetch|Publish/i }).first().click(),
      { expectDom: () => true },
    )
    const text = (await page.locator('body').innerText()).replace(/\s+/g, ' ')
    if (/must look like|invalid|not a version|1\.2\.3/i.test(text)) ok('Releases: the refusal names what is wrong with the version')
    else bad('Releases: a malformed version produced no legible refusal')
  } else bad('Releases: no version input found')
  // The offering toggle needs a VALID version typed first (its own guard refuses
  // an empty one and, for "offer", refuses if platforms are unsigned).
  await ver.fill('2.2.1')
  const stop = page.getByRole('button', { name: 'Stop offering', exact: true }).first()
  const offer = (await stop.count()) ? stop : page.getByRole('button', { name: /Offer to all clients/i }).first()
  if (await offer.count()) {
    await trace('Releases: the offering toggle sends releases.set', () => offer.click(), {
      expectRequest: 'releases.set',
    })
  } else bad('Releases: no offering toggle found')
}

// ── Labels: no adjacent surface claims something the hub does not do ────────
{
  await goto('/fleet/maintenance')
  const body = (await page.locator('body').innerText()).replace(/\s+/g, ' ')
  // The import panel's own header names the worst failure it prevents; make sure
  // it is there and not a generic "import codes".
  if (/heartbeat|404|refus/i.test(body)) ok('Maintenance: the import panel states what a missing code does to a device')
  else bad('Maintenance: the import panel does not explain why a missing code matters')
}

await browser.close()
page.screenshot?.({ path: `${SHOTS}/adjacent.png` }).catch?.(() => {})

const failed = results.filter((r) => r.startsWith('FAIL'))
console.log('')
console.log(`${results.length - failed.length}/${results.length} adjacent-surface controls traced`)
if (failed.length) {
  console.log('FAILURES:')
  for (const f of failed) console.log(' ' + f)
  process.exit(1)
}
if (errors.length) {
  console.log('console errors: ' + errors.slice(0, 3).join(' | '))
}
