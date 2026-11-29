<script setup lang="ts">
/**
 * A sound with its waveform. It plays from the file as it arrives, while
 * wavesurfer.js reads the whole of it once to draw the waveform.
 */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import { useNow } from '@vueuse/core'

import type { Media } from '@/library/api'
import { addSample, rate, timeLeft, type Sample } from '@/library/eta'
import { formatBytes, formatDuration } from '@/library/format'
import { createWaveform, hasWaveform, type Waveform } from '@/library/waveform'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ url: string; media: Media }>()

const container = useTemplateRef<HTMLElement>('container')
const audio = new Audio()
const playing = ref(false)
const time = ref(0)
const length = ref((props.media.duration ?? 0) / 1000)
const error = ref<string | null>(null)

/** How far the file has been read for the waveform, or null once it is drawn. */
const read = ref<number | null>(null)
const failed = ref(false)
const drawable = hasWaveform(props.media)
const samples = shallowRef<Sample[]>([])
const now = useNow({ interval: 1000 })

const reading = computed(() => {
  const percent = read.value
  if (percent === null) return ''
  if (percent >= 100) return 'Drawing the waveform…'
  const speed = rate(samples.value, now.value.getTime())
  const left =
    speed === null ? 'Estimating time left…' : `${timeLeft((100 - percent) / speed)} (estimate)`
  return `Reading the whole file for its waveform · ${percent}% of ${formatBytes(props.media.size)} · ${left}`
})

let waveform: Waveform | null = null

const play = () => audio.play().catch(() => {})
const toggle = () => (audio.paused ? void play() : audio.pause())
function seek(event: Event) {
  audio.currentTime = Number((event.target as HTMLInputElement).value)
  time.value = audio.currentTime
}

onMounted(() => {
  audio.addEventListener('play', () => (playing.value = true))
  audio.addEventListener('pause', () => (playing.value = false))
  audio.addEventListener('timeupdate', () => (time.value = audio.currentTime))
  audio.addEventListener('durationchange', () => {
    if (Number.isFinite(audio.duration)) length.value = audio.duration
  })
  audio.addEventListener('error', () => (error.value = "Windows can't play this file's format."))
  audio.autoplay = true
  audio.src = props.url
  if (!drawable || !container.value) return
  read.value = 0
  waveform = createWaveform(container.value, audio, props.url, props.media, {
    reading: (percent) => {
      if (read.value === null) return
      read.value = percent
      samples.value = addSample(samples.value, { at: Date.now(), done: percent })
    },
    drawn: () => (read.value = null),
    failed: () => {
      read.value = null
      failed.value = true
    },
  })
})

onBeforeUnmount(() => {
  waveform?.destroy()
  audio.pause()
  audio.removeAttribute('src')
  audio.load()
})

defineExpose({ toggle })
</script>

<template>
  <div class="flex min-h-0 grow flex-col gap-2">
    <div class="relative flex min-h-0 grow flex-col rounded-lg bg-black/60">
      <div class="relative min-h-0 grow">
        <div ref="container" class="absolute inset-x-4 top-1/4 h-1/2" />
        <AppIcon
          v-if="!drawable || failed"
          name="audio"
          class="pointer-events-none absolute inset-0 m-auto size-24 text-muted"
        />
      </div>
      <div v-if="read !== null" class="shrink-0 px-4 pb-3">
        <div
          role="progressbar"
          aria-label="Reading the waveform"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-valuenow="read"
          class="h-1.5 overflow-hidden rounded-full bg-field"
        >
          <div class="h-full bg-accent" :style="{ width: `${read}%` }" />
        </div>
        <p class="pt-1.5 text-center text-xs text-muted">{{ reading }}</p>
      </div>
      <p v-if="error" role="alert" class="shrink-0 px-3 py-2 text-center text-xs text-warning">
        {{ error }}
      </p>
      <p v-else-if="!drawable" class="shrink-0 px-3 py-2 text-center text-xs text-muted">
        This sound is too large or too long for a waveform. It still plays.
      </p>
      <p v-else-if="failed" class="shrink-0 px-3 py-2 text-center text-xs text-muted">
        The waveform couldn’t be drawn.
      </p>
    </div>

    <div class="flex shrink-0 items-center gap-3 rounded-lg bg-field px-2 py-1">
      <button
        type="button"
        class="flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-title hover:bg-field"
        :aria-label="playing ? 'Pause sound' : 'Play sound'"
        @click="toggle"
      >
        <AppIcon :name="playing ? 'pause' : 'play'" class="size-4" />
      </button>
      <span class="shrink-0 text-xs text-title tabular-nums">
        {{ formatDuration(time * 1000) }} / {{ formatDuration(length * 1000) }}
      </span>
      <input
        type="range"
        class="min-w-0 grow accent-accent"
        aria-label="Position"
        min="0"
        :max="length || 0"
        step="any"
        :value="time"
        :disabled="!length"
        @input="seek"
      />
    </div>
  </div>
</template>