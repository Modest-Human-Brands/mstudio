<script setup lang="ts">
import AppIcon from './AppIcon.vue'

defineEmits<{ choose: [] }>()
</script>

<template>
  <div class="flex flex-col items-center justify-center gap-4 overflow-hidden">
    <div class="flex w-90 flex-col items-center gap-2">
      <div class="relative flex h-35 w-full items-center justify-center overflow-hidden">
        <span
          v-for="size in [120, 200, 280, 360]"
          :key="size"
          class="pointer-events-none absolute rounded-full border border-line"
          :style="{ width: `${size}px`, height: `${size}px` }"
        />
        <span
          class="flex size-12 items-center justify-center rounded-lg border border-line bg-field"
        >
          <AppIcon name="folder" class="size-5 text-title" />
        </span>
      </div>
      <h1 class="relative text-base font-medium text-title">Add your media</h1>
      <p class="relative w-75 text-center">
        MStudio scans drives and folders to build your library. Your files are never moved or
        changed.
      </p>
    </div>
    <button
      type="button"
      class="relative cursor-pointer rounded-lg bg-title px-6 py-2 font-medium text-canvas hover:bg-body"
      @click="$emit('choose')"
    >
      Choose what to scan
    </button>
  </div>
</template>