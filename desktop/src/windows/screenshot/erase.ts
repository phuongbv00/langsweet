import type { Rect } from "@/lib/ipc"

/**
 * Removes the original text inside `rect` of `target`, reading from the untouched `source`
 * (both full-image RGBA buffers of the same size): every pixel is a blend of the pixels just
 * outside the box on its row and column, weighted by closeness. Borders, pills and gradients
 * around the text continue through the hole instead of being covered by a flat patch.
 */
export function erase(source: ImageData, target: ImageData, rect: Rect) {
  const { width, height } = source
  const x0 = Math.max(0, Math.floor(rect.x))
  const y0 = Math.max(0, Math.floor(rect.y))
  const x1 = Math.min(width, Math.ceil(rect.x + rect.width))
  const y1 = Math.min(height, Math.ceil(rect.y + rect.height))
  if (x1 <= x0 || y1 <= y0) return
  const src = source.data
  const dst = target.data

  // Edge colours: the median of three pixels going outward, so one stray pixel (a glyph of
  // the next line, a dot) does not streak through the fill. null outside the image.
  const sample = (xs: number[], ys: number[]): number[] | null => {
    const picked: number[][] = []
    for (let i = 0; i < xs.length; i++) {
      const x = xs[i]
      const y = ys[i]
      if (x < 0 || y < 0 || x >= width || y >= height) continue
      const o = (y * width + x) * 4
      picked.push([src[o], src[o + 1], src[o + 2]])
    }
    if (picked.length === 0) return null
    return [0, 1, 2].map((c) => picked.map((p) => p[c]).sort((a, b) => a - b)[Math.floor(picked.length / 2)])
  }
  const left: (number[] | null)[] = []
  const right: (number[] | null)[] = []
  for (let y = y0; y < y1; y++) {
    left.push(sample([x0 - 1, x0 - 2, x0 - 3], [y, y, y]))
    right.push(sample([x1, x1 + 1, x1 + 2], [y, y, y]))
  }
  const top: (number[] | null)[] = []
  const bottom: (number[] | null)[] = []
  for (let x = x0; x < x1; x++) {
    top.push(sample([x, x, x], [y0 - 1, y0 - 2, y0 - 3]))
    bottom.push(sample([x, x, x], [y1, y1 + 1, y1 + 2]))
  }

  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const sides: [number[] | null, number][] = [
        [left[y - y0], 1 / (x - x0 + 1)],
        [right[y - y0], 1 / (x1 - x)],
        [top[x - x0], 1 / (y - y0 + 1)],
        [bottom[x - x0], 1 / (y1 - y)],
      ]
      let r = 0
      let g = 0
      let b = 0
      let total = 0
      for (const [color, weight] of sides) {
        if (!color) continue
        r += color[0] * weight
        g += color[1] * weight
        b += color[2] * weight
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
