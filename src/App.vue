<script setup lang="ts">
import { useAppUpdater } from './composables/useAppUpdater'

useAppUpdater({ checkOnStartup: true, autoInstall: false })
</script>

<template>
  <router-view />
</template>