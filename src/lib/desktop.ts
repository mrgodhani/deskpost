import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Backend } from './api'

/** Calls the Rust commands in src-tauri/src/commands.rs. */
export const desktopBackend: Backend = {
  sample: false,
  openMail: () => invoke('mail_open'),
  startOver: () => invoke('mail_start_over'),
  accounts: () => invoke('accounts_list'),
  presets: () => invoke('account_presets'),
  accountPresetFor: (email, provider) => invoke('account_preset_for', { email, provider }),
  testAccount: (input) => invoke('account_test', { input }),
  addAccount: (input) => invoke('account_add', { input }),
  updateAccount: (id, patch) => invoke('account_update', { id, patch }),
  removeAccount: (id) => invoke('account_remove', { id }),
  syncNow: (accountId) => invoke('sync_now', { accountId }),
  syncStates: () => invoke('sync_states'),

  counts: (accountId) => invoke('counts', { accountId }),
  threads: (query) => invoke('threads_list', { query }),
  thread: (id) => invoke('thread_get', { id }),
  messageFrame: (id, allowRemote) => invoke('message_frame', { id, allowRemote }),
  saveAttachment: (id) => invoke('attachment_save', { id }),
  apply: (ids, action) => invoke('threads_apply', { ids, action }),
  undo: (token) => invoke('undo', { token }),
  unsubscribe: (messageId) => invoke('unsubscribe', { messageId }),

  categories: () => invoke('categories_list'),
  saveCategory: (category) => invoke('category_save', { category }),
  deleteCategory: (id) => invoke('category_delete', { id }),
  rules: () => invoke('rules_list'),
  saveRule: (rule) => invoke('rule_save', { rule }),
  deleteRule: (id) => invoke('rule_delete', { id }),
  resort: () => invoke('resort'),

  // Only the id goes: Rust answers for the message as it is stored.
  reply: ({ id: messageId }, kind, body) => invoke('reply_start', { messageId, kind, body }),
  drafts: () => invoke('drafts_list'),
  saveDraft: (draft) => invoke('draft_save', { draft }),
  openDraft: (id) => invoke('draft_open', { id }),
  deleteDraft: (id) => invoke('draft_delete', { id }),
  send: (draft, sendAt) => invoke('draft_send', { draft, sendAt }),
  outbox: () => invoke('outbox_list'),
  cancelSend: (id) => invoke('outbox_cancel', { id }),
  pickAttachments: () => invoke('attachments_pick'),
  contacts: (prefix) => invoke('contacts_search', { prefix }),

  aiProviders: () => invoke('ai_providers'),
  setAiKey: (provider, key) => invoke('ai_key_set', { provider, key }),
  clearAiKey: (provider) => invoke('ai_key_clear', { provider }),
  saveAiSettings: (settings) => invoke('ai_settings_save', { settings }),
  aiModels: (provider) => invoke('ai_models', { provider }),
  prepareAi: (ask) => invoke('ai_prepare', { ask }),
  runAi: (token) => invoke('ai_run', { token }),
  aiLog: (before) => invoke('ai_log', { before }),
  clearAiLog: () => invoke('ai_log_clear'),

  updateState: () => invoke('update_state'),
  checkForUpdate: () => invoke('update_check'),
  restartToUpdate: (saved) => invoke('update_restart', { saved }),
  cancelRestart: () => invoke('update_cancel'),
  openUpdatePage: () => invoke('update_page'),

  settings: () => invoke('settings_get'),
  saveSettings: (settings) => invoke('settings_save', { settings }),
  dataInfo: () => invoke('data_info'),
  eraseAll: () => invoke('data_erase'),
  openExternal: (url) => invoke('open_external', { url }),
  on: (event, handler) => listen(event, (e) => handler(e.payload as never)),
}
