<script setup lang="ts">
/** One source's path and what can be done with the source. */
import { computed, ref, watch } from 'vue'

import type { Source } from '@/library/api'
import { formatLatency, formatSpeed, formatWhen, KINDS, stateOf } from '@/library/connections'
import { formatBytes, formatCount, sourceName } from '@/library/format'
import { useConnectionsStore } from '@/stores/connections'
import { useLibraryStore } from '@/stores/library'
import { useRemovalStore } from '@/stores/removal'
import ActionButton from './ActionButton.vue'
import ServerDialog from './ServerDialog.vue'
import TaskProgress from './TaskProgress.vue'

const props = defineProps<{ source: Source }>()
const library = useLibraryStore()
const store = useConnectionsStore()
const removal = useRemovalStore()

const confirming = ref(false)
const signingIn = ref(false)
const retrying = ref(false)
watch(
  () => props.source.id,
  () => (confirming.value = false),
)

const state = computed(() => stateOf(props.source))
const connection = computed(() => store.connections.get(props.source.id))
const kind = computed(() => KINDS[connection.value?.kind ?? 'folder'])
const test = computed(() => connection.value?.test)
const testing = computed(() => store.testing === props.source.id)
const removing = computed(() => removal.view?.status === 'removing')
const scanning = computed(() => library.scanning.includes(props.source.id))
const size = computed(() =>
  library.media.reduce((sum, item) => sum + (item.source === props.source.id ? item.size : 0), 0),
)

const rows = computed(() => {
  const scanned = connection.value?.scannedAt
  const list: [string, string][] = [
    ['Files', formatCount(props.source.count)],
    ['Size', formatBytes(size.value)],
    [
      'Last scanned',
      scanned
        ? formatWhen(scanned, store.now)
        : props.source.scanned
          ? 'Not recorded'
          : 'Not finished',
    ],
    [
      'Last tested',
      testing.value ? 'Testing…' : test.value ? formatWhen(test.value.at, store.now) : 'Never',
    ],
  ]
  if (state.value === 'online' && !testing.value && !confirming.value) {
    list.unshift(['Status', scanning.value ? 'Scanning' : 'Online'])
  }
  return list
})

const advice = computed(() => {
  if (state.value === 'sign-in') {
    return ['The server needs you to sign in again.', 'Its files stay listed.']
  }
  if (connection.value?.kind === 'network') {
    return [
      'This share cannot be reached.',
      'Check the connection, then press Retry. Its files stay listed.',
    ]
  }
  if (connection.value?.kind === 'usb') {
    return ['This drive is not connected.', 'Plug it in, then press Retry. Its files stay listed.']
  }
  return [
    'This folder cannot be reached.',
    'Bring it back, then press Retry. Its files stay listed.',
  ]
})

const reading = computed(() => {
  const found = store.progress
  if (!testing.value) return null
  if (!found || found.id !== props.source.id) {
    return { label: 'Reaching the source', detail: 'estimating time left' }
  }
  return {
    label: `Reading a sample of ${found.file}`,
    detail: `${formatBytes(found.done)} of ${formatBytes(found.total)} · ${store.sourceLeft}`,
  }
})

async function retry() {
  retrying.value = true
  await library.checkSources()
  retrying.value = false
}

function signedIn() {
  signingIn.value = false
  return library.refresh()
}

async function remove() {
  confirming.value = false
  store.selected = null
  await library.removeSource(props.source.id)
}
</script>

<template>
  <aside
    class="flex w-100 shrink-0 flex-col gap-4 overflow-y-auto border-l border-line bg-raised p-5 max-[1100px]:w-80"
    :aria-label="sourceName(source)"
  >
    <h2 class="text-base font-medium break-words text-title">{{ sourceName(source) }}</h2>
    <p class="text-xs break-all text-muted">{{ source.path }} · {{ kind.name }}</p>

    <div class="rounded-xl border border-line px-3.5 py-3">
      <h3 class="mb-2.5 font-medium text-title">
        {{ state === 'online' ? 'Direct connection' : 'No connection' }}
      </h3>
      <p class="flex flex-wrap gap-x-6 px-2.5">
        <template v-if="state === 'online'">
          <span v-if="test">
            <span class="mr-2 text-xs text-muted">Latency</span>
            <span class="font-medium text-title">{{ formatLatency(test.latencyMs) }}</span>
          </span>
          <span>
            <span class="mr-2 text-xs text-muted">Speed</span>
            <span class="font-medium text-title">
              {{ testing ? 'Measuring…' : formatSpeed(test) }}
            </span>
          </span>
        </template>
        <span v-else>
          <span class="mr-2 text-xs text-muted">Status</span>
          <span class="font-medium text-title">
            {{ state === 'sign-in' ? 'Needs sign-in' : 'Offline' }}
          </span>
        </span>
      </p>
    </div>

    <TaskProgress
      v-if="reading"
      :label="reading.label"
      :fraction="store.read"
      :detail="reading.detail"
    />
    <div v-if="state !== 'online'" class="flex flex-col gap-2 text-xs text-muted">
      <p v-for="line in advice" :key="line">{{ line }}</p>
    </div>

    <h3 v-if="state === 'online' && !testing" class="text-xs font-medium text-muted">
      About this source
    </h3>
    <dl class="flex grow flex-col text-xs">
      <div v-for="[name, value] in rows" :key="name" class="flex justify-between gap-3 py-1.5">
        <dt class="text-muted">{{ name }}</dt>
        <dd class="text-right font-medium text-title">{{ value }}</dd>
      </div>
    </dl>

    <p v-if="removing" class="text-xs text-warning">
      Testing and removing wait until the removal ends.
    </p>

    <template v-if="confirming">
      <div class="flex flex-col gap-2 text-xs break-words text-muted" role="status">
        <p>Remove {{ sourceName(source) }} from the library?</p>
        <p>Your files stay where they are. Nothing is deleted.</p>
      </div>
      <div class="flex justify-end gap-2">
        <ActionButton icon="close" @click="confirming = false">Keep source</ActionButton>
        <ActionButton icon="trash" kind="primary" :disabled="removing" @click="remove">
          Remove
        </ActionButton>
      </div>
    </template>
    <template v-else>
      <div>
        <ActionButton
          icon="trash"
          kind="ghost"
          :disabled="removing || store.testing !== null"
          @click="confirming = true"
        >
          Remove from library
        </ActionButton>
      </div>
      <div class="flex flex-wrap justify-end gap-2">
        <ActionButton
          v-if="testing"
          icon="close"
          :disabled="store.cancelling"
          @click="store.cancel"
        >
          {{ store.cancelling ? 'Cancelling…' : 'Cancel test' }}
        </ActionButton>
        <template v-else-if="state === 'online'">
          <ActionButton icon="sync" :disabled="scanning" @click="library.rescan(source.id)">
            Rescan
          </ActionButton>
          <ActionButton
            icon="signal"
            kind="primary"
            :disabled="removing || store.testing !== null"
            @click="store.test([source.id])"
          >
            Test path
          </ActionButton>
        </template>
        <ActionButton v-else-if="source.signIn" icon="key" kind="primary" @click="signingIn = true">
          Sign in
        </ActionButton>
        <ActionButton v-else icon="sync" kind="primary" :disabled="retrying" @click="retry">
          {{ retrying ? 'Checking…' : 'Retry' }}
        </ActionButton>
      </div>
    </template>

    <ServerDialog v-if="signingIn && source.signIn" :login="source.signIn" @close="signedIn" />
  </aside>
</template>