<script setup lang="ts">
import { paths, type IconName } from './icons'

defineProps<{ name: IconName }>()
</script>

<template>
  <svg viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
    <path :d="paths[name]" fill-rule="evenodd" clip-rule="evenodd" />
  </svg>
</template>