<script setup lang="ts">
/** One item, laid out like the Figma "Viewer" screens. */
import { computed, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue'
import { onKeyStroke, useFocus } from '@vueuse/core'

import { closeMedia, openMedia, openOutside, revealMedia, type Details } from '@/library/api'
import {
  formatBytes,
  formatCount,
  formatDate,
  formatDuration,
  ratioLabel,
  resolutionLabel,
  sourceName,
} from '@/library/format'
import { thumbnailKey } from '@/library/thumbnailQueue'
import { useLibraryStore } from '@/stores/library'
import ActionButton from './ActionButton.vue'
import MediaPlayer from './MediaPlayer.vue'
import PhotoStage from './PhotoStage.vue'

const library = useLibraryStore()
const media = computed(() => library.viewing!)
const position = computed(() => library.shown.findIndex((item) => item.id === media.value.id))

/** The item before, this one and the one after. */
const strip = computed(() =>
  library.shown.slice(Math.max(0, position.value - 1), position.value + 2),
)
watch(strip, (items) => library.wantThumbnails(items), { immediate: true })

/** What was opened, and for which item, so a slow reply is never shown late. */
const opened = shallowRef<{ id: number; details?: Details; error?: string } | null>(null)
const current = computed(() => (opened.value?.id === media.value.id ? opened.value : null))

/** The webview cannot draw every kind of photo. */
const undrawable = ref(false)
/** Why the file could not be shown in its folder or opened elsewhere. */
const outsideError = ref<string | null>(null)

async function outside(action: (id: number) => Promise<void>) {
  const { id } = media.value
  outsideError.value = null
  try {
    await action(id)
  } catch (error) {
    if (library.viewing?.id === id) outsideError.value = String(error)
  }
}

watch(
  () => media.value.id,
  async (id) => {
    opened.value = null
    undrawable.value = false
    outsideError.value = null
    try {
      const details = await openMedia(id)
      if (library.viewing?.id === id) opened.value = { id, details }
    } catch (error) {
      if (library.viewing?.id === id) opened.value = { id, error: String(error) }
    }
  },
  { immediate: true },
)
onBeforeUnmount(() => void closeMedia().catch(() => {}))

const source = computed(() => library.sources.find((item) => item.id === media.value.source))

const rows = computed(() => {
  const item = media.value
  const details = current.value?.details
  const { width, height } = item
  const result: [string, string | false | null | undefined][] = [
    ['Format', details?.format],
    [
      'Resolution',
      !!(width && height) && `${resolutionLabel(width, height)} · ${ratioLabel(width, height)}`,
    ],
    ['Duration', !!item.duration && formatDuration(item.duration)],
    ['Size', formatBytes(item.size)],
    ['Files', item.kind === 'stream' && formatCount(item.files)],
    ['Qualities', item.qualities.join(' · ')],
    ['Modified', !!details && formatDate(details.modified)],
    ['Folder', details?.folder],
  ]
  return result.filter((row): row is [string, string] => !!row[1])
})

const player = useTemplateRef<InstanceType<typeof MediaPlayer>>('player')
const closeButton = useTemplateRef<HTMLButtonElement>('closeButton')
useFocus(closeButton, { initialValue: true })

/**
 * Controls use the arrow keys and Space themselves. Inside the player, the
 * Video.js shortcuts apply instead of these.
 */
const inControl = (event: KeyboardEvent) =>
  event.target instanceof HTMLElement &&
  !!event.target.closest('input, select, button, video-player')

function shortcut(key: string, action: () => void) {
  onKeyStroke(key, (event) => {
    if (event.defaultPrevented || inControl(event)) return
    event.preventDefault()
    action()
  })
}

// Escape closes the player's menu or leaves full screen before it closes the viewer.
onKeyStroke('Escape', (event) => {
  if (event.defaultPrevented || document.fullscreenElement) return
  event.preventDefault()
  library.closeViewer()
})
shortcut('ArrowUp', () => library.step(-1))
shortcut('ArrowDown', () => library.step(1))
// Beside a photo there is nothing to skip through.
const sideways = (by: number) =>
  media.value.kind === 'photo' ? library.step(by) : player.value?.skip(5 * by)
shortcut('ArrowLeft', () => sideways(-1))
shortcut('ArrowRight', () => sideways(1))
shortcut(' ', () => player.value?.toggle())
</script>

<template>
  <div role="dialog" aria-modal="true" :aria-label="media.name" class="flex flex-col bg-canvas">
    <header class="flex h-14 shrink-0 items-center gap-3 px-4">
      <button
        ref="closeButton"
        type="button"
        class="cursor-pointer rounded-lg px-3 py-1.5 text-muted hover:bg-field hover:text-title"
        @click="library.closeViewer()"
      >
        ✕ Close
      </button>
      <span class="grow" />
      <button
        type="button"
        class="cursor-pointer rounded-lg px-3 py-1.5 hover:bg-field disabled:cursor-default disabled:opacity-40"
        :disabled="position <= 0"
        @click="library.step(-1)"
      >
        ‹ Previous
      </button>
      <span class="text-xs text-muted">
        {{ formatCount(position + 1) }} / {{ formatCount(library.shown.length) }}
      </span>
      <button
        type="button"
        class="cursor-pointer rounded-lg px-3 py-1.5 hover:bg-field disabled:cursor-default disabled:opacity-40"
        :disabled="position >= library.shown.length - 1"
        @click="library.step(1)"
      >
        Next ›
      </button>
    </header>

    <div class="flex min-h-0 grow gap-4 px-6 pb-6">
      <nav aria-label="Nearby items" class="flex w-26 shrink-0 flex-col justify-center gap-2">
        <button
          v-for="item in strip"
          :key="item.id"
          type="button"
          class="flex h-18 cursor-pointer items-center justify-center overflow-hidden rounded-lg border bg-raised text-xs text-muted"
          :class="item.id === media.id ? 'border-accent' : 'border-transparent'"
          :title="item.name"
          :aria-current="item.id === media.id"
          @click="library.openViewer(item.id)"
        >
          <img
            v-if="library.thumbnails.get(thumbnailKey(item))"
            :src="library.thumbnails.get(thumbnailKey(item))!"
            alt=""
            class="size-full object-cover"
          />
          <span v-else class="truncate px-1">{{ item.name }}</span>
        </button>
      </nav>

      <section class="flex min-w-0 grow flex-col rounded-xl border border-line bg-raised p-4">
        <p v-if="!current" role="status" class="m-auto text-muted">Opening…</p>
        <p v-else-if="current.error" role="alert" class="m-auto text-center text-title">
          {{ current.error }}
        </p>
        <div v-else-if="media.incomplete" class="m-auto flex max-w-md flex-col gap-2 text-center">
          <p class="text-title">This stream can't be played because its playlist is missing.</p>
          <p class="text-muted">
            {{ formatCount(media.files) }} {{ media.files === 1 ? 'piece' : 'pieces' }} in
            {{ current.details?.folder }}
          </p>
        </div>
        <div
          v-else-if="media.kind === 'photo' && undrawable"
          class="m-auto flex flex-col items-center gap-2 text-center"
        >
          <p class="text-base font-medium text-title">This photo can’t be shown here.</p>
          <p class="text-muted">Another app on this computer may be able to open it.</p>
          <ActionButton icon="external" kind="primary" @click="outside(openOutside)">
            Open in default app
          </ActionButton>
        </div>
        <PhotoStage
          v-else-if="media.kind === 'photo' && current.details?.url"
          :key="media.id"
          :url="current.details.url"
          :name="media.name"
          @undrawable="undrawable = true"
        />
        <MediaPlayer
          v-else-if="current.details?.url && media.kind !== 'photo'"
          ref="player"
          :key="media.id"
          :url="current.details.url"
          :kind="media.kind"
          :mime="current.details.mime"
          :poster="library.thumbnails.get(thumbnailKey(media))"
        />
      </section>

      <aside class="flex w-80 shrink-0 flex-col gap-3 rounded-xl border border-line bg-raised p-4">
        <h2 class="text-lg font-medium break-all text-title select-text">{{ media.name }}</h2>
        <span v-if="source" class="self-start rounded-full bg-field px-2.5 py-0.5 text-xs">
          {{ sourceName(source) }}
        </span>
        <dl class="flex min-h-0 grow flex-col gap-3 overflow-y-auto">
          <div v-for="[term, value] in rows" :key="term" class="flex justify-between gap-4">
            <dt class="text-xs text-muted">{{ term }}</dt>
            <dd class="min-w-0 text-right font-medium break-all text-title select-text">
              {{ value }}
            </dd>
          </div>
        </dl>
        <p v-if="outsideError" role="alert" class="text-xs text-warning">{{ outsideError }}</p>
        <p class="text-xs text-muted">Preview only · nothing is changed</p>
        <div class="flex shrink-0 flex-col gap-2">
          <ActionButton icon="folder" @click="outside(revealMedia)">Show in folder</ActionButton>
          <ActionButton icon="external" @click="outside(openOutside)">
            Open in default app
          </ActionButton>
        </div>
      </aside>
    </div>
  </div>
</template>