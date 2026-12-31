import {
  Archive,
  ArchiveRestore,
  Clock,
  Forward,
  Inbox,
  MailOpen,
  MailWarning,
  OctagonAlert,
  Reply,
  ReplyAll,
  Star,
  Tag,
  Trash2,
  Undo2,
} from '@lucide/vue'

/** One symbol for one thing to do with mail, wherever it is offered. */
export const ICONS = {
  reply: Reply,
  replyAll: ReplyAll,
  forward: Forward,
  archive: Archive,
  unarchive: ArchiveRestore,
  inbox: Inbox,
  delete: Trash2,
  junk: OctagonAlert,
  bringBack: Undo2,
  snooze: Clock,
  favourite: Star,
  read: MailOpen,
  unread: MailWarning,
  categorize: Tag,
}

export type IconName = keyof typeof ICONS
