import { ref, shallowRef } from 'vue'
import { defineStore } from 'pinia'

import { addSample, type Sample } from '@/library/eta'
import * as api from '@/library/removal'

export const useRemovalStore = defineStore('removal', () => {
  const view = shallowRef<api.Removal | null>(null)
  /** Set while the user is asked to confirm. */
  const preview = shallowRef<api.Preview | null>(null)
  const error = ref<string | null>(null)
  /** A command is on its way, so it is not sent twice. */
  const busy = ref(false)
  /** The window was asked to close during a removal. */
  const closeAsked = ref(false)
  /** MStudio closes once the copy it is on is done. */
  const quitting = ref(false)
  /** Recent progress, for the time left. */
  const samples = shallowRef<Sample[]>([])

  function measure(found: api.Removal) {
    if (found.status !== 'removing' || found.paused) samples.value = []
    else {
      const sample = { at: Date.now(), done: found.done }
      const same = view.value?.status === 'removing' && found.done >= view.value.done
      samples.value = same ? addSample(samples.value, sample) : [sample]
    }
  }

  let latest = 0
  async function load() {
    const request = ++latest
    const found = await api.getRemoval()
    // An older reply must not replace a newer one.
    if (request !== latest || !found) return
    measure(found)
    view.value = found
  }

  function report(problem: unknown) {
    error.value = String(problem)
  }

  let listening = false
  async function open() {
    try {
      if (!listening) {
        listening = true
        await api.onChange(() => load().catch(report))
        await api.onCloseAsked(() => (closeAsked.value = true))
      }
      await load()
    } catch (problem) {
      report(problem)
    }
  }

  /** Runs one command at a time, then shows what it changed. */
  async function act(command: () => Promise<void>) {
    if (busy.value) return
    busy.value = true
    error.value = null
    try {
      await command()
      await load()
    } catch (problem) {
      report(problem)
    } finally {
      busy.value = false
    }
  }

  return {
    view,
    preview,
    error,
    busy,
    samples,
    closeAsked,
    quitting,
    open,
    resume: () => act(api.resume),
    end: () => act(api.end),
    keepRemoving: () => (closeAsked.value = false),
    quit: async () => {
      quitting.value = true
      try {
        await api.quit()
      } catch (problem) {
        quitting.value = false
        closeAsked.value = false
        report(problem)
      }
    },
    review: () =>
      act(async () => {
        preview.value = await api.getPreview()
      }),
    cancel: () => (preview.value = null),
    confirm: () =>
      act(async () => {
        const token = preview.value?.token
        preview.value = null
        if (token) await api.start(token)
      }),
    retry: (ids: number[] | null) => act(() => api.retry(ids)),
    setPaused: (paused: boolean) => act(() => api.setPaused(paused)),
    stop: () => act(api.stop),
    close: () => act(api.close),
  }
})