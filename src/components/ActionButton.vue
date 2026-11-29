<script setup lang="ts">
/** A button with an icon that says what it does, as in Figma. */
import type { IconName } from './icons'
import AppIcon from './AppIcon.vue'

type Kind = 'primary' | 'secondary' | 'ghost' | 'danger'
withDefaults(defineProps<{ icon: IconName; kind?: Kind }>(), { kind: 'secondary' })

const KINDS = {
  primary: 'border-title bg-title px-5 text-canvas enabled:hover:opacity-90',
  secondary: 'border-line bg-raised px-5 text-title enabled:hover:bg-field',
  danger: 'border-danger bg-danger px-5 text-title enabled:hover:opacity-90',
  ghost: 'border-transparent px-3 text-muted enabled:hover:bg-field enabled:hover:text-title',
}
</script>

<template>
  <button
    type="button"
    class="flex h-9 shrink-0 cursor-pointer items-center justify-center gap-2 rounded-lg border font-medium whitespace-nowrap disabled:cursor-default disabled:opacity-40"
    :class="KINDS[kind]"
  >
    <AppIcon :name="icon" class="size-4 shrink-0" />
    <slot />
  </button>
</template>