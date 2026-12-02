import { describe, expect, test } from 'vitest'

import type { ChrysalisStatus } from '@/services/chrysalis'

import { phaseFromStatus } from './phase'

/**
 * Build a status with the fields this rule reads, defaulting the rest.
 *
 * `activated`, `connected` and `ready` are the three consulted by
 * `phaseFromStatus`; the rest is filled so the object satisfies the type without
 * pulling in a factory.
 *
 * `connected` and `ready` are passed separately rather than derived from one
 * another, because their disagreement is exactly what the rule now reads. An
 * earlier version of this helper set `connected: ready`, which quietly made the
 * connecting case unconstructible — the test could not express the bug it was
 * meant to catch.
 */
const status = (
  activated: boolean,
  connected: boolean,
  ready: boolean,
  bootstrapping = false,
): ChrysalisStatus => ({
  activated,
  // `phaseFromStatus` never reads a suspension either: the gate in `main.tsx`
  // routes a suspended device to the kick-out screen BEFORE any connection
  // phase is computed, so this fixture only ever describes a device that reached
  // the connection screen. `false` keeps it a possible status.
  suspended: false,
  // `phaseFromStatus` never reads this: a damaged sign-in is an Account-screen
  // fact, not a connection phase. Set to the value it always has when
  // `activated` is true — false — so the fixture stays a possible status.
  storedCodeDamaged: false,
  connected,
  ready,
  // The core is "up" precisely when it is running (`connected`) — the backend
  // sets `coreUp` from the readiness probe, and a running core that cannot pass
  // traffic still counts as up. `phaseFromStatus` does not read this field, but
  // the type requires it.
  coreUp: connected,
  // Defaulted false: no route through the maintenance tunnel. The one test that
  // needs it passes it explicitly, because "the relay is carrying this device's
  // traffic" is a distinct fact from any of the three above.
  bootstrapping,
  tier: null,
  deviceId: 'abc123',
  platform: 'windows-x86_64',
  version: '3.2.0',
  subscription: { state: 'unknown' },
  lastConfirmedAt: null,
  // Not read by `phaseFromStatus`; required by the type. `false` is the honest
  // default for a helper describing a settled backend status.
  trafficFlowing: false,
  // Also not read by `phaseFromStatus`. `unlimited` is the honest default for a
  // helper that is not describing a free-tier student — and note it is the
  // variant that renders no bar, so a helper that forgets it cannot accidentally
  // assert metered behaviour.
  allowance: { state: 'unlimited' },
  // Not read by `phaseFromStatus`; required by the type. `none` is the honest
  // default — it is the "this tier has no UoT endpoint" state, which is correct
  // for a helper that is not describing a particular tier, and it is the variant
  // that cannot be mistaken for "configured", so a helper that forgets to set it
  // cannot accidentally assert UDP behaviour.
  udp: { kind: 'none' },
  // Not read by `phaseFromStatus` either, and `null` is the honest default: it
  // means "no blocker is known", which is exactly the state every case in this
  // file is describing. A test that set a blocker here would be asserting about
  // the message rule, not about the phase.
  connectBlocker: null,
  // Also not read here. `unreported` is the honest default for a helper that is
  // not describing a deployment — it means "no beat has told us yet", which is
  // not a claim that the server is behind.
  hubEnforcement: { kind: 'unreported' },
})

describe('connection phase from backend status', () => {
  /**
   * The regression that produced "the traffic panel flashes then disappears".
   *
   * A running, ready core must render as connected — under an old rule it
   * rendered as disconnected, so the panel appeared for one frame after a
   * successful connect and was then wiped by the very next status poll.
   */
  test('a READY core reads as connected, not disconnected', () => {
    expect(phaseFromStatus(status(true, true, true))).toBe('connected')
  })

  test('an activated device with the core down reads as disconnected', () => {
    expect(phaseFromStatus(status(true, false, false))).toBe('disconnected')
  })

  /**
   * The bug this whole rule exists for: a core that is RUNNING but NOT READY
   * must read as `connecting`, never as `connected` and never as `disconnected`.
   *
   * `connected` is the engine process existing, which happens seconds before the
   * tunnel can carry a packet. Latching onto it announced a working tunnel during
   * the dialling window — the "jumps straight to connected even though nothing is
   * routed" report. Collapsing the same window to `disconnected` (the previous
   * fix) was also wrong: it left no state that said work was in progress, so the
   * button jumped from "not connected" to "connected" with nothing in between.
   */
  test('a running-but-not-ready core reads as connecting', () => {
    const starting: ChrysalisStatus = status(true, true, false)
    expect(phaseFromStatus(starting)).toBe('connecting')
    expect(phaseFromStatus(starting)).not.toBe('connected')
    expect(phaseFromStatus(starting)).not.toBe('disconnected')
  })

  /**
   * The app-open case, stated as its own test because it is the one a student
   * actually hits: the status is read once on launch, so a core left dialling by
   * a previous session must render as `connecting` — not as a settled state with
   * no transition.
   */
  test('a half-dialled core found on app open reads as connecting', () => {
    expect(phaseFromStatus(status(true, true, false))).toBe('connecting')
  })

  /**
   * An unactivated device must never show "connected" even if a stale core is
   * somehow running — the activation gate owns the UI, and the connect control
   * is not reachable from there.
   */
  test('an unactivated device reads as unactivated regardless of core state', () => {
    expect(phaseFromStatus(status(false, false, false))).toBe('unactivated')
    expect(phaseFromStatus(status(false, true, false))).toBe('unactivated')
    expect(phaseFromStatus(status(false, true, true))).toBe('unactivated')
  })

  /**
   * `unactivated` and `checking` are different facts, and conflating them was a
   * visible bug: the app told an activated student to find their activation card
   * on every navigation, for as long as one status read took.
   *
   * A settled status can never produce `checking` — only the absence of a status
   * does. Pinned here so a future "simplification" that folds `checking` back into
   * `unactivated` has to delete an explicit test to do it.
   */
  test('a settled status never reports the not-yet-read phase', () => {
    for (const activated of [true, false])
      for (const connected of [true, false])
        for (const ready of [true, false])
          expect(
            phaseFromStatus(status(activated, connected, ready)),
            `${activated}/${connected}/${ready}`,
          ).not.toBe('checking')
  })

  /**
   * Readiness, not mere activation, is what earns the green light: a device whose
   * code is bound but whose core is idle must not read as connected.
   */
  test('activation alone does not read as connected', () => {
    expect(phaseFromStatus(status(true, false, false))).not.toBe('connected')
  })

  /**
   * The reported bug, as a named case: the app said **connected** on a machine
   * with no usable network.
   *
   * The Core process was up, so the old backend reported `ready` from a latch set
   * when the launch call returned, and this rule — reading `ready` honestly —
   * rendered "connected" for a tunnel that could not carry a packet. Readiness is
   * now probed against the Core's control API, so a Core that cannot answer
   * arrives here as `connected && !ready`.
   *
   * This test pins the SCREEN's half of that contract: given the corrected
   * backend, a running-but-unanswering core must never render as connected.
   */
  test('a core that cannot answer never reads as connected', () => {
    const noNetwork: ChrysalisStatus = status(true, true, false)
    expect(phaseFromStatus(noNetwork)).not.toBe('connected')
    expect(phaseFromStatus(noNetwork)).toBe('connecting')
  })

  /**
   * The maintenance tunnel is its own phase, and it is NOT "disconnected".
   *
   * On a network that blocks the hub by name, the app reaches the hub through the
   * free-tier relay before the plan tunnel can exist. Reporting that as
   * `disconnected` would be a lie of the same shape as the old "connecting" bug:
   * the student is on a route that works, and the screen says nothing is running.
   */
  test('a device on the maintenance route reads as bootstrapping, not disconnected', () => {
    const relayed = status(true, false, false, true)
    expect(phaseFromStatus(relayed)).toBe('bootstrapping')
    expect(phaseFromStatus(relayed)).not.toBe('disconnected')
  })

  /**
   * It outranks the connected/connecting split but never outranks `unactivated`:
   * a device with no code is at the activation gate whatever route it has.
   */
  test('an unactivated device stays unactivated even when the relay is carrying it', () => {
    expect(phaseFromStatus(status(false, false, false, true))).toBe(
      'unactivated',
    )
  })

  /**
   * A ready plan tunnel outranks nothing about the bootstrap *phase*: the
   * `bootstrapping` flag is process-wide and is NOT cleared when the relay is
   * stopped (`prefer_maintenance()` is set for the life of the session once a
   * direct call produced no HTTP status — see `activation_tunnel.rs`). So this
   * pins only that a status with `bootstrapping: false` and `ready: true` reads as
   * connected — i.e. that `connected` is derivable at all — NOT that the backend
   * ever turns the flag off after switching. It does not.
   */
  test('a ready tunnel reads as connected when the bootstrap flag is clear', () => {
    expect(phaseFromStatus(status(true, true, true, false))).toBe('connected')
  })

  /**
   * And the consequence of the flag never being cleared, stated as a test so no
   * reader has to take the prose on faith: a device that switched to the relay and
   * then brought its plan tunnel up keeps reading `bootstrapping`, because
   * `bootstrapping` is checked before the connected/ready split.
   *
   * THIS IS A REAL, VISIBLE LIMITATION, not a test of intended behaviour. The
   * connection screen derives its "connected" label and its accent from
   * `phase === 'connected'` (`pages/connection.tsx`), so on this path a working
   * plan tunnel renders as "Not connected". It only bites a device that has
   * ALREADY switched to the backup route — `prefer_maintenance()` is set only
   * after a direct call produced no HTTP status — so an ordinary network never
   * reaches it. Recorded here because the phase cannot express it and a reader
   * should know the flag outranks `ready` on purpose.
   */
  test('a stuck bootstrap flag hides a ready plan tunnel from the phase', () => {
    expect(phaseFromStatus(status(true, true, true, true))).toBe(
      'bootstrapping',
    )
  })
})
