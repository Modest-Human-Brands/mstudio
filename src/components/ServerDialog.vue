<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import { onKeyStroke } from '@vueuse/core'
import { Form, useForm } from 'notform'
import { z } from 'zod'

import * as api from '@/library/api'
import AppIcon from './AppIcon.vue'

/** `login` is given when a saved server needs the user to sign in again. */
const props = defineProps<{ login?: api.Login }>()
const emit = defineEmits<{
  close: []
  /** Shares chosen to be offered in the picker. */
  added: [paths: string[]]
}>()

const step = ref<'server' | 'sign-in' | 'shares'>(props.login ? 'sign-in' : 'server')
const found = shallowRef<api.Server[] | null>(null)
const nonBlank = z.string().refine((value) => value.trim() !== '')
const form = useForm({
  schema: z.object({ host: nonBlank, user: nonBlank, password: z.string() }),
  initialValues: { host: props.login?.host ?? '', user: props.login?.user ?? '', password: '' },
})
const host = computed(() => form.values.host)
const shares = shallowRef<string[]>([])
const ticked = ref(new Set<string>())
const busy = ref(false)
const error = ref<string | null>(null)

const titles = {
  server: 'Connect to a server',
  'sign-in': 'Sign in',
  shares: 'Choose shares',
}
const hint = computed(() => {
  if (step.value === 'server') return 'Samba and other SMB servers, such as a NAS or a Linux PC.'
  if (step.value === 'shares') return `Shared folders on ${host.value}.`
  if (props.login) return `${host.value} needs you to sign in again.`
  return `To ${host.value}. The password is kept in Windows Credential Manager.`
})

let search = 0
async function discover() {
  const request = ++search
  found.value = null
  try {
    const servers = await api.discoverServers()
    if (request === search) found.value = servers
  } catch (reason) {
    if (request !== search) return
    found.value = []
    error.value = String(reason)
  }
}

const root = useTemplateRef('root')

/** Puts the cursor in the step's first empty box. */
async function focus() {
  await nextTick()
  const boxes = [...(root.value?.querySelectorAll<HTMLInputElement>('input') ?? [])]
  const empty = boxes.find((box) => box.type !== 'checkbox' && !box.value)
  if (empty) empty.focus()
  else root.value?.focus()
}

function go(next: typeof step.value) {
  step.value = next
  error.value = null
  return focus()
}

async function choose(address: string) {
  form.values.host = address.trim()
  const checked = await form.validateField('host')
  if (!checked.issues) return go('sign-in')
}

async function run(work: () => Promise<void>) {
  busy.value = true
  error.value = null
  try {
    await work()
  } catch (reason) {
    error.value = String(reason)
  } finally {
    busy.value = false
  }
}

const signIn = () =>
  run(async () => {
    if ((await form.validateField('user')).issues) return
    const { user, password } = form.values
    const connected = await api.connectServer(host.value, user, password)
    form.values.password = ''
    // Signing in again only needs the password: its shares are already listed.
    if (props.login) return emit('close')
    form.values.host = connected.host
    shares.value = connected.shares
    ticked.value = new Set()
    await go('shares')
  })

const add = () =>
  run(async () => {
    const chosen = shares.value.filter((share) => ticked.value.has(share))
    emit('added', await api.addShares(host.value, chosen))
  })

function toggle(share: string) {
  if (!ticked.value.delete(share)) ticked.value.add(share)
}

onKeyStroke('Escape', () => {
  if (!busy.value) emit('close')
})

onMounted(() => {
  void focus()
  if (!props.login) return discover()
})

const button = 'cursor-pointer rounded-lg px-4 py-2 font-medium disabled:cursor-default'
const quiet = [button, 'text-muted hover:bg-field hover:text-title']
const primary = [button, 'bg-title text-canvas hover:bg-body disabled:opacity-40']
const field =
  'rounded-lg border border-line bg-field px-3 py-2 text-title outline-none focus-visible:border-accent'
const row =
  'flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-lg border border-transparent px-3 text-left hover:bg-field'
</script>

<template>
  <div class="fixed inset-0 z-30 flex items-center justify-center bg-black/60 p-6">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      :aria-label="titles[step]"
      tabindex="-1"
      class="flex max-h-full w-120 flex-col gap-4 rounded-2xl border border-line bg-raised p-6 outline-none"
    >
      <header class="flex flex-col gap-1">
        <h2 class="text-xl/7 font-medium text-title">{{ titles[step] }}</h2>
        <p class="break-words text-muted">{{ hint }}</p>
      </header>

      <template v-if="step === 'server'">
        <section class="flex min-h-0 flex-col gap-1">
          <header class="flex items-center justify-between text-xs text-muted">
            <h3>Found on your network</h3>
            <button
              v-if="found"
              type="button"
              class="cursor-pointer rounded px-1 hover:text-title"
              @click="discover"
            >
              Search again
            </button>
          </header>
          <p v-if="!found" role="status" class="py-1 text-xs text-muted">Searching…</p>
          <p v-else-if="!found.length" class="py-1 text-xs text-muted">
            No server announced itself. Type its address below.
          </p>
          <ul v-else class="flex min-h-0 flex-col gap-0.5 overflow-y-auto">
            <li v-for="server in found" :key="server.host">
              <button type="button" :class="[row, 'w-full']" @click="choose(server.host)">
                <AppIcon name="server" class="size-5 shrink-0 text-title" />
                <span class="flex min-w-0 flex-col">
                  <span class="truncate font-medium">{{ server.name }}</span>
                  <span class="truncate text-xs text-muted">
                    {{ server.host }}{{ server.address ? ` · ${server.address}` : '' }}
                  </span>
                </span>
              </button>
            </li>
          </ul>
        </section>
        <Form :form="form" class="flex flex-col gap-4" @submit.prevent="choose(form.values.host)">
          <label class="flex flex-col gap-1">
            <span class="text-xs text-muted">Or type its name or address</span>
            <input
              v-model="form.values.host"
              name="server"
              :class="field"
              placeholder="nas.local or 192.168.1.10"
              autocomplete="off"
              spellcheck="false"
            />
          </label>
          <footer class="flex justify-end gap-2">
            <button type="button" :class="quiet" @click="$emit('close')">Cancel</button>
            <button type="submit" :class="primary" :disabled="!host.trim()">Next</button>
          </footer>
        </Form>
      </template>

      <Form
        v-else-if="step === 'sign-in'"
        :form="form"
        class="flex flex-col gap-4"
        @submit.prevent="signIn"
      >
        <label class="flex flex-col gap-1">
          <span class="text-xs text-muted">User name</span>
          <input
            v-model="form.values.user"
            name="user"
            :class="field"
            autocomplete="off"
            spellcheck="false"
            :disabled="busy"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-xs text-muted">Password</span>
          <input
            v-model="form.values.password"
            name="password"
            type="password"
            :class="field"
            autocomplete="off"
            :disabled="busy"
          />
        </label>
        <p v-if="error" role="alert" class="rounded-lg border border-error px-4 py-2 break-words">
          {{ error }}
        </p>
        <footer class="flex justify-end gap-2">
          <button v-if="!login" type="button" :class="quiet" :disabled="busy" @click="go('server')">
            Back
          </button>
          <button type="button" :class="quiet" :disabled="busy" @click="$emit('close')">
            Cancel
          </button>
          <button type="submit" :class="primary" :disabled="busy || !form.values.user.trim()">
            {{ busy ? 'Signing in…' : 'Sign in' }}
          </button>
        </footer>
      </Form>

      <template v-else>
        <p v-if="!shares.length" class="text-muted">This account sees no shared folders.</p>
        <ul v-else class="flex min-h-0 flex-col gap-0.5 overflow-y-auto">
          <li v-for="share in shares" :key="share">
            <label
              :class="[row, ticked.has(share) && '!border-accent bg-accent/25']"
              class="has-focus-visible:outline-2 has-focus-visible:outline-accent"
            >
              <input
                type="checkbox"
                class="size-4 accent-accent"
                :checked="ticked.has(share)"
                @change="toggle(share)"
              />
              <AppIcon name="folder" class="size-5 shrink-0 text-title" />
              <span class="truncate font-medium">{{ share }}</span>
            </label>
          </li>
        </ul>
        <p v-if="error" role="alert" class="rounded-lg border border-error px-4 py-2 break-words">
          {{ error }}
        </p>
        <footer class="flex justify-end gap-2">
          <button type="button" :class="quiet" :disabled="busy" @click="go('sign-in')">Back</button>
          <button type="button" :class="quiet" :disabled="busy" @click="$emit('close')">
            Cancel
          </button>
          <button type="button" :class="primary" :disabled="busy || !ticked.size" @click="add">
            {{ busy ? 'Adding…' : 'Add' }}
          </button>
        </footer>
      </template>

      <p
        v-if="step === 'server' && error"
        role="alert"
        class="rounded-lg border border-error px-4 py-2 break-words"
      >
        {{ error }}
      </p>
    </div>
  </div>
</template>