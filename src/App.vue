<script setup lang="ts">
import { computed, onMounted } from 'vue'

import CloseDuringRemoval from './components/CloseDuringRemoval.vue'
import TitleBar from './components/TitleBar.vue'
import { useAppUpdater } from './composables/useAppUpdater'
import { CATEGORIES } from './library/view'
import { useLibraryStore } from './stores/library'
import { useRemovalStore } from './stores/removal'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
const library = useLibraryStore()
// From the start: the sidebar marks an interrupted removal, and closing asks.
const removal = useRemovalStore()
onMounted(removal.open)
const TITLES = {
  library: 'Library',
  connections: 'Connections',
  duplicates: 'Duplicates',
  migration: 'Migration',
}
const title = computed(() =>
  library.screen === 'library' && library.category
    ? CATEGORIES[library.category].title
    : TITLES[library.screen],
)
</script>

<template>
  <div class="flex h-screen flex-col">
    <TitleBar :title="title" />
    <router-view class="min-h-0 grow" />
    <CloseDuringRemoval v-if="removal.closeAsked" />
  </div>
</template>