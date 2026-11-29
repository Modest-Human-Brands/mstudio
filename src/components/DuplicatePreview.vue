<script setup lang="ts">
/**
 * One of a group's identical copies, in its own shape. A video, sound or stream
 * is read only once it is played; a photo is shown at once and can be zoomed.
 * Give it a new key for another item.
 */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef } from 'vue'

import { closeMedia, openMedia, type Details, type Media } from '@/library/api'
import { thumbnailKey } from '@/library/thumbnailQueue'
import { useLibraryStore } from '@/stores/library'
import AppIcon from './AppIcon.vue'
import AudioStage from './AudioStage.vue'
import MediaPlayer from './MediaPlayer.vue'
import PhotoStage from './PhotoStage.vue'

const props = defineProps<{ media: Media }>()
const library = useLibraryStore()

const poster = computed(() => library.thumbnails.get(thumbnailKey(props.media)) ?? null)
const photo = props.media.kind === 'photo'

const details = shallowRef<Details | null>(null)
const error = ref<string | null>(null)
/** The webview cannot draw every kind of photo. */
const undrawable = ref(false)
const player = useTemplateRef<InstanceType<typeof MediaPlayer>>('player')
const sound = useTemplateRef<InstanceType<typeof AudioStage>>('sound')
const picture = useTemplateRef<InstanceType<typeof PhotoStage>>('picture')
let opening = false
let closed = false

async function open() {
  if (opening) return
  opening = true
  error.value = null
  try {
    const found = await openMedia(props.media.id)
    if (!closed) details.value = found
  } catch (problem) {
    if (!closed) error.value = String(problem)
    opening = false
  }
}

onMounted(() => {
  if (photo) void open()
})
onBeforeUnmount(() => {
  closed = true
  if (opening) void closeMedia().catch(() => {})
})

defineExpose({
  /** Plays, or pauses what is playing. */
  toggle() {
    if (photo || props.media.incomplete) return
    const playing = player.value ?? sound.value
    if (playing) playing.toggle()
    else void open()
  },
  /** Zooms a photo in (1) or out (-1). */
  zoom: (by: number) => picture.value?.step(by),
})
</script>

<template>
  <PhotoStage
    v-if="photo && details?.url && !undrawable"
    ref="picture"
    :url="details.url"
    :name="media.name"
    @undrawable="undrawable = true"
  />
  <AudioStage
    v-else-if="media.kind === 'audio' && details?.url"
    ref="sound"
    :url="details.url"
    :media="media"
  />
  <div v-else class="relative flex min-h-0 grow flex-col rounded-lg bg-black/60">
    <MediaPlayer
      v-if="!photo && media.kind !== 'photo' && details?.url"
      ref="player"
      :url="details.url"
      :kind="media.kind"
      :mime="details.mime"
      :poster="poster"
    />
    <template v-else>
      <div class="relative flex min-h-0 grow items-center justify-center overflow-hidden p-2">
        <img
          v-if="poster"
          :src="poster"
          :alt="media.name"
          class="absolute inset-0 size-full object-contain p-2"
        />
        <AppIcon
          v-else
          :name="media.kind === 'audio' ? 'audio' : photo ? 'photo' : 'video'"
          class="size-16 text-muted"
        />
        <button
          v-if="!photo && !media.incomplete"
          type="button"
          class="relative flex size-14 cursor-pointer items-center justify-center rounded-full bg-black/60 text-title hover:bg-black/80"
          aria-label="Play"
          @click="open"
        >
          <AppIcon name="play" class="size-6" />
        </button>
      </div>
      <p v-if="error" role="alert" class="shrink-0 px-3 py-2 text-center text-xs text-warning">
        {{ error }}
      </p>
      <p v-else-if="media.incomplete" class="shrink-0 px-3 py-2 text-center text-xs text-muted">
        This stream can’t be played because its playlist is missing.
      </p>
      <p v-else-if="undrawable" class="shrink-0 px-3 py-2 text-center text-xs text-muted">
        This kind of photo can only be shown as a small picture here.
      </p>
    </template>
  </div>
</template>