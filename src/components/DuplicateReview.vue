<script setup lang="ts">
/**
 * Three panes: the groups, one preview for the identical copies, and the copies.
 * Duplicates ticks those to keep; Migration picks the one to send. Nothing here
 * changes a file.
 */
import { computed, ref, shallowRef, useTemplateRef, watch } from 'vue'
import { onKeyStroke, useVirtualList } from '@vueuse/core'

import type { Media } from '@/library/api'
import type { Copy, Flow, Group } from '@/library/migration'
import {
  formatBytes,
  formatAmount,
  formatCount,
  formatDuration,
  ratioLabel,
  resolutionLabel,
} from '@/library/format'
import {
  fate,
  freedBy,
  keptKeys,
  markDifferences,
  preferSource,
  sendFate,
  sendFrom,
  ticked,
} from '@/library/keep'
import { iconOf } from '@/library/kind'
import { thumbnailKey } from '@/library/thumbnailQueue'
import { useSourceLabels } from '@/composables/useSourceLabels'
import { useLibraryStore } from '@/stores/library'
import { useCheckStore } from '@/stores/migration'
import ActionButton from './ActionButton.vue'
import AppIcon from './AppIcon.vue'
import ApplyToAll from './ApplyToAll.vue'
import CopyCard from './CopyCard.vue'
import DuplicatePreview from './DuplicatePreview.vue'

const props = defineProps<{ flow: Flow; groups: Group[] }>()

const library = useLibraryStore()
const store = useCheckStore(props.flow)
const { place, ranked } = useSourceLabels(props.flow)
const sending = props.flow === 'migration'

const media = computed(() => new Map(library.media.map((item) => [item.id, item])))
/** What stands for a group, as all its copies are alike. */
function mediaOf(group: Group): Media | undefined {
  for (const copy of group.copies) {
    const found = copy.online && copy.item !== null ? media.value.get(copy.item) : undefined
    if (found) return found
  }
  for (const copy of group.copies) {
    const found = copy.item !== null ? media.value.get(copy.item) : undefined
    if (found) return found
  }
  return undefined
}

type Kind = 'video' | 'photo' | 'audio'
function kindOf(group: Group): Kind {
  const found = mediaOf(group)?.kind
  if (found) return found === 'stream' ? 'video' : found
  return group.stream ? 'video' : iconOf(group.name)
}

const query = ref('')
const filter = ref<Kind | 'all'>('all')

const kinds = computed(() => new Map(props.groups.map((group) => [group.key, kindOf(group)])))
const chips = computed(() => {
  const counts = { video: 0, photo: 0, audio: 0 }
  for (const kind of kinds.value.values()) counts[kind]++
  return [
    { value: 'all' as const, label: 'All', count: props.groups.length },
    { value: 'video' as const, label: 'Videos', count: counts.video },
    { value: 'photo' as const, label: 'Photos', count: counts.photo },
    // Sounds are shown only when there are some.
    ...(counts.audio ? [{ value: 'audio' as const, label: 'Audio', count: counts.audio }] : []),
  ]
})

const shown = computed(() => {
  const wanted = query.value.trim().toLowerCase()
  return props.groups.filter(
    (group) =>
      (filter.value === 'all' || kinds.value.get(group.key) === filter.value) &&
      (!wanted ||
        group.copies.some((copy) => `${copy.folder}\\${copy.name}`.toLowerCase().includes(wanted))),
  )
})

const ROW = 70
const { list, containerProps, wrapperProps } = useVirtualList(shown, {
  itemHeight: ROW,
  overscan: 8,
})
watch([query, filter], () => {
  if (containerProps.ref.value) containerProps.ref.value.scrollTop = 0
})

/** A group's key changes once it is confirmed, so its copies are remembered. */
const picked = ref<string[]>([])
const selected = computed(
  () =>
    shown.value.find((group) => group.copies.some((copy) => picked.value.includes(copy.key))) ??
    shown.value[0],
)
const pick = (group: Group) => (picked.value = group.copies.map((copy) => copy.key))

// Pictures are asked for only for the rows in view and the chosen group.
const wanted = computed(() =>
  [...list.value.map(({ data }) => data), ...(selected.value ? [selected.value] : [])].flatMap(
    (group) => mediaOf(group) ?? [],
  ),
)
watch(
  () => wanted.value.map(thumbnailKey).join(),
  () => library.wantThumbnails(wanted.value),
  { immediate: true },
)
const thumbnailOf = (group: Group) => {
  const found = mediaOf(group)
  return found ? library.thumbnails.get(thumbnailKey(found)) : undefined
}

const current = computed(() => (selected.value ? mediaOf(selected.value) : undefined))

const about = computed(() => {
  const group = selected.value
  if (!group) return ''
  const item = current.value
  const extension = group.name.includes('.') ? group.name.split('.').at(-1)!.toUpperCase() : ''
  return [
    item?.width && item.height && `${item.width} × ${item.height}`,
    item?.width && item.height && ratioLabel(item.width, item.height),
    item?.width && item.height && resolutionLabel(item.width, item.height),
    item?.duration && formatDuration(item.duration),
    group.stream ? `Stream · ${formatCount(group.files)} files` : extension,
    `${formatBytes(group.size)} per copy`,
  ]
    .filter(Boolean)
    .join(' · ')
})

const kept = computed(() => (selected.value ? keptKeys(selected.value) : new Set<string>()))
const folders = computed(() =>
  markDifferences(selected.value?.copies.map((copy) => copy.folder) ?? []),
)

const heading = computed(() => {
  const group = selected.value
  if (!group) return ''
  const names = new Set(group.copies.map((copy) => copy.name)).size > 1
  const places = new Set(group.copies.map((copy) => copy.folder)).size > 1
  const differ = [names && 'name', places && 'folder'].filter(Boolean).join(' and ')
  const alike = group.confirmed ? 'identical copies' : 'likely copies, only samples compared'
  const rest = !sending
    ? differ && `differ in ${differ}`
    : group.inDestination
      ? 'the destination already has this'
      : 'pick the one to send'
  return `${group.copies.length} ${alike}${rest ? ` · ${rest}` : ''}`
})

function describe(group: Group) {
  const files = group.stream ? ` · ${formatCount(group.files)} files` : ''
  const saved = sending ? group.saves : freedBy(group)
  const none = sending ? 'nothing to save' : 'frees nothing'
  const result = !group.confirmed
    ? 'likely'
    : saved
      ? `${sending ? 'saves' : 'frees'} ${formatBytes(saved)}`
      : none
  // A narrow row breaks before the result, not inside it.
  return `${group.copies.length} copies${files} · ${result.replaceAll(' ', ' ')}`
}

const applying = ref(false)
/** What the last "Apply to all" did. It can be undone until a choice changes again. */
const applied = shallowRef<{ text: string; undo: () => void } | null>(null)

function apply(source: number) {
  applying.value = false
  let changed: number
  let without: number
  let undo: () => void
  if (sending) {
    const found = sendFrom(props.groups, source)
    ;[changed, without] = [found.changes.length, found.without]
    undo = () => void store.chooseCopies(found.undo.chosen, found.undo.cleared)
    void store.chooseCopies(found.changes)
  } else {
    const found = preferSource(props.groups, source)
    ;[changed, without] = [found.changes.length, found.without]
    undo = () => void store.keepCopies(found.undo.groups, found.undo.cleared)
    void store.keepCopies(found.changes)
  }
  const rest = without
    ? ` ${formatAmount(without, 'group has', 'groups have')} no copy there and did not change.`
    : ''
  const now = sending ? 'sent' : 'kept'
  applied.value = {
    text: `${place(source)} copies are now ${now} in ${formatAmount(changed, 'group')}.${rest}`,
    undo,
  }
}

function undoApply() {
  const last = applied.value
  applied.value = null
  last?.undo()
}

// A choice of the user's own is one that Undo must not take back.
function save(kept: string[]) {
  applied.value = null
  void store.keepCopies([kept])
}

function keep(group: Group, key: string, on: boolean) {
  const next = ticked(group, key, on)
  if (next) save(next)
}

function send(key: string) {
  applied.value = null
  void store.chooseCopies([key])
}

/** Leaving an original in place is not part of what Undo takes back. */
const original = (key: string, on: boolean) => void store.keep(key, on)

function fateOf(group: Group, copy: Copy) {
  return sending ? sendFate(group, copy) : fate(group, copy, kept.value)
}

const preview = useTemplateRef<InstanceType<typeof DuplicatePreview>>('preview')

/** Moves to the group before (-1) or after (1), keeping it in view. */
function step(by: number) {
  const at = shown.value.findIndex((group) => group.key === selected.value?.key)
  const next = shown.value[at + by]
  if (!next) return
  pick(next)
  const box = containerProps.ref.value
  if (!box) return
  const top = (at + by) * ROW
  if (top < box.scrollTop) box.scrollTop = top
  else if (top + ROW > box.scrollTop + box.clientHeight) {
    box.scrollTop = top + ROW - box.clientHeight
  }
}

/** The shortcuts stay out of the way of typing, dialogs and the player. */
function shortcut(event: KeyboardEvent, elsewhere: string) {
  return (
    event.defaultPrevented ||
    event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    library.pickerOpen ||
    // Any open dialog, such as the one that confirms a removal.
    !!document.querySelector('[aria-modal=true]') ||
    (event.target instanceof HTMLElement && !!event.target.closest(elsewhere))
  )
}
const TYPING =
  'input[type=search], input[type=range], select, textarea, video-player, [role=dialog]'

onKeyStroke(['ArrowUp', 'ArrowDown'], (event) => {
  if (shortcut(event, TYPING)) return
  event.preventDefault()
  step(event.key === 'ArrowUp' ? -1 : 1)
})
onKeyStroke(
  (event) => /^[1-9]$/.test(event.key),
  (event) => {
    if (shortcut(event, TYPING)) return
    const group = selected.value
    const copy = group?.copies[Number(event.key) - 1]
    if (!copy || (sending && (copy.source === null || group.inDestination))) return
    event.preventDefault()
    if (sending) send(copy.key)
    else save([copy.key])
  },
)
onKeyStroke(['+', '=', '-'], (event) => {
  if (shortcut(event, TYPING) || current.value?.kind !== 'photo') return
  event.preventDefault()
  preview.value?.zoom(event.key === '-' ? -1 : 1)
})
onKeyStroke(' ', (event) => {
  // Space presses a focused button or tick itself.
  if (shortcut(event, `${TYPING}, button, input`)) return
  event.preventDefault()
  preview.value?.toggle()
})
</script>

<template>
  <div class="flex min-h-0 flex-col gap-2.5">
    <div class="flex shrink-0 flex-wrap items-center gap-1.5">
      <input
        v-model="query"
        type="search"
        placeholder="Search name or folder"
        aria-label="Search name or folder"
        class="h-8 w-64 rounded-lg bg-field px-3 text-xs text-title select-text placeholder:text-muted max-[1280px]:w-44"
      />
      <button
        v-for="chip in chips"
        :key="chip.value"
        type="button"
        class="h-7 cursor-pointer rounded-full border px-3 text-xs font-medium text-title"
        :class="filter === chip.value ? 'border-transparent bg-accent/30' : 'border-line'"
        :aria-pressed="filter === chip.value"
        @click="filter = chip.value"
      >
        {{ chip.label }} {{ formatCount(chip.count) }}
      </button>
      <p class="min-w-0 grow basis-0 truncate text-xs text-muted">Sort: biggest saving</p>
      <p class="truncate text-xs max-[1100px]:hidden">
        {{ sending ? 'Send' : 'Keep' }} rule: source order, clearest name, oldest
      </p>
      <ActionButton icon="list" @click="applying = true">Apply to all…</ActionButton>
    </div>

    <div
      v-if="applied"
      class="flex shrink-0 items-center gap-3 rounded-lg bg-accent/30 py-1 pr-1 pl-3"
    >
      <p role="status" class="min-w-0 grow text-xs text-title">{{ applied.text }}</p>
      <ActionButton icon="undo" @click="undoApply">Undo</ActionButton>
    </div>

    <div class="flex min-h-0 grow gap-2.5">
      <div
        v-bind="containerProps"
        class="w-[clamp(12rem,24%,17rem)] shrink-0 rounded-lg border border-line p-1.5"
      >
        <p v-if="!shown.length" class="p-2 text-xs text-muted">No group matches.</p>
        <ul v-bind="wrapperProps" aria-label="Duplicate groups">
          <li v-for="{ data: group } in list" :key="group.key" :style="{ height: `${ROW}px` }">
            <button
              type="button"
              class="flex h-17 w-full cursor-pointer items-center gap-2.5 rounded-lg px-1.5 text-left hover:bg-field"
              :class="{ 'bg-field': group.key === selected?.key }"
              :aria-pressed="group.key === selected?.key"
              :title="group.name"
              @click="pick(group)"
            >
              <span
                class="flex h-14 w-18 shrink-0 items-center justify-center overflow-hidden rounded-md bg-black/60"
              >
                <img
                  v-if="thumbnailOf(group)"
                  :src="thumbnailOf(group)!"
                  alt=""
                  class="size-full object-contain"
                />
                <AppIcon v-else :name="kinds.get(group.key)!" class="size-5 text-muted" />
              </span>
              <span class="min-w-0 grow">
                <span class="block truncate font-medium text-title">{{ group.name }}</span>
                <span class="line-clamp-2 text-xs text-muted">{{ describe(group) }}</span>
              </span>
            </button>
          </li>
        </ul>
      </div>

      <template v-if="selected">
        <section aria-label="Preview" class="flex min-w-0 grow flex-col gap-2">
          <DuplicatePreview v-if="current" :key="current.id" ref="preview" :media="current" />
          <p v-else class="flex grow items-center justify-center rounded-lg bg-black/60 text-muted">
            No preview for this group.
          </p>
          <p class="shrink-0 text-xs text-body">{{ about }}</p>
        </section>

        <section
          aria-label="Copies"
          class="flex w-[clamp(17rem,31%,21.5rem)] shrink-0 flex-col gap-2 overflow-y-auto *:shrink-0"
        >
          <p class="text-xs">{{ heading }}</p>
          <ul class="flex flex-col gap-2">
            <CopyCard
              v-for="(copy, at) in selected.copies"
              :key="copy.key"
              :flow="flow"
              :in-destination="selected.inDestination"
              :copy="copy"
              :place="ranked(copy.source)"
              :folder="folders[at]!"
              :fate="fateOf(selected, copy)"
              :last="!sending && kept.size === 1 && kept.has(copy.key)"
              :confirmed="selected.confirmed"
              @keep="keep(selected, copy.key, $event)"
              @send="send(copy.key)"
              @original="original(copy.key, $event)"
              @reveal="store.reveal(copy.key)"
            />
          </ul>
          <p v-if="sending" class="text-xs">
            The chosen copy goes to the destination. Keep original leaves a copy where it is.
          </p>
          <p v-else class="text-xs">
            Ticked copies are kept; one always stays ticked.
            <template v-if="selected.confirmed">
              This group frees {{ formatBytes(freedBy(selected)) }}.
            </template>
          </p>
          <p class="text-xs text-muted">
            ↑ ↓ group · 1 2 3 {{ sending ? 'send' : 'keep only' }} that copy ·
            {{ current?.kind === 'photo' ? '+ − zoom' : 'Space play' }}
          </p>
        </section>
      </template>
    </div>

    <ApplyToAll
      v-if="applying"
      :flow="flow"
      :groups="groups"
      @close="applying = false"
      @apply="apply"
    />
  </div>
</template>