import { computed, ref, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { useIntervalFn } from '@vueuse/core'

import * as api from '@/library/api'
import { estimate, shortTimeLeft } from '@/library/connections'

/** Tests of the paths to the sources. They go on if the user leaves the screen. */
export const useConnectionsStore = defineStore('connections', () => {
  const connections = shallowRef(new Map<number, api.Connection>())
  /** The source chosen on the screen. */
  const selected = ref<number | null>(null)
  /** The sources of the running test, and the one being tested. */
  const queue = ref<number[]>([])
  const at = ref(0)
  const progress = shallowRef<api.TestProgress | null>(null)
  const error = ref<string | null>(null)
  const cancelling = ref(false)

  const now = ref(Date.now())
  const clock = useIntervalFn(() => (now.value = Date.now()), 500, { immediate: false })
  const started = ref(0)
  const sourceStarted = ref(0)

  const testing = computed(() => queue.value[at.value] ?? null)

  /** How far the current source's file has been read, from 0 to 1. */
  const read = computed(() => {
    const found = progress.value
    return found && found.id === testing.value && found.total ? found.done / found.total : 0
  })

  function left(fraction: number, since: number) {
    const seconds = estimate(fraction, now.value - since)
    return seconds === null ? 'estimating time left' : shortTimeLeft(seconds)
  }

  const sourceLeft = computed(() => left(read.value, sourceStarted.value))
  /** All the queued sources together. */
  const overall = computed(() => {
    const fraction = queue.value.length ? (at.value + read.value) / queue.value.length : 0
    return { fraction, left: left(fraction, started.value) }
  })

  async function refresh() {
    try {
      const found = (await api.getConnections()) ?? []
      connections.value = new Map(found.map((connection) => [connection.id, connection]))
    } catch (reason) {
      error.value = String(reason)
    }
  }

  let listening: Promise<unknown> | null = null

  /** Tests the sources one after another, so they do not share the time. */
  async function test(ids: number[]) {
    if (queue.value.length || !ids.length) return
    queue.value = ids
    at.value = 0
    error.value = null
    cancelling.value = false
    now.value = started.value = Date.now()
    clock.resume()
    try {
      listening ??= api.onTestProgress((found) => (progress.value = found))
      await listening
      for (; at.value < ids.length && !cancelling.value; at.value++) {
        progress.value = null
        sourceStarted.value = Date.now()
        try {
          const result = await api.testConnection(ids[at.value]!)
          if (!result) break
        } catch (reason) {
          // One source that cannot be tested must not hide the others.
          error.value = String(reason)
        }
        await refresh()
      }
    } catch (reason) {
      error.value = String(reason)
    } finally {
      clock.pause()
      now.value = Date.now()
      queue.value = []
      at.value = 0
      progress.value = null
      cancelling.value = false
    }
  }

  async function cancel() {
    cancelling.value = true
    try {
      await api.cancelTest()
    } catch (reason) {
      error.value = String(reason)
    }
  }

  return {
    connections,
    selected,
    queue,
    at,
    testing,
    progress,
    read,
    sourceLeft,
    overall,
    error,
    cancelling,
    now,
    refresh,
    test,
    cancel,
  }
})