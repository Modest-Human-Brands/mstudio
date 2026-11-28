/**
 * What the viewer needs around the Video.js player: loading its parts, and
 * filling what its streaming engines leave out. HLS plays through hls.js and
 * DASH through dash.js.
 */

export type Engine = 'file' | 'hls' | 'dash'

export const MEDIA_TAGS: Record<Engine, string> = {
  file: 'video',
  hls: 'hlsjs-video',
  dash: 'dash-video',
}

export function engineFor(kind: 'video' | 'audio' | 'stream', mime?: string): Engine {
  if (kind !== 'stream') return 'file'
  return mime === 'application/dash+xml' ? 'dash' : 'hls'
}

/** The player's custom elements, loaded when first needed. */
export async function loadPlayer(engine: Engine) {
  await Promise.all([
    import('@videojs/html/video/player'),
    import('@videojs/html/video/neutral-skin'),
    engine === 'hls' && import('@videojs/html/media/hlsjs-video'),
    engine === 'dash' && import('@videojs/html/media/dash-video'),
  ])
}

export function streamSource(engine: 'hls' | 'dash', url: string, mime?: string) {
  // WebView2 can play some HLS itself, but then quality and audio can't be chosen.
  if (engine === 'hls') return { src: url, type: mime, preferPlayback: 'mse' }
  // Subtitles start off, as they do for HLS.
  return { src: url, engine: { dashJs: { streaming: { text: { defaultEnabled: false } } } } }
}

interface Rendition {
  width?: number
  height?: number
  bitrate?: number
}

/** The index of the sharpest rendition, by its shorter side and then bit rate. */
export function bestRendition(renditions: Rendition[]) {
  const side = ({ width, height }: Rendition) => Math.min(width ?? 0, height ?? 0)
  let best = 0
  renditions.forEach((rendition, index) => {
    const current = renditions[best]!
    const better =
      side(rendition) - side(current) || (rendition.bitrate ?? 0) - (current.bitrate ?? 0)
    if (better > 0) best = index
  })
  return best
}

export interface RenditionList extends ArrayLike<Rendition>, EventTarget {
  selectedIndex: number
}

/**
 * Starts a stream at its best quality. Files on this computer need no automatic
 * changes; "Auto" stays in the player's menu. `renditions` is called once the
 * engine has made its list.
 */
export function startAtBestQuality(renditions: () => RenditionList | undefined) {
  let chosen = false
  let waiting = false
  function choose(list: RenditionList) {
    waiting = false
    if (chosen || !list.length) return
    chosen = true
    if (list.length > 1) list.selectedIndex = bestRendition(Array.from(list))
  }
  // Renditions are added one by one, so the choice waits for the last of them.
  function later(list: RenditionList) {
    if (waiting) return
    waiting = true
    queueMicrotask(() => choose(list))
  }
  let watched: RenditionList | undefined
  return () => {
    const list = renditions()
    if (!list || list === watched) return
    watched = list
    list.addEventListener('addrendition', () => later(list))
    later(list)
  }
}

function languageName(code: string) {
  if (!code || code === 'und') return ''
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(code) ?? code
  } catch {
    return code
  }
}

interface DashAudio {
  index: number | null
  lang: string | null
  labels?: { text?: string }[]
}

/** Each audio track's name: its label or language, told apart when they match. */
export function audioNames(tracks: DashAudio[]) {
  const used = new Map<string, number>()
  return tracks.map((track, index) => {
    const name = track.labels?.[0]?.text || languageName(track.lang ?? '') || `Track ${index + 1}`
    const times = (used.get(name) ?? 0) + 1
    used.set(name, times)
    return times > 1 ? `${name} (${times})` : name
  })
}

interface AudioTrack {
  id?: string
  enabled: boolean
}

export interface DashMedia {
  engine: {
    on: (event: string, listener: () => void) => void
    getTracksFor: (type: 'audio') => DashAudio[]
    getCurrentTrackFor: (type: 'audio') => DashAudio | null
    setCurrentTrack: (track: DashAudio, noSettingsSave: boolean) => void
  }
  audioTracks: ArrayLike<AudioTrack> & EventTarget
  addAudioTrack: (kind: string, label: string, language: string) => AudioTrack
  removeAudioTrack: (track: AudioTrack) => void
}

/**
 * Video.js's DASH element lists no audio tracks, so its audio menu stays hidden.
 * This lists dash.js's tracks and passes the menu's choice back.
 */
export function bridgeDashAudio(media: DashMedia) {
  const { engine } = media
  let tracks: DashAudio[] = []
  const playing = () => {
    const current = engine.getCurrentTrackFor('audio')
    return tracks.findIndex((track) => track.index === current?.index)
  }

  engine.on('streamInitialized', () => {
    tracks = engine.getTracksFor('audio')
    for (const old of Array.from(media.audioTracks)) media.removeAudioTrack(old)
    const names = audioNames(tracks)
    const current = playing()
    tracks.forEach((track, index) => {
      const kind = index === current ? 'main' : 'alternative'
      const added = media.addAudioTrack(kind, names[index]!, track.lang ?? '')
      added.id = `${index}`
      added.enabled = index === current
    })
  })

  media.audioTracks.addEventListener('change', () => {
    const current = playing()
    const enabled = Array.from(media.audioTracks).filter((track) => track.enabled)
    const chosen = enabled.find((track) => Number(track.id) !== current)
    const track = chosen && tracks[Number(chosen.id)]
    if (!track) return
    for (const other of enabled) if (other !== chosen) other.enabled = false
    // Without this, dash.js would pick the same language in the next stream.
    engine.setCurrentTrack(track, true)
  })
}

/** What hls.js and dash.js call a file they could not read, and an unknown format. */
const MISSING = new Set<string | number>([
  'manifestLoadError',
  'levelLoadError',
  'fragLoadError',
  'audioTrackLoadError',
  'subtitleTrackLoadError',
  'keyLoadError',
  11,
  25,
  27,
  28,
])
const UNPLAYABLE = new Set<string | number>([
  'manifestIncompatibleCodecsError',
  'bufferIncompatibleCodecsError',
  'bufferAddCodecError',
  23,
  35,
])

/** A message for a failure, with the engine's own code for reference. */
export function playbackError(engine: Engine, code?: string | number) {
  if (engine === 'file') return "Windows can't play this file's format."
  let reason = 'The player could not read it.'
  if (code !== undefined && MISSING.has(code)) reason = 'A file its playlist names is missing.'
  else if (code !== undefined && UNPLAYABLE.has(code)) {
    reason = 'It uses a format this PC cannot play.'
  }
  return `This stream can't be played. ${reason}${code === undefined ? '' : ` (error ${code})`}`
}