<script setup lang="ts">
/** A photo that fits its box and can be zoomed, panned and shown full screen. */
import { computed, nextTick, ref, useTemplateRef } from 'vue'
import { useElementSize, useEventListener, useFullscreen } from '@vueuse/core'

import AppIcon from './AppIcon.vue'

defineProps<{ url: string; name: string }>()
const emit = defineEmits<{ undrawable: [] }>()

const root = useTemplateRef('root')
const box = useTemplateRef('box')
const { width, height } = useElementSize(box)
const { isFullscreen, toggle: fullScreen } = useFullscreen(root)

/** The photo's own pixels, once it has loaded. */
const natural = ref<{ width: number; height: number } | null>(null)
function loaded(event: Event) {
  const image = event.target as HTMLImageElement
  natural.value = { width: image.naturalWidth, height: image.naturalHeight }
}

/** The scale that shows all of it. 1 is one screen pixel for each of its own. */
const fit = computed(() => {
  const size = natural.value
  if (!size?.width || !size.height || !width.value || !height.value) return null
  return Math.min(width.value / size.width, height.value / size.height)
})
/** Closest in: four times its own size, or four times a fit that enlarges it. */
const most = computed(() => Math.max(1, fit.value ?? 1) * 4)
/** The chosen scale, or null to fit. */
const chosen = ref<number | null>(null)
const scale = computed(() => {
  const least = fit.value ?? 1
  return chosen.value === null ? least : Math.min(most.value, Math.max(least, chosen.value))
})

/** The slider's place, 0 to 100, with equal steps for equal factors. */
const position = computed(() => {
  const least = fit.value
  if (!least) return 0
  return (Math.log(scale.value / least) / Math.log(most.value / least)) * 100
})

/** Zooms around the middle of what is in view. */
async function zoomTo(next: number) {
  const view = box.value
  const least = fit.value
  if (!view || !least) return
  const middle = (offset: number, shown: number, all: number) =>
    all > 0 ? (offset + shown / 2) / all : 0.5
  const x = middle(view.scrollLeft, view.clientWidth, view.scrollWidth)
  const y = middle(view.scrollTop, view.clientHeight, view.scrollHeight)
  chosen.value = next <= least * 1.001 ? null : Math.min(most.value, next)
  await nextTick()
  view.scrollLeft = x * view.scrollWidth - view.clientWidth / 2
  view.scrollTop = y * view.scrollHeight - view.clientHeight / 2
}

const step = (by: number) => zoomTo(scale.value * 1.5 ** by)

function slide(event: Event) {
  const least = fit.value
  if (!least) return
  const at = Number((event.target as HTMLInputElement).value) / 100
  void zoomTo(least * (most.value / least) ** at)
}

const size = computed(() => {
  const image = natural.value
  if (!image || chosen.value === null) return undefined
  return { width: `${image.width * scale.value}px`, height: `${image.height * scale.value}px` }
})
const percent = computed(() => `${Math.max(1, Math.round(scale.value * 100))}%`)

/** Dragging moves a zoomed photo. */
let from: { x: number; y: number } | null = null
function grab(event: PointerEvent) {
  if (event.button !== 0 || chosen.value === null) return
  from = { x: event.clientX, y: event.clientY }
}
useEventListener('pointermove', (event) => {
  if (!from || !box.value) return
  box.value.scrollLeft -= event.clientX - from.x
  box.value.scrollTop -= event.clientY - from.y
  from = { x: event.clientX, y: event.clientY }
})
useEventListener(['pointerup', 'pointercancel'], () => (from = null))

/** The wheel scrolls; with Ctrl, or a pinch, it zooms. */
function wheel(event: WheelEvent) {
  if (!event.ctrlKey) return
  event.preventDefault()
  void step(event.deltaY < 0 ? 0.5 : -0.5)
}

defineExpose({ step })

const button =
  'flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md px-1.5 text-xs font-medium text-title hover:bg-field disabled:cursor-default disabled:opacity-40'
</script>

<template>
  <div
    ref="root"
    class="flex min-h-0 grow flex-col gap-2"
    :class="{ 'bg-canvas p-2': isFullscreen }"
  >
    <div class="relative min-h-0 grow rounded-lg bg-black/60">
      <div ref="box" class="absolute inset-2 flex overflow-auto" @wheel="wheel">
        <!-- Auto margins keep it in the middle, and all of it reachable. -->
        <img
          :src="url"
          :alt="name"
          draggable="false"
          class="m-auto shrink-0"
          :class="size ? 'max-w-none cursor-grab' : 'size-full object-contain'"
          :style="size"
          @load="loaded"
          @error="emit('undrawable')"
          @pointerdown="grab"
        />
      </div>
    </div>
    <div class="flex shrink-0 items-center gap-2 rounded-lg bg-field px-2 py-1">
      <button
        type="button"
        :class="button"
        aria-label="Zoom out"
        :disabled="!fit"
        @click="step(-1)"
      >
        <AppIcon name="zoomOut" class="size-4" />
      </button>
      <input
        type="range"
        class="min-w-0 grow accent-accent"
        aria-label="Zoom"
        :aria-valuetext="percent"
        min="0"
        max="100"
        step="any"
        :value="position"
        :disabled="!fit"
        @input="slide"
      />
      <button type="button" :class="button" aria-label="Zoom in" :disabled="!fit" @click="step(1)">
        <AppIcon name="zoomIn" class="size-4" />
      </button>
      <button
        type="button"
        :class="button"
        title="Fit the whole photo"
        :disabled="!fit"
        @click="chosen = null"
      >
        {{ !fit ? 'Loading…' : chosen === null ? `Fit · ${percent}` : percent }}
      </button>
      <button type="button" :class="button" @click="fullScreen">
        <AppIcon name="fullScreen" class="size-4" />
        {{ isFullscreen ? 'Exit full screen' : 'Full screen' }}
      </button>
    </div>
  </div>
</template>