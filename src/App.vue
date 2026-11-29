<script setup lang="ts">
import TitleBar from './components/TitleBar.vue'
import { useAppUpdater } from './composables/useAppUpdater'
import { useLibraryStore } from './stores/library'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
const library = useLibraryStore()
const TITLES = { library: 'Library', duplicates: 'Duplicates', migration: 'Migration' }
</script>

<template>
  <div class="flex h-screen flex-col">
    <TitleBar :title="TITLES[library.screen]" />
    <router-view class="min-h-0 grow" />
  </div>
</template>