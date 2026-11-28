import { ref, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { useTimeoutFn } from '@vueuse/core'

import * as api from '@/library/migration'

/** Large results take longer to load, so they are reloaded less often. */
const planDelay = (groups: number) => Math.max(2000, groups / 5)

export const useMigrationStore = defineStore('migration', () => {
  const setup = shallowRef<api.Setup | null>(null)
  const progress = shallowRef<api.Progress | null>(null)
  const plan = shallowRef<api.Plan | null>(null)
  const error = ref<string | null>(null)

  let latest = 0
  let latestPlan = 0

  function report(problem: unknown) {
    error.value = String(problem)
  }

  async function load(withPlan: boolean) {
    const request = ++latest
    if (withPlan) latestPlan = request
    const found = await api.getProgress(withPlan)
    // An older reply must not replace a newer one.
    if (withPlan ? request !== latestPlan : request !== latest) return
    if (withPlan) plan.value = found.plan
    else if (found.status === 'idle') plan.value = null
    if (request === latest) progress.value = found
  }

  const reload = useTimeoutFn(
    () => load(true).catch(report),
    () => planDelay(plan.value?.groups.length ?? 0),
    { immediate: false },
  )

  async function handleChange() {
    const before = progress.value
    await load(false)
    const now = progress.value
    // A new stage or an end has results to show at once.
    if (now?.status !== before?.status || now?.stage !== before?.stage) {
      reload.stop()
      await load(true)
    } else if (now?.status === 'checking' && !reload.isPending.value) {
      reload.start()
    }
  }

  let listening = false
  /** Called each time the screen opens, as the sources may have changed. */
  async function open() {
    try {
      if (!listening) {
        listening = true
        await api.onChange(() => handleChange().catch(report))
      }
      setup.value = await api.getSetup()
      await load(true)
    } catch (problem) {
      report(problem)
    }
  }

  /** Runs a command, then shows what it changed. */
  async function act(command: () => Promise<void>, withPlan = true) {
    error.value = null
    try {
      await command()
      setup.value = await api.getSetup()
      await load(withPlan)
    } catch (problem) {
      report(problem)
    }
  }

  return {
    setup,
    progress,
    plan,
    error,
    open,
    pickDestination: () => act(api.pickDestination),
    setSources: (sources: api.SetupSource[]) =>
      act(() =>
        api.setSources(
          sources.map((source) => source.id),
          sources.filter((source) => !source.included).map((source) => source.id),
        ),
      ),
    start: () => act(api.start),
    stop: () => act(api.stop),
    setPaused: (paused: boolean) => act(() => api.setPaused(paused), false),
    choose: (key: string) => act(() => api.chooseCopy(key)),
    keep: (key: string, kept: boolean) => act(() => api.keepCopy(key, kept)),
    reveal: (key: string) => api.revealCopy(key).catch(report),
  }
})