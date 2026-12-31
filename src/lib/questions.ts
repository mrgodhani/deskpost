/**
 * Asks one question at a time, and one more afterwards for all that happened meanwhile. The app
 * answers in any order, so two questions at once could leave the older answer in place, and an
 * agent at work is answered many times a second. Whoever asks waits for an answer that is not
 * older than the asking.
 */
export function oneAtATime(ask: () => Promise<void>): () => Promise<void> {
  let asking: Promise<void> | null = null
  let again = false
  return () => {
    if (asking) {
      again = true
      return asking
    }
    asking = (async () => {
      try {
        do {
          again = false
          await ask()
        } while (again)
      } finally {
        asking = null
      }
    })()
    return asking
  }
}
