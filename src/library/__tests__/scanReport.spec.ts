import { describe, it, expect } from 'vite-plus/test'

import { describeScan } from '../scanReport'

describe('scan report', () => {
  it('says where the time went, listing only the kinds that were read', () => {
    const none = { count: 0, time: 0 }
    const text = describeScan('share', 1200, {
      total: 125_000,
      folders: 80,
      listing: 65_000,
      details: 50_000,
      photos: { count: 1000, time: 90_000 },
      videos: none,
      sounds: none,
      streamFiles: none,
      database: 500,
      grouping: 4_000,
    })

    expect(text).toContain('Total 2 min 05 s · 1,200 media files · 80 folders')
    expect(text).toContain('Listing folders: 1 min 05 s')
    expect(text).toContain('Photos: 1,000, 90 ms each')
    expect(text).not.toContain('Videos')
    expect(text).toContain('Library database: 500 ms')
    expect(text).toContain('Other: 5.5 s')
  })
})