<script setup lang="ts">
import TitleBar from './components/TitleBar.vue'
import { useAppUpdater } from './composables/useAppUpdater'
import { useLibraryStore } from './stores/library'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
const library = useLibraryStore()
</script>

<template>
  <div class="flex h-screen flex-col">
    <TitleBar :title="library.screen === 'migration' ? 'Duplicates' : 'Library'" />
    <router-view class="min-h-0 grow" />
  </div>
</template>