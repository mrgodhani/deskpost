<script setup lang="ts">
import { useId } from 'vue'
import type { ServerConfig } from '@/lib/types'

const username = defineModel<string>('username', { required: true })
/** The fields change the servers in place. */
const servers = defineModel<Record<'imap' | 'smtp', ServerConfig>>('servers', { required: true })
const id = useId()
</script>

<template>
  <div class="space-y-4">
    <div>
      <label :for="id" class="mb-1 block font-medium">Username</label>
      <input
        :id="id"
        v-model="username"
        class="field"
        spellcheck="false"
        autocomplete="off"
        placeholder="Same as your email address"
      />
    </div>
    <fieldset
      v-for="kind in ['imap', 'smtp'] as const"
      :key="kind"
      class="grid grid-cols-[1fr_5rem_9rem] gap-2 max-sm:grid-cols-1"
    >
      <legend class="mb-1 font-medium">
        {{ kind === 'imap' ? 'Incoming mail (IMAP)' : 'Outgoing mail (SMTP)' }}
      </legend>
      <input
        v-model.trim="servers[kind].host"
        class="field"
        spellcheck="false"
        :aria-label="`${kind.toUpperCase()} server`"
        :placeholder="`${kind}.example.com`"
      />
      <input
        v-model.number="servers[kind].port"
        type="number"
        min="1"
        max="65535"
        class="field"
        :aria-label="`${kind.toUpperCase()} port`"
      />
      <select
        v-model="servers[kind].tls"
        class="field"
        :aria-label="`${kind.toUpperCase()} security`"
      >
        <option value="implicit">TLS</option>
        <option value="starttls">STARTTLS</option>
        <option value="loopback">Local bridge</option>
      </select>
    </fieldset>
  </div>
</template>
