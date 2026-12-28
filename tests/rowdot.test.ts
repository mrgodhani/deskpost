import { build, type Rolldown } from 'vite'
import { beforeAll, describe, expect, it, onTestFinished } from 'vitest'
import { useMail } from '@/stores/mail'
import { control, settle, start } from './helpers'

/** The real styles, because only they decide what is visible here. */
let css = ''
beforeAll(async () => {
  const made = await build({
    logLevel: 'silent',
    build: { write: false, rollupOptions: { input: 'src/styles.css' } },
  })
  const { output } = (Array.isArray(made) ? made[0]! : made) as Rolldown.RolldownOutput
  const sheet = output.find((file) => file.fileName.endsWith('.css'))
  if (sheet?.type !== 'asset') throw new Error('The build made no styles')
  css = String(sheet.source)
}, 60_000)

/** The first conversation, with the pointer elsewhere. */
async function firstRow() {
  const style = document.createElement('style')
  style.textContent = css
  document.head.append(style)
  onTestFinished(() => style.remove())
  await start()
  const checkbox = control(/^Select (?!all)/).element as HTMLElement
  const row = checkbox.closest('[data-row]')!
  const shown = (el: Element) => getComputedStyle(el).opacity === '1'
  return {
    checkbox,
    open: row.querySelector<HTMLElement>('button:not([role=checkbox])')!,
    visible: () => ({ dot: shown(row.querySelector('.dot')!), checkbox: shown(checkbox) }),
  }
}

describe('the category dot of a row', () => {
  it('is there at rest', async () => {
    const { visible } = await firstRow()
    expect(visible()).toEqual({ dot: true, checkbox: false })
  })
  it('stays when the row has the focus', async () => {
    const { open, visible } = await firstRow()
    open.focus()
    expect(document.activeElement).toBe(open)
    expect(visible()).toEqual({ dot: true, checkbox: false })
  })
  it('gives way to the checkbox when that has keyboard focus', async () => {
    const { checkbox, visible } = await firstRow()
    checkbox.focus()
    expect(visible()).toEqual({ dot: false, checkbox: true })
  })
  it('gives way to the checkbox while selecting', async () => {
    const { visible } = await firstRow()
    const mail = useMail()
    mail.toggle(mail.threads[1]!.id)
    await settle()
    expect(visible()).toEqual({ dot: false, checkbox: true })
  })
})
