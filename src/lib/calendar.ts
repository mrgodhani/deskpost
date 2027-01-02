/** A day is its local midnight. Counting by date keeps it there when the clocks change. */
export const dayOf = (ms: number): Date => addDays(new Date(ms), 0)

export const addDays = (day: Date, count: number): Date =>
  new Date(day.getFullYear(), day.getMonth(), day.getDate() + count)

/** The same day of another month, or its last one: a month after January 31 is February 28. */
export function addMonths(day: Date, count: number): Date {
  const last = new Date(day.getFullYear(), day.getMonth() + count + 1, 0)
  return addDays(last, Math.min(0, day.getDate() - last.getDate()))
}

/** That day at so many minutes after midnight, by the clock on the wall. */
export const timeOn = (day: Date, minutes: number): number =>
  new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, minutes).getTime()

type WeekInfo = { firstDay: number }

/** The day a week starts on in the user's region, where 0 is Sunday. */
export function firstWeekday(language = Intl.DateTimeFormat().resolvedOptions().locale): number {
  // Newer engines have the method, older ones the property.
  const region = new Intl.Locale(language) as Intl.Locale & {
    getWeekInfo?: () => WeekInfo
    weekInfo?: WeekInfo
  }
  return ((region.getWeekInfo?.() ?? region.weekInfo)?.firstDay ?? 7) % 7
}

/** Whole weeks around a month. Always six, so that the size stays the same. */
export function weeksOf(month: Date, first = firstWeekday()): Date[][] {
  const start = new Date(month.getFullYear(), month.getMonth(), 1)
  const before = (start.getDay() - first + 7) % 7
  return Array.from({ length: 6 }, (_, week) =>
    Array.from({ length: 7 }, (_, day) => addDays(start, week * 7 + day - before)),
  )
}

const twelveHours = () => !!Intl.DateTimeFormat([], { hour: 'numeric' }).resolvedOptions().hour12

/**
 * Minutes after midnight in what was typed, such as "9", "9:30", "930", "3 pm" or "15:00".
 * Where the clock has twelve hours, 1 to 6 alone means the afternoon; "06:00" is the morning.
 */
export function readTime(text: string, twelve = twelveHours()): number | null {
  const found = /^(\d{1,2})(?:[:.h\s]?(\d{2}))?\s*(?:([ap])\.?\s?(?:m\.?)?)?$/i.exec(text.trim())
  if (!found) return null
  const half = found[3]?.toLowerCase()
  const minutes = Number(found[2] ?? 0)
  let hours = Number(found[1])
  if (minutes > 59 || hours > 23 || (half && (hours < 1 || hours > 12))) return null
  if (half) hours = (hours % 12) + (half === 'p' ? 12 : 0)
  else if (twelve && /^[1-6]/.test(found[1]!) && hours < 7) hours += 12
  return hours * 60 + minutes
}

/** A time as the user's region writes it, unless that could not be read back when it is edited. */
export function writeTime(minutes: number): string {
  const time = new Date(2000, 0, 1, 0, minutes)
  const parts = { hour: 'numeric', minute: '2-digit' } as const
  const own = time.toLocaleTimeString([], parts)
  if (readTime(own) === minutes) return own
  return time.toLocaleTimeString('en-US', {
    ...parts,
    hourCycle: twelveHours() ? 'h12' : 'h23',
  })
}
