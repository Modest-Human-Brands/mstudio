import { ref, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { useTimeoutFn } from '@vueuse/core'

import { addSample, type Sample } from '@/library/eta'
import * as api from '@/library/migration'

/** Large results take longer to load, so they are reloaded less often. */
const planDelay = (groups: number) => Math.max(2000, groups / 5)

/** One flow's choices, progress and results. */
const defineCheckStore = (flow: api.Flow) =>
  defineStore(flow, () => {
    const setup = shallowRef<api.Setup | null>(null)
    const progress = shallowRef<api.Progress | null>(null)
    const plan = shallowRef<api.Plan | null>(null)
    const error = ref<string | null>(null)
    /** Recent progress of the current step, for its time left. */
    const samples = shallowRef<Sample[]>([])

    /** Time spent paused, or in another step, says nothing about this one. */
    function measure(found: api.Progress) {
      const before = progress.value
      const running = found.status === 'checking' && !found.paused
      const same = before?.stage === found.stage && found.done >= before.done
      if (!running) samples.value = []
      else {
        const sample = { at: Date.now(), done: found.done }
        samples.value = same ? addSample(samples.value, sample) : [sample]
      }
    }

    let latest = 0
    let latestPlan = 0

    function report(problem: unknown) {
      error.value = String(problem)
    }

    async function load(withPlan: boolean) {
      const request = ++latest
      if (withPlan) latestPlan = request
      const found = await api.getProgress(flow, withPlan)
      // An older reply must not replace a newer one.
      if (withPlan ? request !== latestPlan : request !== latest) return
      if (withPlan) plan.value = found.plan
      else if (found.status === 'idle') plan.value = null
      if (request === latest) {
        measure(found)
        progress.value = found
      }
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
          await api.onChange(flow, () => handleChange().catch(report))
        }
        setup.value = await api.getSetup(flow)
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
        setup.value = await api.getSetup(flow)
        await load(withPlan)
      } catch (problem) {
        report(problem)
      }
    }

    /** A refusal is left to the destination dialog, which stays open to show it. */
    async function setDestination(id: string) {
      await api.setDestination(id)
      await act(async () => {})
    }

    function setSources(sources: api.SetupSource[]) {
      // The new order shows at once, so a dragged source does not jump back.
      if (setup.value) setup.value = { ...setup.value, sources }
      return act(() =>
        api.setSources(
          flow,
          sources.map((source) => source.id),
          sources.filter((source) => !source.included).map((source) => source.id),
        ),
      )
    }

    /**
     * Ticks show at once. The results are large, so they are changed here
     * rather than loaded again.
     */
    async function keepCopies(choices: string[][], cleared: string[] = []) {
      error.value = null
      const kept = new Set(choices.flat())
      const changed = new Set([...kept, ...cleared])
      const found = plan.value
      if (found) {
        plan.value = {
          ...found,
          groups: found.groups.map((group) => {
            if (!group.copies.some((copy) => changed.has(copy.key))) return group
            return {
              ...group,
              copies: group.copies.map((copy) => ({ ...copy, kept: kept.has(copy.key) })),
            }
          }),
        }
      }
      try {
        await api.keepCopies(choices, cleared)
      } catch (problem) {
        report(problem)
        await load(true).catch(report)
      }
    }

    return {
      keepCopies,
      setup,
      progress,
      plan,
      error,
      samples,
      open,
      setDestination,
      setSources,
      start: () => act(() => api.start(flow)),
      stop: () => act(() => api.stop(flow)),
      setPaused: (paused: boolean) => act(() => api.setPaused(flow, paused), false),
      chooseCopies: (chosen: string[], cleared: string[] = []) =>
        act(() => api.chooseCopies(chosen, cleared)),
      keep: (key: string, kept: boolean) => act(() => api.keepCopy(key, kept)),
      reveal: (key: string) => api.revealCopy(flow, key).catch(report),
    }
  })

export const useDuplicatesStore = defineCheckStore('duplicates')
export const useMigrationStore = defineCheckStore('migration')

export const useCheckStore = (flow: api.Flow) =>
  flow === 'duplicates' ? useDuplicatesStore() : useMigrationStore()