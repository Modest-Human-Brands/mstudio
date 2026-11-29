<script setup lang="ts">
/**
 * One copy, with what sets it apart from the others. Duplicates ticks those to
 * keep; Migration picks the one to send and the originals to leave in place.
 */
import { computed } from 'vue'

import type { Fate, SendFate } from '@/library/keep'
import type { Copy, Flow } from '@/library/migration'
import { formatDate } from '@/library/format'
import AppIcon from './AppIcon.vue'

const props = defineProps<{
  flow: Flow
  copy: Copy
  place: string
  folder: { own: string; shared: string }
  fate: Fate | SendFate
  /** The only ticked copy cannot be unticked. */
  last: boolean
  confirmed: boolean
  /** The destination already has this, so no copy is sent. */
  inDestination: boolean
}>()
defineEmits<{ keep: [on: boolean]; send: []; original: [kept: boolean]; reveal: [] }>()

const TAGS: Record<Fate | SendFate, { label: string; tone: string }> = {
  keep: { label: 'KEEP', tone: 'text-success' },
  send: { label: 'SEND', tone: 'text-success' },
  there: { label: 'IN DESTINATION', tone: 'text-success' },
  remove: { label: 'REMOVE', tone: 'text-title' },
  stays: { label: 'STAYS', tone: 'text-warning' },
}

const REMOVAL_NOTES: Record<Copy['reach'], { text: string; tone: string }> = {
  local: { text: 'Goes to the Recycle Bin, if this drive has one', tone: 'text-body' },
  removable: {
    text: 'USB or SD card · deleted permanently if Windows can’t use a Recycle Bin',
    tone: 'text-warning',
  },
  network: { text: 'Deleted permanently · this share has no Recycle Bin', tone: 'text-warning' },
}

/** What a move would do with this copy. */
function outcome() {
  const { copy, fate, inDestination } = props
  if (fate === 'there') {
    return { text: 'Already at the destination, nothing is sent', tone: 'text-success' }
  }
  if (fate === 'send') {
    const text = copy.kept
      ? 'Copied to the destination, and stays here too'
      : 'Moves to the destination, removed here once verified'
    return { text, tone: 'text-success' }
  }
  if (fate === 'remove') {
    const text = inDestination
      ? 'The destination has it: removed here once that copy is verified'
      : 'Removed here after the destination copy is verified'
    return { text, tone: 'text-title' }
  }
  return fate === 'stays' && copy.kept ? { text: 'Stays where it is', tone: 'text-body' } : null
}

/** What removing would do with this copy in Duplicates. */
function removal() {
  if (props.fate !== 'remove') return null
  return REMOVAL_NOTES[props.copy.reach]
}

const notes = computed(() => {
  const { copy, confirmed, fate, flow } = props
  const found: { text: string; tone: string }[] = []
  if (copy.reason) found.push({ text: `Suggested: ${copy.reason}`, tone: 'text-success' })
  if (!copy.online) {
    found.push({ text: 'Offline · it can’t be checked now, so it stays', tone: 'text-warning' })
  } else if (copy.doubtful) {
    found.push({
      text: 'May be the same file as another copy, reached a second way · it stays',
      tone: 'text-warning',
    })
  } else if (fate === 'stays' && !confirmed) {
    found.push({ text: 'Not read completely yet, so it stays', tone: 'text-warning' })
  }
  const next = flow === 'migration' ? outcome() : removal()
  if (next) found.push(next)
  for (const address of copy.also) {
    found.push({ text: `The same file is also reached as ${address}`, tone: 'text-muted' })
  }
  return found
})

const checked = (event: Event) => (event.target as HTMLInputElement).checked
</script>

<template>
  <li
    class="flex flex-col gap-1 rounded-lg border px-3 py-2.5"
    :class="['keep', 'send', 'there'].includes(fate) ? 'border-success' : 'border-line'"
  >
    <div class="flex items-center gap-2">
      <label
        v-if="flow === 'duplicates'"
        class="flex min-w-0 grow cursor-pointer items-center gap-2 has-disabled:cursor-default"
      >
        <input
          type="checkbox"
          class="size-4 shrink-0 accent-accent"
          :checked="fate === 'keep'"
          :disabled="last"
          :title="last ? 'At least one copy is kept. Tick another first.' : undefined"
          :aria-label="`Keep ${copy.name} on ${place}`"
          @change="$emit('keep', checked($event))"
        />
        <span class="truncate font-medium text-title">{{ place }}</span>
      </label>
      <label
        v-else-if="copy.source !== null && !inDestination"
        class="flex min-w-0 grow cursor-pointer items-center gap-2"
      >
        <input
          type="radio"
          class="size-4 shrink-0 accent-accent"
          name="send-copy"
          :checked="copy.chosen"
          :aria-label="`Send ${copy.name} on ${place}`"
          @change="$emit('send')"
        />
        <span class="truncate font-medium text-title">{{ place }}</span>
      </label>
      <span v-else class="min-w-0 grow truncate font-medium text-title">{{ place }}</span>
      <span class="shrink-0 text-xs font-medium" :class="TAGS[fate].tone">
        {{ TAGS[fate].label }}
      </span>
    </div>
    <p class="font-medium break-all text-title select-text">{{ copy.name }}</p>
    <p class="text-xs break-all select-text" :title="copy.folder">
      {{ folder.own }}<span class="text-muted">{{ folder.shared }}</span>
    </p>
    <p class="flex flex-wrap items-center gap-x-1.5 text-xs text-muted">
      <span>{{ formatDate(copy.modified) }} ·</span>
      <button
        type="button"
        class="flex cursor-pointer items-center gap-1.5 font-medium text-title enabled:hover:underline disabled:cursor-default disabled:opacity-40"
        :disabled="!copy.online"
        @click="$emit('reveal')"
      >
        <AppIcon name="folder" class="size-3.5" />
        Show in folder
      </button>
    </p>
    <label
      v-if="flow === 'migration' && copy.source !== null"
      class="flex w-fit cursor-pointer items-center gap-1.5 text-xs"
    >
      <input
        type="checkbox"
        class="size-4 shrink-0 accent-accent"
        :checked="copy.kept"
        :aria-label="`Keep original ${copy.name} on ${place}`"
        @change="$emit('original', checked($event))"
      />
      Keep original
    </label>
    <p v-for="note in notes" :key="note.text" class="text-xs break-all" :class="note.tone">
      {{ note.text }}
    </p>
  </li>
</template>