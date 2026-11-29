import { formatAmount } from './format'
import type { Preview, Tally } from './removal'

export interface Row {
  label: string
  value: string
  warning?: boolean
}

const list = new Intl.ListFormat('en-US')
const filesOn = ({ files, places }: Tally) =>
  `${formatAmount(files, 'file')} on ${list.format(places)}`

/** What removing would do with the files, by the kind of drive they are on. */
export function reachRows({
  recycle,
  network,
  removable,
}: Pick<Preview, 'recycle' | 'network' | 'removable'>): Row[] {
  const rows: (Row & { tally: Tally })[] = [
    { label: 'To the Recycle Bin, if the drive has one', tally: recycle, value: '' },
    { label: 'Deleted permanently (no Recycle Bin)', tally: network, value: '', warning: true },
    {
      label: 'USB and SD cards: may be deleted permanently',
      tally: removable,
      value: '',
      warning: true,
    },
  ]
  return rows
    .filter(({ tally }) => tally.files)
    .map(({ label, tally, warning }) => ({ label, value: filesOn(tally), warning }))
}