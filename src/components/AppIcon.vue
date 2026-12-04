<script setup lang="ts">
import { computed } from 'vue'

import { lines, paths, type IconName } from './icons'

const props = defineProps<{ name: IconName }>()

const line = computed(() => (props.name in lines ? lines[props.name as keyof typeof lines] : null))
</script>

<template>
  <svg
    v-if="line"
    :viewBox="`0 0 ${line.box} ${line.box}`"
    fill="none"
    stroke="currentColor"
    :stroke-width="line.width"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path :d="line.d" />
  </svg>
  <svg v-else viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
    <path :d="paths[name as keyof typeof paths]" fill-rule="evenodd" clip-rule="evenodd" />
  </svg>
</template>