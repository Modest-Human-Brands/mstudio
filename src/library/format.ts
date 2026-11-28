const count = new Intl.NumberFormat('en-US')

export const formatCount = (value: number) => count.format(value)

/** Uses 1024-based units, as Windows does. */
export function formatBytes(bytes: number) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit++
  }
  const digits = unit === 0 || value >= 10 ? 0 : 1
  return `${value.toFixed(digits)} ${units[unit]}`
}

/** The shorter side, as in "2160p". */
export const resolutionLabel = (width: number, height: number) => `${Math.min(width, height)}p`

const RATIOS: [number, number][] = [
  [1, 1],
  [5, 4],
  [4, 3],
  [3, 2],
  [16, 10],
  [16, 9],
  [21, 9],
]

/** The nearest common ratio, or a decimal such as "2.39:1". */
export function ratioLabel(width: number, height: number) {
  const long = Math.max(width, height)
  const short = Math.min(width, height)
  const portrait = height > width
  for (const [a, b] of RATIOS) {
    if (Math.abs(long / short - a / b) / (a / b) < 0.01) {
      return portrait ? `${b}:${a}` : `${a}:${b}`
    }
  }
  const value = (long / short).toFixed(2)
  return portrait ? `1:${value}` : `${value}:1`
}