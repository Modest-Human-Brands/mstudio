<script setup lang="ts">
/** A long task: what it is doing, how far it is and how long is left. */
defineProps<{ label: string; fraction: number; detail: string }>()
</script>

<template>
  <div class="flex flex-col gap-2">
    <p class="truncate text-xs text-muted" :title="label">{{ label }}</p>
    <div
      role="progressbar"
      :aria-label="label"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="Math.round(fraction * 100)"
      class="h-1.5 overflow-hidden rounded-full bg-line"
    >
      <div class="h-full rounded-full bg-accent" :style="{ width: `${fraction * 100}%` }" />
    </div>
    <p class="text-xs text-muted">{{ detail }}</p>
  </div>
</template>