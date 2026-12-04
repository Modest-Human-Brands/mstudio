<script setup lang="ts">
/** Search, type filter and sort above the grid, as in the Figma "Library" screens. */
import { computed, ref, useTemplateRef } from 'vue'
import { onClickOutside, onKeyStroke } from '@vueuse/core'

import { CATEGORIES, SORTS, TYPE_FILTERS, type SortBy } from '@/library/view'
import { useLibraryStore } from '@/stores/library'
import ActionButton from './ActionButton.vue'
import AppIcon from './AppIcon.vue'

const library = useLibraryStore()

const search = useTemplateRef<HTMLInputElement>('search')
const prompt = computed(() =>
  library.category ? `Search ${CATEGORIES[library.category].items}` : 'Search media',
)
onKeyStroke(['f', 'F'], (event) => {
  // The viewer covers the toolbar.
  if (!(event.ctrlKey || event.metaKey) || library.viewing) return
  event.preventDefault()
  search.value?.focus()
  search.value?.select()
})

const menu = useTemplateRef<HTMLElement>('menu')
const sorting = ref(false)
onClickOutside(menu, () => (sorting.value = false))
const sortName = computed(() => SORTS.find((sort) => sort.value === library.sortBy)!.short)

function sortBy(value: SortBy) {
  library.sortBy = value
  sorting.value = false
}
</script>

<template>
  <div class="flex h-14 shrink-0 items-center justify-between gap-3 px-4">
    <label
      class="flex h-9 max-w-90 min-w-0 grow items-center gap-2 rounded-lg border border-line bg-field px-3 focus-within:border-accent"
    >
      <AppIcon name="search" class="size-4 shrink-0 text-title" />
      <input
        ref="search"
        v-model="library.query"
        type="text"
        class="min-w-0 grow bg-transparent text-title outline-none placeholder:text-muted"
        :placeholder="prompt"
        aria-label="Search media"
        spellcheck="false"
        @keydown.esc.prevent="library.query = ''"
      />
      <kbd
        v-for="key in ['Ctrl', 'F']"
        :key="key"
        class="flex h-6 min-w-6 shrink-0 items-center justify-center rounded-md border border-line bg-field px-1.5 font-mono text-xs font-medium"
      >
        {{ key }}
      </kbd>
    </label>

    <div class="flex shrink-0 items-center gap-3">
      <!-- A category screen holds one type already. -->
      <div
        v-if="!library.category"
        role="group"
        aria-label="Type"
        class="flex gap-0.5 rounded-lg border border-line bg-field p-0.5"
      >
        <button
          v-for="type in TYPE_FILTERS"
          :key="type.value"
          type="button"
          class="h-7 cursor-pointer rounded-md px-3"
          :class="
            library.typeFilter === type.value
              ? 'bg-accent/35 font-medium text-title'
              : 'text-muted hover:text-title'
          "
          :aria-pressed="library.typeFilter === type.value"
          @click="library.typeFilter = type.value"
        >
          {{ type.label }}
        </button>
      </div>

      <div ref="menu" class="relative" @keydown.esc.prevent="sorting = false">
        <ActionButton
          icon="sort"
          aria-haspopup="menu"
          :aria-expanded="sorting"
          @click="sorting = !sorting"
        >
          Sort: {{ sortName }}
        </ActionButton>
        <div
          v-if="sorting"
          role="menu"
          aria-label="Sort by"
          class="absolute top-full right-0 z-10 mt-1 flex w-55 flex-col gap-0.5 rounded-xl border border-line bg-raised p-1 shadow-xl shadow-black/50"
        >
          <button
            v-for="sort in SORTS"
            :key="sort.value"
            type="button"
            role="menuitemradio"
            :aria-checked="library.sortBy === sort.value"
            class="flex cursor-pointer items-center gap-2 rounded-md p-2 text-left text-title hover:bg-field"
            :class="{ 'bg-field': library.sortBy === sort.value }"
            @click="sortBy(sort.value)"
          >
            <AppIcon
              name="check"
              class="size-4 shrink-0"
              :class="{ invisible: library.sortBy !== sort.value }"
            />
            {{ sort.label }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>