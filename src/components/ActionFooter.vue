<script setup lang="ts">
/** The bar under a screen: what applies now, and the next steps at its right. */
</script>

<template>
  <footer
    class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-t border-line px-4 py-3"
  >
    <div class="min-w-40 grow basis-0 text-muted">
      <slot />
    </div>
    <div class="ml-auto flex items-center gap-3">
      <slot name="actions" />
    </div>
  </footer>
</template>