import type { ProviderPreset } from '../types'
import list from './presets.json'

/** The desktop app's own list, recorded by the tests of crates/mail. */
export const PRESETS = list as ProviderPreset[]
