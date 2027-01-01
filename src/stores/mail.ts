import { defineStore } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { plural } from '@/lib/format'
import type {
  Account,
  Category,
  Counts,
  SyncState,
  ThreadAction,
  ThreadDetail,
  ThreadList,
  ThreadSummary,
  View,
} from '@/lib/types'
import { useUi } from './ui'

const PAGE = 60
/** The most the store returns at once. */
const MAX_PAGE = 200
const NO_COUNTS: Counts = { inboxUnread: 0, favourites: 0, snoozed: 0, drafts: 0, categories: {} }

export type Place = View | 'drafts' | 'scheduled'

/** They say something about a conversation, and one goes on reading it. The others clear it away. */
const MARKS = new Set<ThreadAction['type']>([
  'markRead',
  'markUnread',
  'favourite',
  'unfavourite',
  'categorize',
])

export const useMail = defineStore('mail', () => {
  const ui = useUi()
  const accounts = ref<Account[]>([])
  const categories = ref<Category[]>([])
  const counts = ref<Counts>(NO_COUNTS)
  const sync = ref<Record<string, SyncState>>({})
  /** Of the accounts that are shown. */
  const syncStates = computed(() =>
    Object.values(sync.value).filter((s) => !accountId.value || s.accountId === accountId.value),
  )
  const syncProblem = computed(() => syncStates.value.find((s) => s.phase === 'error'))

  const place = ref<Place>('inbox')
  const accountId = ref<string | null>(null)
  const categoryId = ref<string | null>(null)
  const search = ref('')
  const unreadOnly = ref(false)

  const threads = shallowRef<ThreadSummary[]>([])
  const cursor = ref<string | null>(null)
  const loading = ref(false)
  const listError = ref<string | null>(null)
  const openId = ref<number | null>(null)
  const detail = shallowRef<ThreadDetail | null>(null)
  const detailError = ref<string | null>(null)
  const checked = ref<Set<number>>(new Set())
  /** The row last selected or let go. */
  const lastToggled = ref<number | null>(null)
  /** Where a range starts: the same row, until it leaves the list or the selection is let go. */
  let start: number | null = null
  /**
   * What the "Delete for good" dialog asks about. Fixed when it opens: mail that
   * leaves Trash or Junk drops out, and nothing ever takes its place.
   */
  const forGood = shallowRef<number[]>([])
  /** That mail is being deleted, which cannot be stopped. */
  const deletingForGood = ref(false)
  let listRun = 0
  let detailRun = 0
  /** What was read by opening it in the Unread list. */
  const opened = new Set<number>()
  /** The open conversation, once an action took it out of the current list. */
  let taken: number | null = null
  /** Rows that a refresh has to load at least, so that Undo finds all it selects. */
  let least = 0

  const categoryById = computed(() => new Map(categories.value.map((c) => [c.id, c])))
  const openIndex = computed(() => threads.value.findIndex((t) => t.id === openId.value))
  const targets = computed(() =>
    checked.value.size ? [...checked.value] : openId.value !== null ? [openId.value] : [],
  )
  /** Whether all that is shown is selected. */
  const allChecked = computed(
    () => threads.value.length > 0 && threads.value.every((t) => checked.value.has(t.id)),
  )
  const listPlace = computed(() => place.value !== 'drafts' && place.value !== 'scheduled')

  // At once, so that what is selected next sets a new one.
  watch(
    [() => checked.value.size, threads],
    ([n, rows], [before]) => {
      if ((before && !n) || !rows.some((t) => t.id === start)) start = null
    },
    { flush: 'sync' },
  )

  /** Which list is showing. */
  const list = (): ThreadList => ({
    view: place.value as View,
    accountId: accountId.value,
    categoryId: categoryId.value,
    search: search.value.trim() || null,
    unreadOnly: unreadOnly.value,
  })
  const query = (from: string | null, limit = PAGE) => ({ ...list(), cursor: from, limit })
  const isShowing = (which: ThreadList) => JSON.stringify(list()) === JSON.stringify(which)

  const isConnected = (email: string) =>
    accounts.value.some((a) => a.email.toLowerCase() === email.toLowerCase())

  async function loadBasics() {
    const api = useBackend()
    const [a, c, s] = await Promise.all([api.accounts(), api.categories(), api.syncStates()])
    accounts.value = a
    categories.value = [...c].sort((x, y) => x.position - y.position)
    sync.value = Object.fromEntries(s.map((state) => [state.accountId, state]))
    if (accountId.value && !a.some((x) => x.id === accountId.value)) accountId.value = null
  }

  async function loadCounts() {
    counts.value = await useBackend().counts(accountId.value)
  }

  /** Rows that stay in the Unread list though they have been read. */
  const stays = (id: number) => id === openId.value || (opened.has(id) && checked.value.has(id))

  /**
   * Opening a conversation marks it as read. In the Unread list it keeps its
   * place until the person leaves it, so that next and previous still work, and
   * a selected one until it is let go, so that reading does not undo selecting.
   */
  function withRead(items: ThreadSummary[]) {
    if (!unreadOnly.value) return items
    const shown = new Set(items.map((t) => t.id))
    return threads.value.reduce((all, row, at) => {
      if (shown.has(row.id) || row.id === taken || !stays(row.id)) return all
      const following = new Set(threads.value.slice(at + 1).map((t) => t.id))
      const before = all.findIndex((t) => following.has(t.id))
      return all.toSpliced(before < 0 ? all.length : before, 0, { ...row, unread: false })
    }, items)
  }

  /** `keep` refreshes in place without a loading state or losing the scroll position. */
  async function loadThreads(keep = false) {
    if (!listPlace.value) return
    const run = ++listRun
    if (!keep) {
      loading.value = true
      threads.value = []
      listError.value = null
    }
    try {
      // Read each time: more rows can be loaded while this waits.
      const wanted = () => Math.max(PAGE, keep ? Math.max(threads.value.length, least) : 0)
      const missing = (id: number) => !found.has(id) && !(unreadOnly.value && stays(id))
      const found = new Map<number, ThreadSummary>()
      let next: string | null = null
      // New mail pushes the last rows down, so a selected one can be a page further.
      let further = 1
      do {
        const limit = Math.min(MAX_PAGE, Math.max(PAGE, wanted() - found.size))
        const page = await useBackend().threads(query(next, limit))
        if (run !== listRun) return
        for (const t of page.items) found.set(t.id, t)
        next = page.nextCursor
      } while (
        next &&
        (found.size < wanted() || ([...checked.value].some(missing) && further-- > 0))
      )
      const items = keep ? withRead([...found.values()]) : [...found.values()]
      const shown = new Set(items.map((t) => t.id))
      threads.value = items
      listError.value = null
      cursor.value = next
      checked.value = new Set([...checked.value].filter((id) => shown.has(id)))
      least = 0
    } catch (error) {
      if (run === listRun)
        listError.value = (error as { message?: string }).message ?? 'The list could not be loaded.'
    } finally {
      if (run === listRun) loading.value = false
    }
  }

  /** Loads a list that failed again. What is selected in it stays, however far down. */
  function retry() {
    loading.value = true
    return loadThreads(true)
  }

  async function loadMore() {
    if (!cursor.value || loading.value) return
    const run = listRun
    const from = cursor.value
    loading.value = true
    try {
      const page = await useBackend().threads(query(from))
      // After a refresh the list ends elsewhere, and this page would leave a gap.
      if (run !== listRun || cursor.value !== from) return
      const known = new Set(threads.value.map((t) => t.id))
      threads.value = [...threads.value, ...page.items.filter((t) => !known.has(t.id))]
      cursor.value = page.nextCursor
    } catch (error) {
      ui.reportError(error)
    } finally {
      if (run === listRun) loading.value = false
    }
  }

  async function refresh() {
    try {
      await Promise.all([loadThreads(true), loadCounts(), recheckForGood()])
      if (openId.value !== null) await loadDetail(openId.value)
    } catch (error) {
      ui.reportError(error)
    }
  }

  /** The least time between two reloads that the backend asks for. */
  const BETWEEN_RELOADS = 250
  let reloading = false
  let stale = false

  /**
   * Mail changed underneath. A sync says so once for every batch it stores, so
   * the first is answered at once and those that follow are answered together.
   */
  async function changed() {
    stale = true
    if (reloading) return
    reloading = true
    while (stale) {
      stale = false
      await refresh()
      await new Promise((done) => setTimeout(done, BETWEEN_RELOADS))
    }
    reloading = false
  }

  function go(to: Place, options: { category?: string | null; account?: string | null } = {}) {
    place.value = to
    categoryId.value = options.category ?? null
    if (options.account !== undefined) accountId.value = options.account
    search.value = ''
    close()
    checked.value = new Set()
    opened.clear()
    ui.screen = 'mail'
    void loadThreads()
    void loadCounts().catch(ui.reportError)
  }

  function filter(patch: { category?: string | null; unread?: boolean; search?: string }) {
    if (patch.category !== undefined) categoryId.value = patch.category
    if (patch.unread !== undefined) unreadOnly.value = patch.unread
    if (patch.search !== undefined) search.value = patch.search
    checked.value = new Set()
    opened.clear()
    void loadThreads()
  }

  async function loadDetail(id: number) {
    const run = ++detailRun
    detailError.value = null
    try {
      const next = await useBackend().thread(id)
      if (run !== detailRun || openId.value !== id) return
      detail.value = next
      // The list does not return a row that is only kept in place.
      if (unreadOnly.value)
        threads.value = threads.value.map((t) => (t.id === id ? next.summary : t))
    } catch (error) {
      if (run !== detailRun) return
      detail.value = null
      detailError.value =
        (error as { message?: string }).message ?? 'This conversation could not be opened.'
    }
  }

  async function open(id: number) {
    if (openId.value !== id) detail.value = null
    taken = null
    openId.value = id
    await loadDetail(id)
    const summary = threads.value.find((t) => t.id === id)
    if (!summary?.unread || openId.value !== id) return
    if (unreadOnly.value) opened.add(id)
    await apply({ type: 'markRead' }, { ids: [id], quiet: true })
  }

  function close() {
    if (unreadOnly.value)
      threads.value = threads.value.filter(
        (t) => t.unread || (opened.has(t.id) && checked.value.has(t.id)),
      )
    openId.value = null
    detail.value = null
    detailError.value = null
    detailRun++
  }

  function step(by: 1 | -1) {
    if (!threads.value.length) return
    const at = openIndex.value
    const next = at < 0 ? 0 : Math.min(threads.value.length - 1, Math.max(0, at + by))
    const thread = threads.value[next]
    if (thread && thread.id !== openId.value) void open(thread.id)
    if (next > threads.value.length - 8) void loadMore()
  }

  function toggle(id: number) {
    const next = new Set(checked.value)
    if (!next.delete(id)) next.add(id)
    checked.value = next
    lastToggled.value = start = id
  }

  /** Selects these too. A range goes on from the last of them. */
  function check(ids: number[]) {
    checked.value = new Set([...checked.value, ...ids])
    lastToggled.value = start = ids.at(-1) ?? start
  }

  /**
   * Selects every row from the start to this one. Without a start it goes from
   * the open row, or else from the one that had the focus.
   */
  function checkTo(id: number, focused: number | null) {
    const rows = threads.value.map((t) => t.id)
    const to = rows.indexOf(id)
    const from = [start, openId.value, focused]
      .map((row) => (row === null ? -1 : rows.indexOf(row)))
      .find((at) => at >= 0)
    if (from === undefined) return check([id])
    check([...rows.slice(Math.min(from, to), Math.max(from, to) + 1), id])
  }

  const checkAll = () =>
    void (checked.value = new Set([...checked.value, ...threads.value.map((t) => t.id)]))

  function toggleAll() {
    if (allChecked.value) checked.value = new Set()
    else checkAll()
  }

  function describe(action: ThreadAction, n: number): string {
    const what = n === 1 ? 'Conversation' : plural(n, 'conversation')
    const name =
      action.type === 'categorize' && action.categoryId
        ? categoryById.value.get(action.categoryId)?.name
        : null
    const text: Record<ThreadAction['type'], string> = {
      markRead: 'marked as read',
      markUnread: 'marked as unread',
      favourite: 'added to Favourites',
      unfavourite: 'removed from Favourites',
      archive: 'archived',
      delete: 'moved to Trash',
      deleteForever: 'deleted for good',
      junk: 'moved to Junk',
      moveToInbox: 'moved to Inbox',
      snooze: 'snoozed',
      unsnooze: 'back in Inbox',
      categorize: name ? `sorted into ${name}` : 'removed from its category',
    }
    return `${what} ${text[action.type]}`
  }

  async function apply(
    action: ThreadAction,
    /** `answered` hears whether it worked, before the lists are loaded again. */
    options: { ids?: number[]; quiet?: boolean; answered?: (done: boolean) => void } = {},
  ) {
    const ids = options.ids ?? targets.value
    if (!ids.length) return
    // Settled before anything waits: a refresh can change all of it meanwhile.
    const reading = openId.value
    const selecting = checked.value.size > 0
    const rows = threads.value
    // Mail can be open without a row, such as when it was read in a search for unread mail.
    const hadRow = openIndex.value >= 0
    const following = rows.slice(openIndex.value + 1)
    const before = {
      list: list(),
      rows: rows.length,
      ticked: ids.filter((id) => checked.value.has(id)),
    }
    try {
      const { changed, undoToken } = await useBackend().apply(ids, action)
      options.answered?.(true)
      const left = await leftList(before.list, changed, action)
      left.forEach((id) => opened.delete(id))
      // Marked as read on purpose, it no longer keeps its place.
      if (action.type === 'markRead' && !options.quiet && changed.length)
        ids.forEach((id) => opened.delete(id))
      // Without a row it took none away, so it stays open for as long as it exists.
      const lost =
        reading !== null &&
        left.has(reading) &&
        openId.value === reading &&
        (hadRow || action.type === 'deleteForever')
      if (lost) taken = reading
      // After a mark, the refresh takes away what is no longer in the list.
      if (left.size && !MARKS.has(action.type)) {
        const remains = (t: ThreadSummary) => !left.has(t.id)
        const here = isShowing(before.list)
        if (here) threads.value = threads.value.filter(remains)
        checked.value = new Set([...checked.value].filter((id) => !left.has(id)))
        // Move on to the next conversation, as people clearing an inbox expect.
        // While selecting they are not reading, so nothing is opened for them.
        const next = following.find(remains) ?? rows.findLast(remains)
        if (lost && hadRow && here && next && !selecting) void open(next.id)
        else if (lost) close()
      }
      if (!options.quiet) {
        const run = undoToken ? () => undo(undoToken, before) : null
        if (run) ui.offerUndo(run)
        ui.toast(changed.length ? describe(action, changed.length) : 'Nothing changed', {
          action: run ? { label: 'Undo', run, undoes: true } : undefined,
        })
      }
      await refresh()
    } catch (error) {
      options.answered?.(false)
      ui.reportError(error)
      await refresh()
    }
  }

  /** Which of the conversations that an action changed are no longer in this list. */
  async function leftList(from: ThreadList, changed: number[], { type }: ThreadAction) {
    // Read or unread, a row keeps its place at first. See `withRead`.
    if (!changed.length || type === 'markRead' || type === 'markUnread') return new Set<number>()
    try {
      // For the same reason only the place counts, not that it has been read.
      const there = await useBackend().listed({ ...from, unreadOnly: false }, changed)
      return new Set(changed.filter((id) => !there.includes(id)))
    } catch (error) {
      // The action itself worked, so its Undo is still offered. The refresh shows the rest.
      ui.reportError(error)
      return new Set<number>()
    }
  }

  /** Opens the dialog that asks before anything is deleted for good. */
  function askForGood(ids = targets.value) {
    forGood.value = [...ids]
  }

  async function deleteForGood() {
    if (deletingForGood.value || !forGood.value.length) return
    deletingForGood.value = true
    const answered = (done: boolean) => {
      // Only the first answer is about the deletion.
      if (!deletingForGood.value) return
      deletingForGood.value = false
      if (done) forGood.value = []
    }
    await apply({ type: 'deleteForever' }, { ids: forGood.value, answered })
  }

  /**
   * Stops asking about mail that has moved out of Trash or Junk meanwhile. What
   * is shown cannot tell: a filter also hides mail that is still there.
   */
  async function recheckForGood() {
    const asked = forGood.value
    if (!asked.length || deletingForGood.value) return
    const all = { accountId: null, categoryId: null, search: null, unreadOnly: false }
    const there = new Set(await useBackend().listed({ ...list(), ...all }, asked))
    const gone = asked.filter((id) => !there.has(id))
    // The dialog can have been answered while this waited.
    if (deletingForGood.value || !forGood.value.some((id) => gone.includes(id))) return
    forGood.value = forGood.value.filter((id) => !gone.includes(id))
    if (!forGood.value.length)
      ui.toast(`That mail is no longer in ${place.value === 'junk' ? 'Junk' : 'Trash'}`)
  }

  /** Selected mail that the action took out of the list comes back selected. */
  async function undo(token: string, before: { list: ThreadList; rows: number; ticked: number[] }) {
    const rows = new Set(threads.value.map((t) => t.id))
    // Not what the person has let go since.
    const back = before.ticked.filter((id) => checked.value.has(id) || !rows.has(id))
    try {
      await useBackend().undo(token)
      taken = null
      const same = [...checked.value].every((id) => before.ticked.includes(id))
      if (same && back.length && isShowing(before.list)) {
        checked.value = new Set([...checked.value, ...back])
        least = before.rows
      }
      ui.toast('Undone', { ms: 2500 })
      await refresh()
    } catch (error) {
      ui.reportError(error)
    }
  }

  async function syncNow() {
    try {
      await useBackend().syncNow(accountId.value)
    } catch (error) {
      ui.reportError(error)
    }
  }

  const setSync = (state: SyncState) => {
    sync.value = { ...sync.value, [state.accountId]: state }
  }

  return {
    accounts,
    categories,
    counts,
    sync,
    syncStates,
    syncProblem,
    place,
    accountId,
    categoryId,
    search,
    unreadOnly,
    threads,
    cursor,
    loading,
    listError,
    openId,
    detail,
    detailError,
    checked,
    lastToggled,
    forGood,
    deletingForGood,
    categoryById,
    openIndex,
    targets,
    allChecked,
    listPlace,
    isConnected,
    loadBasics,
    loadCounts,
    loadThreads,
    loadMore,
    retry,
    refresh,
    changed,
    go,
    filter,
    open,
    close,
    step,
    toggle,
    check,
    checkTo,
    checkAll,
    toggleAll,
    apply,
    askForGood,
    deleteForGood,
    syncNow,
    setSync,
  }
})
