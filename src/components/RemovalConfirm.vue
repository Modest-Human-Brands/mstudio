<script setup lang="ts">
/** Asks before anything is removed, and says exactly what would happen. */
import { computed, onMounted, useTemplateRef } from 'vue'
import { onKeyStroke } from '@vueuse/core'

import type { Preview } from '@/library/removal'
import { formatAmount, formatBytes } from '@/library/format'
import ActionButton from './ActionButton.vue'

const props = defineProps<{ preview: Preview }>()
const emit = defineEmits<{ cancel: []; confirm: [] }>()

const list = new Intl.ListFormat('en-US')
const on = (places: string[]) => list.format(places)

const title = computed(() => {
  const { copies, recycle } = props.preview
  if (!copies) return 'Nothing can be moved to the Recycle Bin'
  const extra = formatAmount(copies, 'extra copy', 'extra copies')
  return `Move ${extra} (${formatBytes(recycle.bytes)}) to the Recycle Bin?`
})

const rows = computed(() => {
  const { groups, recycle, network, held, kept } = props.preview
  const found: { label: string; value: string; warning?: boolean }[] = [
    { label: 'Groups changed', value: formatAmount(groups, 'group') },
  ]
  if (recycle.files) {
    found.push({
      label: 'To the Recycle Bin, if the drive has one',
      value: `${formatAmount(recycle.files, 'file')} on ${on(recycle.places)}`,
    })
  }
  if (network.files) {
    found.push({
      label: 'Stay: a network has no Recycle Bin',
      value: `${formatAmount(network.files, 'file')} on ${on(network.places)}`,
      warning: true,
    })
  }
  if (held) {
    found.push({
      label: 'Stay: offline or uncertain',
      value: formatAmount(held, 'copy', 'copies'),
      warning: true,
    })
  }
  found.push({
    label: 'Ticked copies kept',
    value: `${formatAmount(kept, 'copy', 'copies')} stay in place`,
  })
  return found
})

// Cancel has the focus, so Enter does not remove anything by habit.
const root = useTemplateRef('root')
onMounted(() => root.value?.focus())
onKeyStroke('Escape', () => emit('cancel'))
</script>

<template>
  <div class="fixed inset-0 z-10 flex items-center justify-center bg-black/60 p-6">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      aria-label="Confirm removal"
      tabindex="-1"
      class="flex max-h-full w-135 flex-col gap-3 overflow-y-auto rounded-xl border border-line bg-raised p-6 outline-none *:shrink-0"
    >
      <h2 class="text-xl/7 font-medium text-title">{{ title }}</h2>
      <p>
        In every group at least one ticked copy stays. Just before a copy goes, MStudio checks that
        a ticked copy is still there and that the start and end of both still match.
      </p>

      <dl class="flex flex-col gap-2 rounded-lg bg-field p-3">
        <div
          v-for="row in rows"
          :key="row.label"
          class="flex gap-3"
          :class="{ 'text-warning': row.warning }"
        >
          <dt class="grow" :class="{ 'text-muted': !row.warning }">{{ row.label }}</dt>
          <dd class="text-right font-medium" :class="{ 'text-title': !row.warning }">
            {{ row.value }}
          </dd>
        </div>
      </dl>

      <p class="text-xs text-muted">
        The Recycle Bin frees no space until you empty it. A file Windows can’t put there stays.
        MStudio never deletes permanently. You can pause or stop at any time.
      </p>

      <div class="flex justify-end gap-2 pt-1">
        <ActionButton icon="close" kind="ghost" @click="emit('cancel')">Cancel</ActionButton>
        <ActionButton
          icon="trash"
          kind="danger"
          :disabled="!preview.copies"
          @click="emit('confirm')"
        >
          Move to Recycle Bin
        </ActionButton>
      </div>
    </div>
  </div>
</template>