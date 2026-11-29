/** The rate is taken from about this much recent work. */
const WINDOW = 30_000
/** Less than this is too little to judge by. */
const WARMUP = 3_000

export interface Sample {
  /** When, in milliseconds. */
  at: number
  done: number
}

/** Adds a sample, keeping the newest one that is older than the window. */
export function addSample(samples: Sample[], sample: Sample) {
  const first = samples.findIndex((old) => sample.at - old.at < WINDOW)
  const from = first < 0 ? samples.length - 1 : first - 1
  return [...samples.slice(Math.max(0, from)), sample]
}

/**
 * Work done each second up to now, or null while there is too little to say. It
 * keeps falling while nothing arrives, so a stall lengthens the estimate.
 */
export function rate(samples: Sample[], now: number) {
  const first = samples[0]
  const last = samples.at(-1)
  if (!first || !last) return null
  const span = now - first.at
  const moved = last.done - first.done
  return span >= WARMUP && moved > 0 ? (moved / span) * 1000 : null
}

/** Rounded, as it is only an estimate. */
export function timeLeft(seconds: number) {
  if (seconds < 60) return 'less than a minute left'
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return `about ${minutes} min left`
  const rest = minutes % 60
  return `about ${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ''} left`
}