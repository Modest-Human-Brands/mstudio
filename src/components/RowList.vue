<script setup lang="ts">
/** Labels with their values, in a box. */
import type { Row } from '@/library/reachRows'

defineProps<{ rows: Row[] }>()
</script>

<template>
  <dl class="flex flex-col gap-2 rounded-lg bg-field p-3">
    <div
      v-for="row in rows"
      :key="row.label"
      class="flex gap-3"
      :class="{ 'text-warning': row.warning }"
    >
      <dt class="grow" :class="{ 'text-muted': !row.warning }">{{ row.label }}</dt>
      <dd class="text-right font-medium" :class="{ 'text-title': !row.warning }">
        {{ row.value }}
      </dd>
    </div>
  </dl>
</template>