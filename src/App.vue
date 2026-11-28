<script setup lang="ts">
import TitleBar from './components/TitleBar.vue'
import { useAppUpdater } from './composables/useAppUpdater'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
</script>

<template>
  <div class="flex h-screen flex-col">
    <TitleBar title="Library" />
    <router-view class="min-h-0 grow" />
  </div>
</template>