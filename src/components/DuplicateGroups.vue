<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useVirtualList } from '@vueuse/core'

import type { Copy, Flow, Group } from '@/library/migration'
import { formatBytes, formatCount, formatDate, sourceName } from '@/library/format'
import { thumbnailKey } from '@/library/thumbnailQueue'
import { useLibraryStore } from '@/stores/library'
import { useCheckStore } from '@/stores/migration'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ groups: Group[]; flow: Flow }>()
const removing = computed(() => props.flow === 'duplicates')

const library = useLibraryStore()
const store = useCheckStore(props.flow)

const ROW = 56
const { list, containerProps, wrapperProps } = useVirtualList(
  computed(() => props.groups),
  { itemHeight: ROW, overscan: 8 },
)

/** A group's key changes once it is confirmed, so its copies are remembered. */
const picked = ref<string[]>([])
const selected = computed(
  () =>
    props.groups.find((group) => group.copies.some((copy) => picked.value.includes(copy.key))) ??
    props.groups[0],
)
const pick = (group: Group) => (picked.value = group.copies.map((copy) => copy.key))

/** One picture stands for the group, as all its copies are alike. */
const media = computed(() => {
  const ids = new Set(selected.value?.copies.map((copy) => copy.item))
  return library.media.find((item) => ids.has(item.id))
})
watch(
  () => media.value && thumbnailKey(media.value),
  () => media.value && library.wantThumbnails([media.value]),
  { immediate: true },
)
const thumbnail = computed(() => media.value && library.thumbnails.get(thumbnailKey(media.value)))

function place(copy: Copy) {
  if (copy.source === null) return 'Destination'
  const source = library.sources.find((item) => item.id === copy.source)
  return source ? sourceName(source) : 'Removed source'
}

function describe(group: Group) {
  const files = group.stream ? ` · ${formatCount(group.files)} files` : ''
  return `${group.copies.length} copies · ${formatBytes(group.size)} each${files}`
}

const checked = (event: Event) => (event.target as HTMLInputElement).checked
</script>

<template>
  <div class="flex min-h-0 gap-3">
    <div v-bind="containerProps" class="w-80 shrink-0 rounded-lg border border-line">
      <ul v-bind="wrapperProps">
        <li v-for="{ data: group } in list" :key="group.key" :style="{ height: `${ROW}px` }">
          <button
            type="button"
            class="flex size-full cursor-pointer flex-col justify-center gap-0.5 px-3 text-left hover:bg-field"
            :class="{ 'bg-field': group.key === selected?.key }"
            :aria-pressed="group.key === selected?.key"
            @click="pick(group)"
          >
            <span class="flex w-full items-center gap-2">
              <span class="min-w-0 grow truncate font-medium text-title">{{ group.name }}</span>
              <span
                class="shrink-0 text-xs"
                :class="group.confirmed ? 'text-success' : 'text-warning'"
              >
                {{ group.confirmed ? 'Confirmed' : 'Likely' }}
              </span>
            </span>
            <span class="flex w-full gap-2 text-xs text-muted">
              <span class="min-w-0 grow truncate">{{ describe(group) }}</span>
              <span v-if="group.saves" class="shrink-0">
                {{ removing ? 'extra' : 'saves' }} {{ formatBytes(group.saves) }}
              </span>
            </span>
          </button>
        </li>
      </ul>
    </div>

    <section v-if="selected" class="flex min-w-0 grow flex-col gap-3 overflow-y-auto">
      <div
        class="flex h-32 shrink-0 items-center justify-center rounded-lg border border-line bg-raised"
      >
        <img v-if="thumbnail" :src="thumbnail" alt="" class="size-full object-contain" />
        <AppIcon
          v-else
          :name="media?.kind === 'audio' ? 'audio' : selected.stream ? 'video' : 'photo'"
          class="size-8 text-muted"
        />
      </div>
      <p class="text-xs text-muted">
        <template v-if="removing">
          {{ selected.copies.length }} copies. Nothing is removed.
        </template>
        <template v-else-if="selected.inDestination">
          The destination already has this. Nothing needs to be sent.
        </template>
        <template v-else>One copy goes to the destination.</template>
        <template v-if="!selected.confirmed"> Only samples have been compared so far. </template>
      </p>

      <ul class="flex flex-col gap-2">
        <li
          v-for="copy in selected.copies"
          :key="copy.key"
          class="flex flex-col gap-1 rounded-lg border p-3"
          :class="copy.chosen || copy.source === null ? 'border-accent' : 'border-line'"
        >
          <div class="flex items-center gap-2">
            <span class="min-w-0 grow truncate font-medium text-title">{{ copy.name }}</span>
            <span class="shrink-0 text-xs text-muted">{{ place(copy) }}</span>
          </div>
          <p class="truncate text-xs text-muted" :title="copy.folder">{{ copy.folder }}</p>
          <p class="flex flex-wrap gap-x-3 text-xs text-muted">
            <span>{{ formatDate(copy.modified) }}</span>
            <span v-if="copy.suggested">{{ removing ? 'Suggested to keep' : 'Suggested' }}</span>
            <span v-if="!copy.online" class="text-warning">Offline · not rechecked</span>
          </p>
          <p v-for="address in copy.also" :key="address" class="text-xs break-all text-muted">
            The same file is also reached as {{ address }}
          </p>
          <p v-if="copy.doubtful" class="text-xs text-warning">
            This may be the same file as another copy, reached a second way. It would not be
            removed.
          </p>
          <div class="mt-1 flex items-center gap-4 text-xs">
            <label
              v-if="!removing && copy.source !== null && !selected.inDestination"
              class="flex cursor-pointer items-center gap-1.5"
            >
              <input
                type="radio"
                class="accent-accent"
                :name="`take-${selected.key}`"
                :checked="copy.chosen"
                @change="store.choose(copy.key)"
              />
              Send this copy
            </label>
            <label
              v-if="!removing && copy.source !== null"
              class="flex cursor-pointer items-center gap-1.5"
            >
              <input
                type="checkbox"
                class="accent-accent"
                :checked="copy.kept"
                @change="store.keep(copy.key, checked($event))"
              />
              Leave original in place
            </label>
            <button
              type="button"
              class="ml-auto cursor-pointer font-medium text-title enabled:hover:underline disabled:cursor-default disabled:opacity-40"
              :disabled="!copy.online"
              @click="store.reveal(copy.key)"
            >
              Show in folder
            </button>
          </div>
        </li>
      </ul>
    </section>
  </div>
</template>