import type { AppError } from '../types'

/** Goes through JSON, as the desktop bridge does, so reactive objects are accepted too. */
export const clone = <V>(value: V): V => JSON.parse(JSON.stringify(value)) as V

export const fail = (code: string, message: string): never => {
  throw { code, message, retryable: false } satisfies AppError
}
