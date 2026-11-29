import { describe, it, expect } from 'vite-plus/test'

import { addSample, rate, timeLeft, type Sample } from '../eta'

describe('time left', () => {
  it('waits for enough to judge by, and slows while nothing arrives', () => {
    const samples = [
      { at: 0, done: 0 },
      { at: 2000, done: 20 },
    ]

    expect(rate(samples, 2000)).toBeNull()
    expect(rate(samples, 4000)).toBe(5)
    expect(rate(samples, 10_000)).toBe(2)
    expect(rate([{ at: 0, done: 5 }], 10_000)).toBeNull()
  })

  it('judges by recent work', () => {
    let samples: Sample[] = []
    // A fast start, such as results remembered from before, then a steady pace.
    samples = addSample(samples, { at: 0, done: 0 })
    for (let second = 1; second <= 90; second++) {
      samples = addSample(samples, { at: second * 1000, done: 1000 + second })
    }

    expect(rate(samples, 90_000)).toBe(1)
    expect(samples.length).toBeLessThan(35)
  })

  it('rounds, as it is an estimate', () => {
    expect(timeLeft(20)).toBe('less than a minute left')
    expect(timeLeft(350)).toBe('about 6 min left')
    expect(timeLeft(9600)).toBe('about 2 h 40 min left')
    expect(timeLeft(7200)).toBe('about 2 h left')
  })
})