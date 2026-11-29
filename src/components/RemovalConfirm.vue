<script setup lang="ts">
/** Asks before anything is removed, and says exactly what would happen. */
import { computed, onMounted, useTemplateRef } from 'vue'
import { onKeyStroke } from '@vueuse/core'

import type { Preview } from '@/library/removal'
import { formatAmount, formatBytes } from '@/library/format'
import { reachRows, type Row } from '@/library/reachRows'
import ActionButton from './ActionButton.vue'
import RowList from './RowList.vue'

const props = defineProps<{ preview: Preview }>()
const emit = defineEmits<{ cancel: []; confirm: [] }>()

/** True if anything could be deleted for good. */
const permanent = computed(() => props.preview.network.files + props.preview.removable.files > 0)

const title = computed(() => {
  const { copies, bytes } = props.preview
  if (!copies) return 'Nothing can be removed'
  const extra = `${formatAmount(copies, 'extra copy', 'extra copies')} (${formatBytes(bytes)})`
  return permanent.value ? `Remove ${extra}?` : `Move ${extra} to the Recycle Bin?`
})

const rows = computed(() => {
  const { groups, held, kept } = props.preview
  const found: Row[] = [
    { label: 'Groups changed', value: formatAmount(groups, 'group') },
    ...reachRows(props.preview),
  ]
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

      <RowList :rows="rows" />

      <p class="text-xs text-muted">
        <template v-if="preview.removable.files">
          A USB or SD card tries the Recycle Bin first.
        </template>
        <template v-if="permanent">Deleted files cannot be restored.</template>
        <template v-if="preview.recycle.files">
          On other drives, a file Windows can’t put in the Recycle Bin stays.
        </template>
        The Recycle Bin frees no space until you empty it. You can pause or stop at any time.
      </p>

      <div class="flex justify-end gap-2 pt-1">
        <ActionButton icon="close" kind="ghost" @click="emit('cancel')">Cancel</ActionButton>
        <ActionButton
          icon="trash"
          kind="danger"
          :disabled="!preview.copies"
          @click="emit('confirm')"
        >
          {{ permanent ? 'Remove copies' : 'Move to Recycle Bin' }}
        </ActionButton>
      </div>
    </div>
  </div>
</template>