import { relative } from './format'
import type { UpdateOffer, UpdateState } from './types'

const OFFERS: Record<UpdateOffer, (version: string) => string> = {
  package: (version) =>
    `Version ${version} is available. Download the package and install it as you did this one.`,
  location: (version) =>
    `Version ${version} is available, but Sortwren cannot replace itself where it is now. Move it to the Applications folder and open it there.`,
  // Names no version, as it may be there already.
  changed: () =>
    'Sortwren was replaced on this Mac while it was running. Quit it and open it again.',
  rights: (version) =>
    `Version ${version} is available, but your user account may not replace Sortwren. Ask an administrator of this Mac to install it.`,
  unsigned: (version) =>
    `Version ${version} is available. Download it and replace Sortwren yourself.`,
}

/** What is known about updates, in words. The same for each step of a download. */
export function updateText({ place, version, status }: UpdateState): string {
  if (place === 'microsoftStore') return 'The Microsoft Store keeps Sortwren up to date.'
  if (place === 'snapStore') return 'The Snap Store keeps Sortwren up to date.'
  switch (status.type) {
    case 'unchecked':
      return 'Not checked since Sortwren started.'
    case 'checking':
      return 'Checking for updates'
    case 'upToDate':
      return `Sortwren is up to date. Checked ${relative(status.checkedAt)}.`
    case 'downloading':
      return `Downloading version ${status.version}`
    case 'ready':
      return status.onQuit
        ? `Version ${status.version} is ready. It is installed when you restart Sortwren, or the next time you quit. Afterwards, an older version may not be able to open your mail.`
        : `Version ${status.version} is ready. It could not be installed before, so quitting does not install it. Use the button below.`
    case 'waiting':
      return 'Sortwren restarts when your message has left. You can undo sending until it goes out.'
    case 'installing':
      return 'Installing. Sortwren restarts by itself.'
    case 'available':
      return OFFERS[status.offer](status.version)
    case 'macTooOld':
      return `Version ${status.version} needs macOS ${status.needs} or later. You can go on using the version you have, but it gets no more fixes.`
    case 'noAnswer':
      return 'Sortwren could not get an answer from GitHub. Nothing has changed. Check your connection, then try again.'
    case 'notGenuine':
      return 'The download could not be confirmed as a genuine Sortwren update, so it was not installed. Your version has not changed. Try again later.'
    case 'notInstalled':
      return status.oldApp
        ? `Version ${status.version} could not be installed, and version ${version} could not be put back in its place. Your mail has not changed. Before you quit, move Sortwren back from this folder:`
        : `Version ${status.version} could not be installed. You still have version ${version}, and your mail has not changed.`
  }
}

/** The folder that the text about an app that could not be put back ends with. */
export const oldAppOf = ({ status }: UpdateState) =>
  status.type === 'notInstalled' ? status.oldApp : null
