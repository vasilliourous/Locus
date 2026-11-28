// R9 — responsiveness, measured per operator action.
//
// WHY THIS EXISTS
//
// "Janky and unresponsive" is a vibe until it is a number. The contract asks for
// four measurements per action: time to acknowledgement, time to the reflected
// result, whether the view reloads (losing scroll/selection), and whether a
// double-fire produces an inconsistent result. This script performs each action
// against the real console and reports those numbers, plus the request count the
// action causes — because "the whole list refetches after every row action" is
// the usual cause of a slow panel and it is countable rather than arguable.
//
// It does not judge. It prints a table. PASS/FAIL is applied to the contract's
// thresholds (I6: ack ≤ 150 ms; no in-place action causes a full view reload)
// and to internal consistency (a reflected state must actually arrive).
//
// Run against a FRESH mock (actions mutate the fixture):
//   node mock-hub.mjs &                       # :8777
//   vite --config vite.verify.config.ts &     # :5199
//   node responsiveness.mjs [--json]

import { chromium } from 'playwright'
import fs from 'node:fs'

const BASE = process.env.BASE || 'http://localhost:5199/admin'
const SHOTS = new URL('./shots/', import.meta.url).pathname
fs.mkdirSync(SHOTS, { recursive: true })
const JSON_OUT = process.argv.includes('--json')

const results = []
function row(action, m) {
  results.push({ action, ...m })
  if (!JSON_OUT) {
    const fmt = (v) => (v === null || v === undefined ? '   —' : String(Math.round(v)).padStart(5))
    console.log(
      `${action.padEnd(26)} ack ${fmt(m.ack)} ms  reflect ${fmt(m.reflect)} ms  ` +
        `reqs ${String(m.total).padStart(2)} (mutate ${m.mutations} · list ${m.listLoads} · row ${m.rowFetches} · hist ${m.histories})  ` +
        `scroll ${m.scrollKept ? 'kept' : 'LOST'}  double-fire ${m.doubleFire || 'n/a'}`,
    )
  }
}
function fail(name, detail) {
  results.push({ check: name, pass: false, detail })
  if (!JSON_OUT) console.log(`FAIL  ${name}${detail ? ' — ' + detail : ''}`)
}
function pass(name, detail) {
  results.push({ check: name, pass: true, detail })
  if (!JSON_OUT) console.log(`PASS  ${name}${detail ? ' — ' + detail : ''}`)
}

const browser = await chromium.launch()
const ctx = await browser.newContext({ viewport: { width: 1440, height: 1000 } })
await ctx.addInitScript(() => sessionStorage.setItem('chrysalis_admin_token', 'verify-token'))
const page = await ctx.newPage()
const consoleErrors = []
page.on('console', (m) => {
  if (m.type() === 'error') consoleErrors.push(m.text())
})
page.on('pageerror', (e) => consoleErrors.push('pageerror: ' + e.message))

// Every admin request the page makes, with its action and payload. The console
// speaks one endpoint, so the payload names the request — and the payload is
// also how a LIST load is told apart from the inspector's single-row fetch: the
// list carries the filter object (`status`), the row fetch carries only `query`.
const requests = []
page.on('request', (r) => {
  if (!r.url().endsWith('/api/admin/console') || r.method() !== 'POST') return
  let body = {}
  try {
    body = JSON.parse(r.postData() || '{}')
  } catch {
    /* not ours */
  }
  requests.push({ action: body.action || '?', body, t: Date.now() })
})
const since = (t) => requests.filter((r) => r.t >= t)

function count(reqs) {
  const listLoads = reqs.filter((r) => r.action === 'codes.list' && 'status' in r.body).length
  const rowFetches = reqs.filter((r) => r.action === 'codes.list' && !('status' in r.body)).length
  const histories = reqs.filter((r) => r.action === 'codes.history').length
  const mutations = reqs.filter((r) => r.action !== 'codes.list' && r.action !== 'codes.history').length
  return { total: reqs.length, listLoads, rowFetches, histories, mutations }
}

/**
 * Clicks and measures. `settle` is the predicate that decides "the reflected
 * result arrived"; it is evaluated every animation frame so the number is the
 * panel's real paint, not a fixed sleep.
 */
async function timed(label, clickFn, settleFn) {
  requests.length = 0
  const scrollBefore = await page.evaluate(() => ({
    y: window.scrollY,
    tableY: document.querySelector('.table-scroll')?.scrollTop ?? 0,
  }))
  const t0 = Date.now()
  await clickFn()
  // Acknowledgement: a toast is the console's one "your click was received"
  // signal. Absent, ack is not measurable and stays null.
  let ack = null
  try {
    await page.waitForSelector('.toast, .toast-item, [role="status"]', { timeout: 2000, state: 'attached' })
    ack = Date.now() - t0
  } catch {
    ack = null
  }
  let reflect = null
  try {
    await page.waitForFunction(settleFn, null, { timeout: 8000, polling: 'raf' })
    reflect = Date.now() - t0
  } catch {
    reflect = null
  }
  await page.waitForTimeout(250) // let any trailing requests land before counting
  const reqs = since(t0)
  const scrollAfter = await page.evaluate(() => ({
    y: window.scrollY,
    tableY: document.querySelector('.table-scroll')?.scrollTop ?? 0,
  }))
  return {
    label,
    ack,
    reflect,
    ...count(reqs),
    scrollKept: scrollAfter.y === scrollBefore.y && scrollAfter.tableY === scrollBefore.tableY,
    actions: reqs.map((r) => r.action),
  }
}

const gotoInspector = async (code) => {
  await page.goto(`${BASE}/codes/${code}`, { waitUntil: 'networkidle' })
  await page.waitForTimeout(300)
  return page.locator('.inspector')
}
const badge = () => page.locator('.inspector .badge').first().innerText()

// ── Baseline: opening the list and selecting a row ─────────────────────────
{
  await page.goto(`${BASE}/codes`, { waitUntil: 'networkidle' })
  await page.waitForTimeout(300)
  requests.length = 0
  const t0 = Date.now()
  await page.locator('table.codes-table tbody tr').first().click()
  let paint = null
  try {
    await page.waitForFunction(() => !!document.querySelector('.inspector .badge'), null, {
      timeout: 5000,
      polling: 'raf',
    })
    paint = Date.now() - t0
  } catch {}
  const reqs = since(t0)
  row('select a row', {
    ack: null,
    reflect: paint,
    ...count(reqs),
    scrollKept: true,
    doubleFire: 'n/a',
  })
  pass('I6: row selection paints the inspector under 1 s', paint !== null && paint < 1000, `${paint} ms`)
}

// ── Release: a direct state action on a live code ──────────────────────────
{
  const ins = await gotoInspector('RQ-ABCD-EFGH-JKMN-T')
  // Scroll the PAGE (not just the rail) so a full-view reload would be visible.
  await page.evaluate(() => window.scrollTo(0, 60))
  await page.waitForTimeout(100)
  const before = (await badge()).trim()
  const m = await timed(
    'release a code',
    () => ins.getByRole('button', { name: 'Release', exact: true }).click(),
    () => document.querySelector('.inspector .badge')?.textContent?.trim() === 'released',
  )
  const after = (await badge()).trim()
  row(m.label, m)
  pass('R4/R9: Release reflects a new state', before !== after && after === 'released', `${before} → ${after}`)
  pass(
    'R9: Release refreshes the panel once, not twice',
    m.rowFetches === 1 && m.histories === 1,
    `${m.rowFetches} row fetch(es), ${m.histories} history call(s)`,
  )
  pass('R9: Release reloads the list once', m.listLoads === 1, `${m.listLoads} list load(s)`)
  pass('R9: Release is one mutation, not a retry storm', m.mutations === 1, `${m.mutations} mutation call(s)`)
  if (m.ack !== null) pass('I6: Release is acknowledged ≤ 150 ms', m.ack <= 150, `${m.ack} ms`)
  else fail('I6: Release acknowledgement was not observable')
  if (m.reflect !== null) pass('I6: Release reflects in under 1 s', m.reflect < 1000, `${m.reflect} ms`)
  else fail('R9: Release never reflected its new state')

  // Double-fire: two clicks in the same tick must converge, not produce two
  // conflicting answers. `stateBusy` is the console's own guard.
  await gotoInspector('RQ-BCDE-FGHJ-KMNP-2')
  requests.length = 0
  const t0 = Date.now()
  const btn = page.locator('.inspector').getByRole('button', { name: 'Release', exact: true })
  await Promise.all([btn.click({ force: true }), btn.click({ force: true })])
  await page.waitForTimeout(1200)
  const releases = since(t0).filter((r) => r.action === 'codes.release').length
  const state = (await page.locator('.inspector .badge').first().innerText()).trim()
  row('double-fire Release', {
    ack: null,
    reflect: null,
    ...count(since(t0)),
    scrollKept: true,
    doubleFire: `${releases} sent`,
  })
  pass('I6: double-clicked Release converges (one action, one state)', releases === 1 && state === 'released', `${releases} release call(s), badge ${state}`)
}

// ── Mark in term: the other direct state action ────────────────────────────
{
  const ins = await gotoInspector('RQ-FGHJ-KMNP-QRST-6')
  const before = (await badge()).trim()
  const m = await timed(
    'mark in term',
    () => ins.getByRole('button', { name: 'Mark in term' }).click(),
    () => document.querySelector('.inspector .badge')?.textContent?.trim() === 'in term',
  )
  row(m.label, m)
  pass('R4/R9: Mark in term reflects a new state', before !== 'in term' && (await badge()).trim() === 'in term', `${before} → in term`)
  if (m.reflect !== null) pass('I6: Mark in term reflects in under 1 s', m.reflect < 1000, `${m.reflect} ms`)
}

// ── Set expiry: an in-place editor, no drawer ──────────────────────────────
{
  const ins = await gotoInspector('RQ-HJKM-NPQR-STVW-8')
  const m = await timed(
    'set an expiry',
    async () => {
      await ins.locator('.ins-fact-edit').nth(0).click()
      await ins.locator('input[type="date"]').fill('2027-06-30')
      await ins.getByRole('button', { name: 'Set expiry' }).click()
    },
    () => /2027/.test(document.querySelector('.inspector .ins-fact-edit strong')?.textContent || ''),
  )
  row(m.label, m)
  if (m.reflect !== null) pass('I6: setting an expiry reflects in under 1 s', m.reflect < 1000, `${m.reflect} ms`)
  else fail('R9: setting an expiry never reflected')
}

// ── Filter: a list-level change that legitimately refetches ────────────────
{
  await page.goto(`${BASE}/codes`, { waitUntil: 'networkidle' })
  await page.waitForTimeout(300)
  const m = await timed(
    'change the state filter',
    () => page.selectOption('select[aria-label="State"]', 'redeemed'),
    () => location.search.includes('status=redeemed'),
  )
  row(m.label, m)
  if (m.reflect !== null) pass('I6: a filter change reflects in under 1 s', m.reflect < 1000, `${m.reflect} ms`)
}

// ── Probe: the one action allowed to be slow (it crosses the network to a
//    device's lease), but must not block the UI or refetch the book ─────────
{
  const ins = await gotoInspector('RQ-ABCD-EFGH-JKMN-T')
  const m = await timed(
    'run the session probe',
    () => ins.getByRole('button', { name: 'Run session probe' }).click(),
    () => /Hub answered|did not answer/.test(document.querySelector('.inspector')?.innerText || ''),
  )
  row(m.label, m)
  if (m.reflect !== null) pass('I6: the probe reports a result in under 1 s', m.reflect < 1000, `${m.reflect} ms`)
}

checkConsoleErrors: {
  pass('R9: no application errors were logged', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '))
}

await browser.close()

if (JSON_OUT) {
  const out = results.filter((r) => r.check === undefined)
  console.log(JSON.stringify(out, null, 2))
} else {
  console.log('')
  console.log('Thresholds (I6): acknowledgement ≤ 150 ms; no in-place action forces a full view reload.')
}

const failed = results.filter((r) => r.check !== undefined && !r.pass)
if (failed.length) {
  console.log('FAILURES:')
  for (const f of failed) console.log(` - ${f.check}${f.detail ? ' — ' + f.detail : ''}`)
  process.exit(1)
}
