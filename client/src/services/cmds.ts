import { invoke } from '@tauri-apps/api/core'

import type { ProxyViewV1 } from '@/types/proxy-view'

export async function getProfiles() {
  return invoke<IProfilesConfig>('get_profiles')
}

export async function patchProfilesConfig(profiles: IProfilesConfig) {
  return invoke<ValidationOutcome>('patch_profiles_config', { profiles })
}

export async function patchProfile(
  index: string,
  profile: Partial<IProfileItem>,
) {
  return invoke<void>('patch_profile', { index, profile })
}

export async function getClashInfo() {
  return invoke<IClashInfo | null>('get_clash_info')
}

// Fallback mode read independent of strict mihomo `/configs` deserialization.
export async function getClashMode() {
  return invoke<string | null>('get_clash_mode')
}

export async function getRuntimeConfig() {
  return invoke<IConfigData | null>('get_runtime_config')
}

export async function patchClashConfig(payload: Partial<IConfigData>) {
  return invoke<void>('patch_clash_config', { payload })
}

export async function getProxyView(): Promise<ProxyViewV1> {
  const view = await invoke<ProxyViewV1>('get_proxy_view')
  if (view.schemaVersion !== 1) {
    throw new Error('Unsupported proxy view schema: ' + view.schemaVersion)
  }
  return view
}

export async function getVergeConfig() {
  return invoke<IVergeConfig>('get_verge_config')
}

export async function patchVergeConfig(payload: IVergeConfig) {
  return invoke<void>('patch_verge_config', { payload })
}

export async function takeDnsOverrideNotice() {
  return invoke<boolean>('take_dns_override_notice')
}

export async function takeServiceRepairNotice() {
  return invoke<boolean>('take_service_repair_notice')
}

export async function takeDiscardedKeysNotice() {
  return invoke<string | null>('take_discarded_keys_notice')
}

export async function getSystemProxy() {
  return invoke<{
    enable: boolean
    server: string
    bypass: string
  }>('get_sys_proxy')
}

export async function restartCore() {
  return invoke<void>('restart_core')
}



export type RunningMode = 'Service' | 'NotRunning'

type ServiceHealth =
  | 'unknown'
  | 'ready'
  | 'notInstalled'
  | 'versionMismatch'
  | 'unavailable'

type PendingServiceAction =
  | 'install'
  | 'uninstall'
  | 'reinstall'
  | 'forceReinstall'

/** Consistent core/service snapshot with backend-derived availability flags. */
export interface RunState {
  mode: RunningMode
  service: ServiceHealth
  serviceUnavailableReason: string | null
  pendingAction: PendingServiceAction | null
  isAdmin: boolean
  opInFlight: boolean
  serviceUsable: boolean
  tunCapable: boolean
  serviceNeedsAttention: boolean
}

export const getRuntimeState = async () => {
  return invoke<RunState>('get_runtime_state')
}

export type FailedOperation =
  | 'systemProxyEnable'
  | 'systemProxyDisable'
  | 'systemProxyRestore'
  | 'systemProxyGuard'

export interface PendingFailure {
  code: string
  detail: string
  operation: FailedOperation
  sequence: number
}

export const getPendingFailures = async () => {
  return invoke<PendingFailure[]>('get_pending_failures')
}


export const installService = async () => {
  return invoke<void>('install_service')
}


export const reinstallService = async () => {
  return invoke<void>('reinstall_service')
}

export const repairService = async () => {
  return invoke<void>('repair_service')
}




