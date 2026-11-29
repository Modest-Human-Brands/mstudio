const VIDEOS = /\.(mp4|mov|m4v|mkv|webm|avi|ts|m4s|m3u8|mpd|cmfv)$/i
const SOUNDS = /\.(mp3|m4a|aac|wav|flac|ogg|opus|cmfa)$/i

/** An icon for a file that is only known by its name. */
export const iconOf = (name: string) =>
  VIDEOS.test(name) ? 'video' : SOUNDS.test(name) ? 'audio' : 'photo'