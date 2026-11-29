<script setup lang="ts">
/** Asks before the window closes on a running removal. */
import { onMounted, useTemplateRef } from 'vue'
import { onKeyStroke } from '@vueuse/core'

import { useRemovalStore } from '@/stores/removal'
import ActionButton from './ActionButton.vue'

const removal = useRemovalStore()

// Neither button has the focus, so Enter does not choose by habit.
const root = useTemplateRef('root')
onMounted(() => root.value?.focus())
onKeyStroke('Escape', () => !removal.quitting && removal.keepRemoving())
</script>

<template>
  <div class="fixed inset-0 z-20 flex items-center justify-center bg-black/60 p-6">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      aria-labelledby="close-during-removal"
      tabindex="-1"
      class="flex w-135 flex-col gap-3 rounded-xl border border-line bg-raised p-6 outline-none"
    >
      <h2 id="close-during-removal" class="text-xl/7 font-medium text-title">
        A removal is running
      </h2>
      <p v-if="removal.quitting" role="status">Finishing the copy, then closing…</p>
      <p v-else>
        If you close now, MStudio finishes the copy it is on, then closes. Next time, Duplicates
        asks whether to resume. Nothing else is removed until you do.
      </p>
      <div class="flex justify-end gap-2 pt-1">
        <ActionButton
          icon="close"
          kind="ghost"
          :disabled="removal.quitting"
          @click="removal.quit()"
        >
          Finish copy and close
        </ActionButton>
        <ActionButton
          icon="play"
          kind="primary"
          :disabled="removal.quitting"
          @click="removal.keepRemoving()"
        >
          Keep removing
        </ActionButton>
      </div>
    </div>
  </div>
</template>