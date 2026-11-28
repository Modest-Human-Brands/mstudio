import PQueue from 'p-queue'

interface Item {
  id: number
  version: number
}

export const thumbnailKey = ({ id, version }: Item) => `${id}:${version}`

/**
 * Loads thumbnails a few at a time. Only what is currently wanted is waiting,
 * so scrolling never leaves a backlog of off-screen work.
 */
export function createThumbnailQueue(
  load: (id: number) => Promise<string | null>,
  results: Map<string, string | null>,
  concurrency = 4,
) {
  const queue = new PQueue({ concurrency })
  const active = new Set<string>()

  return {
    /** Replaces the waiting list. Earlier items load first. */
    want(items: Item[]) {
      queue.clear()
      for (const item of items) {
        const key = thumbnailKey(item)
        if (results.has(key) || active.has(key)) continue
        void queue.add(async () => {
          // The same item may have been listed twice.
          if (results.has(key) || active.has(key)) return
          active.add(key)
          try {
            results.set(key, await load(item.id).catch(() => null))
          } finally {
            active.delete(key)
          }
        })
      }
    },
  }
}