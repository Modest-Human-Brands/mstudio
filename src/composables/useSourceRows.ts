/** A flow's sources, in the user's order, with what each one holds. */
import { computed } from 'vue'

import type { Flow, SetupSource } from '@/library/migration'
import type { Source } from '@/library/api'
import { formatBytes, formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import { useCheckStore } from '@/stores/migration'

export interface SourceRow {
  choice: SetupSource
  source: Source
}

export function useSourceRows(flow: Flow) {
  const library = useLibraryStore()
  const store = useCheckStore(flow)

  const rows = computed<SourceRow[]>(() =>
    (store.setup?.sources ?? []).flatMap((choice) => {
      const source = library.sources.find((item) => item.id === choice.id)
      return source ? [{ choice, source }] : []
    }),
  )

  const used = ({ choice }: SourceRow) => choice.included && !choice.insideDestination

  const sizes = computed(() => {
    const found = new Map<number, number>()
    for (const item of library.media) {
      found.set(item.source, (found.get(item.source) ?? 0) + item.size)
    }
    return found
  })

  function note({ choice, source }: SourceRow) {
    if (choice.insideDestination) return 'Inside the destination'
    if (!source.online) {
      return flow === 'duplicates' ? 'Offline · only what was read before is compared' : 'Offline'
    }
    if (library.scanning.includes(source.id)) return 'Still scanning'
    const size = sizes.value.get(source.id)
    return `${formatCount(source.count)} items${size ? ` · ${formatBytes(size)}` : ''}`
  }

  return { rows, used, sizes, note }
}