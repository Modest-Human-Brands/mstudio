<script setup lang="ts">
import { onMounted } from 'vue'

import CloseDuringRemoval from './components/CloseDuringRemoval.vue'
import TitleBar from './components/TitleBar.vue'
import { useAppUpdater } from './composables/useAppUpdater'
import { useLibraryStore } from './stores/library'
import { useRemovalStore } from './stores/removal'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
const library = useLibraryStore()
// From the start: the sidebar marks an interrupted removal, and closing asks.
const removal = useRemovalStore()
onMounted(removal.open)
const TITLES = { library: 'Library', duplicates: 'Duplicates', migration: 'Migration' }
</script>

<template>
  <div class="flex h-screen flex-col">
    <TitleBar :title="TITLES[library.screen]" />
    <router-view class="min-h-0 grow" />
    <CloseDuringRemoval v-if="removal.closeAsked" />
  </div>
</template>