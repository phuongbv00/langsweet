import type { Rect } from "@/lib/ipc"

/**
 * Removes the original text inside `rect` of `target`, reading from the untouched `source`
 * (both full-image RGBA buffers of the same size): every pixel is a blend of the pixels just
 * outside the box on its row and column, weighted by closeness. Borders, pills and gradients
 * around the text continue through the hole instead of being covered by a flat patch.
 * Pixels in `text` (see `textMask`) are other lines' glyphs, not background: the sampling goes on
 * beyond them, else tightly set lines would streak into each other.
 */
export function erase(source: ImageData, target: ImageData, rect: Rect, text: Uint8Array) {
  const { width, height } = source
  const x0 = Math.max(0, Math.floor(rect.x))
  const y0 = Math.max(0, Math.floor(rect.y))
  const x1 = Math.min(width, Math.ceil(rect.x + rect.width))
  const y1 = Math.min(height, Math.ceil(rect.y + rect.height))
  if (x1 <= x0 || y1 <= y0) return
  const src = source.data
  const dst = target.data

  // Edge colours, going outward from (x, y): the median of the first three pixels, so one stray
  // pixel (a dot, a thin line) does not streak through the fill, and how far away they are.
  // null when only text or the end of the image is there.
  type Edge = { color: number[]; distance: number } | null
  const sample = (x: number, y: number, dx: number, dy: number): Edge => {
    let distance = 0
    while (x >= 0 && y >= 0 && x < width && y < height && text[y * width + x]) {
      x += dx
      y += dy
      distance++
    }
    const picked: number[][] = []
    for (let i = 0; i < 3 && x >= 0 && y >= 0 && x < width && y < height && !text[y * width + x]; i++) {
      const o = (y * width + x) * 4
      picked.push([src[o], src[o + 1], src[o + 2]])
      x += dx
      y += dy
    }
    if (picked.length === 0) return null
    const color = [0, 1, 2].map((c) => picked.map((p) => p[c]).sort((a, b) => a - b)[Math.floor(picked.length / 2)])
    return { color, distance }
  }
  const left: Edge[] = []
  const right: Edge[] = []
  for (let y = y0; y < y1; y++) {
    left.push(sample(x0 - 1, y, -1, 0))
    right.push(sample(x1, y, 1, 0))
  }
  const top: Edge[] = []
  const bottom: Edge[] = []
  for (let x = x0; x < x1; x++) {
    top.push(sample(x, y0 - 1, 0, -1))
    bottom.push(sample(x, y1, 0, 1))
  }

  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const sides: [Edge, number][] = [
        [left[y - y0], x - x0 + 1],
        [right[y - y0], x1 - x],
        [top[x - x0], y - y0 + 1],
        [bottom[x - x0], y1 - y],
      ]
      let r = 0
      let g = 0
      let b = 0
      let total = 0
      for (const [edge, near] of sides) {
        if (!edge) continue
        const weight = 1 / (near + edge.distance)
        r += edge.color[0] * weight
        g += edge.color[1] * weight
        b += edge.color[2] * weight
        total += weight
      }
      if (total === 0) continue
      const o = (y * width + x) * 4
      dst[o] = r / total
      dst[o + 1] = g / total
      dst[o + 2] = b / total
      dst[o + 3] = 255
    }
  }
}

/** One byte per pixel, 1 where one of `rects` (lines of text) is. */
export function textMask(width: number, height: number, rects: Rect[]): Uint8Array {
  const mask = new Uint8Array(width * height)
  for (const rect of rects) {
    const x0 = Math.max(0, Math.floor(rect.x))
    const x1 = Math.min(width, Math.ceil(rect.x + rect.width))
    const y1 = Math.min(height, Math.ceil(rect.y + rect.height))
    for (let y = Math.max(0, Math.floor(rect.y)); y < y1; y++) mask.fill(1, y * width + x0, y * width + Math.max(x0, x1))
  }
  return mask
}

/** Puts the untouched pixels of `rect` back. */
export function restore(source: ImageData, target: ImageData, rect: Rect) {
  const { width, height } = source
  const x0 = Math.max(0, Math.floor(rect.x))
  const y0 = Math.max(0, Math.floor(rect.y))
  const x1 = Math.min(width, Math.ceil(rect.x + rect.width))
  const y1 = Math.min(height, Math.ceil(rect.y + rect.height))
  for (let y = y0; y < y1; y++) {
    const start = (y * width + x0) * 4
    target.data.set(source.data.subarray(start, start + (x1 - x0) * 4), start)
  }
}

/** A line box grown just enough to take the glyphs' anti-aliased edges with it. */
export function erasePadding(lineHeight: number) {
  return Math.max(1, Math.round(lineHeight * 0.12)) + 1
}
