/** What to call the source a file is on. */
import { formatRank, sourceName } from '@/library/format'
import type { Flow } from '@/library/migration'
import { useLibraryStore } from '@/stores/library'
import { useCheckStore } from '@/stores/migration'

export function useSourceLabels(flow: Flow) {
  const library = useLibraryStore()
  const store = useCheckStore(flow)

  /** Null is a migration's destination. */
  function place(id: number | null) {
    if (id === null) return 'Destination'
    const source = library.sources.find((item) => item.id === id)
    return source ? sourceName(source) : 'Removed source'
  }

  /** The source's name and its place in the user's order. */
  function ranked(id: number | null) {
    const at = store.setup?.sources.findIndex((choice) => choice.id === id) ?? -1
    return at < 0 ? place(id) : `${place(id)} · ${formatRank(at + 1)}`
  }

  return { place, ranked }
}