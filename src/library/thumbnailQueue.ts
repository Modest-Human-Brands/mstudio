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
  let waiting: Item[] = []
  const active = new Set<string>()

  function next() {
    while (active.size < concurrency) {
      const item = waiting.shift()
      if (!item) return
      const key = thumbnailKey(item)
      active.add(key)
      void load(item.id)
        .catch(() => null)
        .then((url) => results.set(key, url))
        .finally(() => {
          active.delete(key)
          next()
        })
    }
  }

  return {
    /** Replaces the waiting list. Earlier items load first. */
    want(items: Item[]) {
      waiting = items.filter((item) => {
        const key = thumbnailKey(item)
        return !results.has(key) && !active.has(key)
      })
      next()
    },
  }
}