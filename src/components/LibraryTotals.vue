<script setup lang="ts">
import { computed } from 'vue'

import { formatBytes, formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import AppIcon from './AppIcon.vue'

const library = useLibraryStore()

const TYPES = [
  { kind: 'photo', one: 'Photo', many: 'Photos' },
  { kind: 'audio', one: 'Audio', many: 'Audio' },
  { kind: 'video', one: 'Video', many: 'Videos' },
] as const

const types = computed(() =>
  TYPES.map((type) => ({ ...type, ...library.totals[type.kind] })).filter((type) => type.count),
)
</script>

<template>
  <div class="flex min-w-0 items-center gap-2 overflow-hidden whitespace-nowrap">
    <p class="flex items-baseline gap-1.5 pr-1">
      <span class="font-semibold text-title"
        >{{ formatCount(library.totals.all.count) }} Media</span
      >
      <span>{{ formatBytes(library.totals.all.size) }}</span>
    </p>
    <ul class="flex gap-2" aria-label="Media by type">
      <li
        v-for="type in types"
        :key="type.kind"
        class="flex h-6 items-center gap-1.5 rounded-md bg-raised px-2"
      >
        <AppIcon :name="type.kind" class="size-3.5 shrink-0 text-accent" />
        <span class="font-medium text-title">
          {{ formatCount(type.count) }} {{ type.count === 1 ? type.one : type.many }}
        </span>
        <span>{{ formatBytes(type.size) }}</span>
      </li>
    </ul>
  </div>
</template>