<script setup lang="ts">
/** Keeps or sends one source's copy in every group that has it, after showing the effect. */
import { computed, onMounted, ref, useTemplateRef } from 'vue'
import { onKeyStroke } from '@vueuse/core'

import type { Flow, Group } from '@/library/migration'
import { formatAmount, formatBytes } from '@/library/format'
import { preferSource, sendFrom } from '@/library/keep'
import { useSourceLabels } from '@/composables/useSourceLabels'
import { useSourceRows } from '@/composables/useSourceRows'
import ActionButton from './ActionButton.vue'

const props = defineProps<{ flow: Flow; groups: Group[] }>()
const emit = defineEmits<{ close: []; apply: [source: number] }>()

const { rows, used } = useSourceRows(props.flow)
const { place, ranked } = useSourceLabels(props.flow)
const sending = props.flow === 'migration'

/** What applying one source would change. Sending frees nothing more or less. */
function effectOf(source: number) {
  if (sending) return { ...sendFrom(props.groups, source), freed: null }
  return preferSource(props.groups, source)
}
const title = sending ? 'Send one source’s copies' : 'Keep one source’s copies'

const choices = computed(() =>
  rows.value.filter(used).map(({ source }) => {
    const { having } = effectOf(source.id)
    const note = !source.online
      ? 'Offline · can’t be chosen'
      : having
        ? `in ${formatAmount(having, 'group')}`
        : 'in no group'
    return { id: source.id, name: ranked(source.id), note, open: source.online && having > 0 }
  }),
)

const picked = ref<number | null>(null)
const chosen = computed(
  () =>
    choices.value.find((choice) => choice.open && choice.id === picked.value) ??
    choices.value.find((choice) => choice.open),
)
const effect = computed(() => chosen.value && effectOf(chosen.value.id))

const root = useTemplateRef('root')
onMounted(() => root.value?.focus())
onKeyStroke('Escape', () => emit('close'))
</script>

<template>
  <div class="fixed inset-0 z-10 flex items-center justify-center bg-black/60 p-6">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      :aria-label="title"
      tabindex="-1"
      class="flex max-h-full w-135 flex-col gap-3 overflow-y-auto rounded-xl border border-line bg-raised p-6 outline-none *:shrink-0"
    >
      <h2 class="text-xl/7 font-medium text-title">{{ title }}</h2>
      <p v-if="sending">
        Where the chosen source has a copy, that copy is sent and the others are not. Nothing is
        moved yet.
      </p>
      <p v-else>
        Where the chosen source has a copy, that copy is kept and the others are unticked. Nothing
        is removed yet.
      </p>

      <fieldset class="flex flex-col gap-1">
        <legend class="sr-only">Source to {{ sending ? 'send from' : 'keep' }}</legend>
        <label
          v-for="choice in choices"
          :key="choice.id"
          class="flex cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2 has-checked:bg-field has-disabled:cursor-default has-disabled:opacity-40"
        >
          <input
            type="radio"
            name="keep-source"
            class="size-4 shrink-0 accent-accent"
            :value="choice.id"
            :checked="choice.id === chosen?.id"
            :disabled="!choice.open"
            @change="picked = choice.id"
          />
          <span class="min-w-0 grow truncate font-medium text-title">{{ choice.name }}</span>
          <span class="shrink-0 text-muted">{{ choice.note }}</span>
        </label>
      </fieldset>

      <template v-if="chosen && effect">
        <dl class="flex flex-col gap-2 rounded-lg bg-field p-3">
          <div class="flex gap-3">
            <dt class="grow text-muted">
              {{
                sending ? 'Groups where the sent copy changes' : 'Groups where your ticks change'
              }}
            </dt>
            <dd class="font-medium text-title">
              {{ formatAmount(effect.changes.length, 'group') }}
            </dd>
          </div>
          <div class="flex gap-3">
            <dt class="min-w-0 grow truncate text-muted">No copy on {{ place(chosen.id) }}</dt>
            <dd class="shrink-0 font-medium text-title">
              {{ formatAmount(effect.without, 'group') }} unchanged
            </dd>
          </div>
          <div v-if="effect.freed !== null" class="flex gap-3">
            <dt class="grow text-muted">Can be freed afterwards</dt>
            <dd class="font-medium text-title">{{ formatBytes(effect.freed) }}</dd>
          </div>
        </dl>
        <p class="text-xs text-muted">
          <template v-if="sending">
            Your own choices in those groups are replaced; Keep original ticks stay.
          </template>
          <template v-else>Your own ticks in those groups are replaced.</template>
          Groups hidden by search or filters are included. Where {{ place(chosen.id) }} has several
          copies, the {{ sending ? 'send' : 'keep' }} rule picks one. You can undo this.
        </p>
      </template>
      <p v-else class="text-warning">No source that is online has a copy in these groups.</p>

      <div class="flex justify-end gap-2 pt-1">
        <ActionButton icon="close" kind="ghost" @click="emit('close')">Cancel</ActionButton>
        <ActionButton
          icon="check"
          kind="primary"
          :disabled="!effect?.changes.length"
          @click="chosen && emit('apply', chosen.id)"
        >
          {{
            effect && !effect.changes.length
              ? sending
                ? 'Nothing would change'
                : 'No ticks would change'
              : `Apply to ${formatAmount(effect?.changes.length ?? 0, 'group')}`
          }}
        </ActionButton>
      </div>
    </div>
  </div>
</template>