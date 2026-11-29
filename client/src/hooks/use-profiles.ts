import { revalidateQuery } from '@/services/query-client'

// The only reader is `pages/_layout/hooks/use-layout-events.ts`, which refreshes
// the profile list when the layout is asked to. The `useProfiles` hook and
// `fetchProfilesIntoCache` that used to live here had no caller — this module
// exported an API for a screens layer that does not exist in this product.
const profilesQueryKey = ['getProfiles'] as const

export const revalidateProfiles = () => revalidateQuery(profilesQueryKey)
