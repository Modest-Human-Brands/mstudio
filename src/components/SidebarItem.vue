<script setup lang="ts">
/** One entry of the sidebar. An entry for a screen that is not built is greyed. */
import AppIcon from './AppIcon.vue'
import type { IconName } from './icons'

defineProps<{
  title: string
  icon: IconName
  meta?: string
  selected?: boolean
  unready?: boolean
  /** Only the icon stays in a small window. */
  narrow?: boolean
}>()
</script>

<template>
  <button
    type="button"
    class="flex h-8 shrink-0 items-center gap-2 rounded-lg pr-3 pl-2 text-left text-title"
    :class="[selected ? 'bg-field' : '', unready ? 'opacity-45' : 'cursor-pointer hover:bg-field']"
    :aria-current="selected ? 'page' : undefined"
    :disabled="unready"
    :title="unready ? `${title} · not yet available` : title"
  >
    <AppIcon :name="icon" class="size-4 shrink-0" />
    <span class="grow truncate font-medium" :class="{ 'max-[1100px]:sr-only': narrow }">
      {{ title }}
    </span>
    <span class="shrink-0 text-xs text-muted" :class="{ 'max-[1100px]:hidden': narrow }">
      <slot name="meta">{{ unready ? 'Not yet' : meta }}</slot>
    </span>
  </button>
</template>