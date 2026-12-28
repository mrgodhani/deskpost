/// <reference types="vite/client" />
declare module '@fontsource-variable/inter/wght.css'

interface ImportMetaEnv {
  /** Address that receives reports of bad AI answers. Set for release builds. */
  readonly VITE_SUPPORT_EMAIL?: string
}

/** Made by pnpm notices. A development build may have none. */
declare module 'virtual:licences' {
  import type { LicenceList } from '@/lib/types'
  const list: LicenceList | null
  export default list
}
