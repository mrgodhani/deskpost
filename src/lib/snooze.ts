export interface SnoozeChoice {
  label: string
  at: number
}

const at = (base: Date, days: number, hour: number) => {
  const d = new Date(base)
  d.setDate(d.getDate() + days)
  d.setHours(hour, 0, 0, 0)
  return d.getTime()
}

/** Only offers times that are still ahead. Monday means the next one. */
export function snoozeChoices(now = Date.now()): SnoozeChoice[] {
  const today = new Date(now)
  const toMonday = (8 - today.getDay()) % 7 || 7
  const toSaturday = (6 - today.getDay() + 7) % 7
  return [
    { label: 'In 2 hours', at: now + 2 * 3_600_000 },
    { label: 'This evening', at: at(today, 0, 18) },
    { label: 'Tomorrow morning', at: at(today, 1, 8) },
    ...(toSaturday > 1 ? [{ label: 'This weekend', at: at(today, toSaturday, 9) }] : []),
    { label: 'Next week', at: at(today, toMonday, 8) },
  ].filter((c, i) => c.at > now && (i !== 1 || c.at - now > 3 * 3_600_000))
}

export const choiceTime = (ms: number): string =>
  new Date(ms).toLocaleString([], { weekday: 'short', hour: 'numeric', minute: '2-digit' })

/** Value for <input type="datetime-local"> in the user's own time zone. */
export function localInput(ms: number): string {
  const d = new Date(ms)
  return new Date(ms - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16)
}
