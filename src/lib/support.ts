import type { AiPreview } from './types'

/** Set when a release is built. Without it the report button is not shown. */
export const SUPPORT_EMAIL: string = import.meta.env.VITE_SUPPORT_EMAIL?.trim() ?? ''

/** A report the person edits and sends from their own account. Holds no mail content. */
export const reportBody = (preview: AiPreview): string =>
  [
    'What was wrong with the answer:',
    '',
    '',
    `Provider: ${preview.providerName}`,
    `Model: ${preview.model}`,
    `Task: ${preview.task}`,
    '',
    'The answer and your mail are not included. Paste the answer here only if you want to share it.',
  ].join('\n')
