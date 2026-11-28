<script setup lang="ts">
/** The Video.js player, with its own controls in the app's colours. */
import { nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue'

import {
  MEDIA_TAGS,
  bridgeDashAudio,
  engineFor,
  loadPlayer,
  playbackError,
  startAtBestQuality,
  streamSource,
  type DashMedia,
  type RenditionList,
} from '@/library/player'
import AppIcon from './AppIcon.vue'

const props = defineProps<{
  url: string
  kind: 'video' | 'audio' | 'stream'
  /** A stream's playlist type. */
  mime?: string
  poster?: string | null
}>()

/** A video element, or a Video.js element that behaves as one. */
type Media = HTMLVideoElement & {
  source?: object
  videoRenditions?: RenditionList
}

const engine = engineFor(props.kind, props.mime)
const media = useTemplateRef<Media>('media')
const ready = ref(false)
const error = ref<string | null>(null)
let closed = false
let element: Media | null = null

const play = () => element?.play()?.catch(() => {})

defineExpose({
  toggle: () => (element?.paused ? play() : element?.pause()),
  skip: (seconds: number) => {
    if (!element) return
    const end = Number.isFinite(element.duration) ? element.duration : 0
    element.currentTime = Math.min(end, Math.max(0, element.currentTime + seconds))
  },
})

/** hls.js names its failures; dash.js numbers them. */
function failed(code?: string | number) {
  error.value ??= playbackError(engine, code)
}

function start(target: Media) {
  target.addEventListener('error', () => {
    const found = target.error as (MediaError & { data?: { details?: string } }) | null
    failed(found?.data?.details)
  })
  if (engine === 'file') {
    target.src = props.url
    return
  }
  const quality = startAtBestQuality(() => target.videoRenditions)
  // The HLS element has its list of qualities only once it starts loading.
  target.addEventListener('loadstart', quality)
  if (engine === 'dash') {
    const dash = target as unknown as DashMedia & {
      engine: {
        on: (event: string, listener: (event: { error?: { code?: number } }) => void) => void
      }
    }
    bridgeDashAudio(dash)
    dash.engine.on('error', (event) => failed(event.error?.code))
    quality()
  }
  target.source = streamSource(engine, props.url, props.mime)
}

onMounted(async () => {
  try {
    await loadPlayer(engine)
    if (closed) return
    ready.value = true
    await nextTick()
    element = media.value
    if (!element) return
    start(element)
  } catch {
    failed()
  }
})

onBeforeUnmount(() => {
  closed = true
  // The Video.js elements release their engines once removed.
  if (engine === 'file') {
    element?.removeAttribute('src')
    element?.load()
  }
})
</script>

<template>
  <div class="relative flex min-h-0 grow items-center justify-center">
    <video-player v-if="ready" class="media-player" :poster="poster ?? undefined">
      <video-neutral-skin>
        <component
          :is="MEDIA_TAGS[engine]"
          ref="media"
          autoplay
          playsinline
          disableremoteplayback
        />
      </video-neutral-skin>
    </video-player>
    <AppIcon
      v-if="kind === 'audio' && !error"
      name="audio"
      class="pointer-events-none absolute size-24 text-muted"
    />
    <p
      v-if="error"
      role="alert"
      class="absolute inset-0 z-10 flex items-center justify-center rounded-lg bg-raised p-6 text-center text-title"
    >
      {{ error }}
    </p>
  </div>
</template>