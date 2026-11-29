import { createContextState } from 'foxact/create-context-state'

// save the state of each profile item loading
// Only the provider is consumed (`main.tsx`). The two accessors are
// destructured to keep the tuple's positions and deliberately not exported:
// nothing reads the loading cache, and exporting them advertised an API with no
// caller.
const [LoadingCacheProvider] = createContextState<Set<string>>(new Set())

// There is no theme-mode context: Chrysalis has one permanent appearance
// (`services/theme.ts`), so there is no mode for a provider to carry. Removing
// it also removes a context whose value could change identity on every render
// and defeat every `memo` below it.
export { LoadingCacheProvider }
