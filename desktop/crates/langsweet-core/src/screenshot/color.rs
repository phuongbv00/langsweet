//! Picks the colours used to paint a translated block over the screenshot: the background
//! (to hide the original text) and the text colour.

use super::Rect;

pub type Rgb = [u8; 3];

/// A borrowed RGBA8 image.
pub struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

impl Pixels<'_> {
    fn get(&self, x: i64, y: i64) -> Option<Rgb> {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba.get(i..i + 3).map(|p| [p[0], p[1], p[2]])
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockColors {
    pub background: Rgb,
    pub foreground: Rgb,
    /// Share of the box covered by glyph pixels: higher for bold text.
    pub ink: f32,
}

/// Background = median of a ring of pixels just outside `rect`; text = the average of the
/// pixels inside that differ most from it (the glyphs). If the two end up too close, the
/// text falls back to black or white for legibility.
pub fn block_colors(pixels: &Pixels, rect: &Rect, padding: f32) -> BlockColors {
    let background = median(&ring(pixels, rect, padding)).unwrap_or([255, 255, 255]);

    let mut inside: Vec<(u32, Rgb)> = Vec::new();
    let step = ((rect.width * rect.height / 4000.0).sqrt().floor() as i64).max(1);
    let (x0, y0) = (rect.x.floor() as i64, rect.y.floor() as i64);
    let (x1, y1) = (rect.right().ceil() as i64, rect.bottom().ceil() as i64);
    for y in (y0..y1).step_by(step as usize) {
        for x in (x0..x1).step_by(step as usize) {
            if let Some(p) = pixels.get(x, y) {
                inside.push((distance(p, background), p));
            }
        }
    }
    inside.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
    let glyphs: Vec<Rgb> = inside.iter().take((inside.len() / 10).max(1)).filter(|(d, _)| *d > 40).map(|(_, p)| *p).collect();

    let foreground = match average(&glyphs) {
        Some(fg) if distance(fg, background) > 90 => fg,
        _ => contrasting(background),
    };
    let threshold = distance(foreground, background) / 2;
    let ink = if inside.is_empty() {
        0.0
    } else {
        inside.iter().filter(|(d, _)| *d > threshold).count() as f32 / inside.len() as f32
    };
    BlockColors { background, foreground, ink }
}

/// For each pixel column of `rect` (from `rect.x.floor()`), whether it holds glyph pixels.
pub fn ink_columns(pixels: &Pixels, rect: &Rect) -> Vec<bool> {
    let colors = block_colors(pixels, rect, (rect.height * 0.25).max(2.0));
    let threshold = (distance(colors.foreground, colors.background) / 2).max(40);
    let (x0, x1) = (rect.x.floor() as i64, rect.right().ceil() as i64);
    let (y0, y1) = (rect.y.floor() as i64, rect.bottom().ceil() as i64);
    (x0..x1)
        .map(|x| (y0..y1).any(|y| pixels.get(x, y).is_some_and(|p| distance(p, colors.background) > threshold)))
        .collect()
}

/// The box of the glyph pixels inside `rect`: OCR boxes are loose and uneven, the ink is
/// what the eye sees (its size, its centre). `None` if nothing stands out.
pub fn ink_bounds(pixels: &Pixels, rect: &Rect) -> Option<Rect> {
    let colors = block_colors(pixels, rect, (rect.height * 0.25).max(2.0));
    let threshold = (distance(colors.foreground, colors.background) / 2).max(40);
    let (x0, x1) = (rect.x.floor() as i64, rect.right().ceil() as i64);
    let (y0, y1) = (rect.y.floor() as i64, rect.bottom().ceil() as i64);
    let (mut left, mut right, mut top, mut bottom) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
    for y in y0..y1 {
        for x in x0..x1 {
            if pixels.get(x, y).is_some_and(|p| distance(p, colors.background) > threshold) {
                (left, right, top, bottom) = (left.min(x), right.max(x), top.min(y), bottom.max(y));
            }
        }
    }
    (left <= right).then(|| Rect::new(left as f32, top as f32, (right - left + 1) as f32, (bottom - top + 1) as f32))
}

/// Whether something is drawn between two stacked lines (a border, a divider, the edge of
/// a box): a row of the gap, across their shared width, that is mostly not background.
pub fn separated(pixels: &Pixels, upper: &Rect, lower: &Rect) -> bool {
    let (x0, x1) = (upper.x.max(lower.x).ceil() as i64, upper.right().min(lower.right()).floor() as i64);
    let (y0, y1) = (upper.bottom().ceil() as i64 + 1, lower.y.floor() as i64 - 1);
    if x1 - x0 < 4 || y1 <= y0 {
        return false;
    }
    let background = median(&ring(pixels, upper, (upper.height * 0.25).max(2.0))).unwrap_or([255, 255, 255]);
    (y0..y1).any(|y| {
        let off = (x0..x1).filter(|&x| pixels.get(x, y).is_some_and(|p| distance(p, background) > 40)).count();
        off as f32 > 0.6 * (x1 - x0) as f32
    })
}

/// The plain background around a block that a longer translation may use: how far it
/// extends left and right (along the block's rows) and down (along its columns) before
/// the first pixel that is not background (an icon, a border, other text).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreeSpace {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Farthest a block may grow: sideways, this many line heights; down, this many.
const MAX_SIDEWAYS: f32 = 40.0;
const MAX_DOWN: f32 = 3.0;
/// Pixels this far from the background count as something drawn.
const DRAWN: u32 = 60;

pub fn free_space(pixels: &Pixels, rect: &Rect, background: Rgb, line_height: f32) -> FreeSpace {
    let pad = (line_height * 0.2).max(2.0);
    let margin = line_height * 0.25;
    let (y0, y1) = (rect.y.floor() as i64, rect.bottom().ceil() as i64);
    let (x0, x1) = (rect.x.floor() as i64, rect.right().ceil() as i64);
    let drawn = |x: i64, y: i64| pixels.get(x, y).is_some_and(|p| distance(p, background) > DRAWN);
    let column_clear = |x: i64| (y0..y1).all(|y| !drawn(x, y));
    let row_clear = |y: i64| (x0..x1).all(|x| !drawn(x, y));
    let reach = (MAX_SIDEWAYS * line_height) as i64;

    let start = (rect.right() + pad).ceil() as i64;
    let end = (start + reach).min(pixels.width as i64);
    let right = (start..end).find(|&x| !column_clear(x)).map_or(end as f32, |x| x as f32 - margin);

    let start = (rect.x - pad).floor() as i64;
    let end = (start - reach).max(0);
    let left = (end..=start).rev().find(|&x| !column_clear(x)).map_or(end as f32, |x| x as f32 + 1.0 + margin);

    let start = (rect.bottom() + pad).ceil() as i64;
    let end = (start + (MAX_DOWN * line_height) as i64).min(pixels.height as i64);
    let bottom = (start..end).find(|&y| !row_clear(y)).map_or(end as f32, |y| y as f32 - margin);

    FreeSpace { left: left.min(rect.x), right: right.max(rect.right()), bottom: bottom.max(rect.bottom()) }
}

fn ring(pixels: &Pixels, rect: &Rect, padding: f32) -> Vec<Rgb> {
    let x0 = (rect.x - padding).floor() as i64;
    let y0 = (rect.y - padding).floor() as i64;
    let x1 = (rect.right() + padding).ceil() as i64;
    let y1 = (rect.bottom() + padding).ceil() as i64;
    let step = (((x1 - x0) + (y1 - y0)) / 200).max(1) as usize;
    let mut samples = Vec::new();
    for x in (x0..=x1).step_by(step) {
        samples.extend(pixels.get(x, y0));
        samples.extend(pixels.get(x, y1));
    }
    for y in (y0..=y1).step_by(step) {
        samples.extend(pixels.get(x0, y));
        samples.extend(pixels.get(x1, y));
    }
    samples
}

fn median(samples: &[Rgb]) -> Option<Rgb> {
    if samples.is_empty() {
        return None;
    }
    let mut out = [0u8; 3];
    for (c, slot) in out.iter_mut().enumerate() {
        let mut channel: Vec<u8> = samples.iter().map(|p| p[c]).collect();
        channel.sort_unstable();
        *slot = channel[channel.len() / 2];
    }
    Some(out)
}

fn average(samples: &[Rgb]) -> Option<Rgb> {
    if samples.is_empty() {
        return None;
    }
    let mut sum = [0u32; 3];
    for p in samples {
        for c in 0..3 {
            sum[c] += p[c] as u32;
        }
    }
    let n = samples.len() as u32;
    Some([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8])
}

/// Manhattan distance in RGB, 0..=765.
fn distance(a: Rgb, b: Rgb) -> u32 {
    (0..3).map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs()).sum()
}

fn contrasting(background: Rgb) -> Rgb {
    let luminance = 0.299 * background[0] as f32 + 0.587 * background[1] as f32 + 0.114 * background[2] as f32;
    if luminance > 140.0 { [17, 17, 17] } else { [245, 245, 245] }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w`×`h` image filled with `bg`, with a `fg` bar at rows 4..6 between columns 4..16.
    fn image(w: u32, h: u32, bg: Rgb, fg: Rgb) -> Vec<u8> {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = if (4..6).contains(&y) && (4..16).contains(&x) { fg } else { bg };
                data.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        data
    }

    #[test]
    fn finds_background_and_text() {
        let data = image(20, 10, [30, 40, 200], [250, 250, 250]);
        let pixels = Pixels { width: 20, height: 10, rgba: &data };
        let colors = block_colors(&pixels, &Rect::new(4.0, 3.0, 12.0, 4.0), 1.0);
        assert_eq!(colors.background, [30, 40, 200]);
        assert_eq!(colors.foreground, [250, 250, 250]);
        // The bar covers 2 of the 4 rows of the box.
        assert!((colors.ink - 0.5).abs() < 0.01, "{}", colors.ink);
    }

    #[test]
    fn low_contrast_falls_back_to_black_or_white() {
        let data = image(20, 10, [240, 240, 240], [230, 230, 230]);
        let pixels = Pixels { width: 20, height: 10, rgba: &data };
        let colors = block_colors(&pixels, &Rect::new(4.0, 3.0, 12.0, 4.0), 1.0);
        assert_eq!(colors.foreground, [17, 17, 17]);
    }

    #[test]
    fn finds_ink_columns_and_separators() {
        // Text bar at rows 4..6, columns 4..16 (see `image`).
        let rgba = image(40, 30, [255, 255, 255], [0, 0, 0]);
        let pixels = Pixels { width: 40, height: 30, rgba: &rgba };
        let columns = ink_columns(&pixels, &Rect::new(0.0, 3.0, 20.0, 4.0));
        assert_eq!(columns.iter().position(|&c| c), Some(4));
        assert_eq!(columns.iter().rposition(|&c| c), Some(15));

        let (upper, lower) = (Rect::new(4.0, 0.0, 12.0, 2.0), Rect::new(4.0, 8.0, 12.0, 2.0));
        assert!(separated(&pixels, &upper, &lower)); // the bar lies between them
        let (upper, lower) = (Rect::new(4.0, 10.0, 12.0, 2.0), Rect::new(4.0, 20.0, 12.0, 2.0));
        assert!(!separated(&pixels, &upper, &lower));
    }

    #[test]
    fn ink_bounds_hug_the_glyphs() {
        let rgba = image(40, 30, [255, 255, 255], [0, 0, 0]);
        let pixels = Pixels { width: 40, height: 30, rgba: &rgba };
        assert_eq!(ink_bounds(&pixels, &Rect::new(0.0, 0.0, 30.0, 12.0)), Some(Rect::new(4.0, 4.0, 12.0, 2.0)));
        assert_eq!(ink_bounds(&pixels, &Rect::new(20.0, 10.0, 10.0, 10.0)), None);
    }

    #[test]
    fn free_space_stops_at_whatever_is_drawn() {
        // A 100x40 white image with a black bar at rows 4..6, columns 4..16 (the "text")
        // and a black column at x = 70 (a border).
        let mut rgba = image(100, 40, [255, 255, 255], [0, 0, 0]);
        for y in 0..40 {
            let i = (y * 100 + 70) * 4;
            rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
        }
        let pixels = Pixels { width: 100, height: 40, rgba: &rgba };
        let space = free_space(&pixels, &Rect::new(4.0, 4.0, 12.0, 2.0), [255, 255, 255], 4.0);
        assert_eq!(space.right, 69.0); // the border, less a quarter line
        assert_eq!(space.left, 0.0); // the image edge
        assert_eq!(space.bottom, 6.0 + 2.0 + 12.0); // capped at three line heights below
    }

    #[test]
    fn rect_at_the_edge_does_not_panic() {
        let data = image(20, 10, [0, 0, 0], [255, 255, 255]);
        let pixels = Pixels { width: 20, height: 10, rgba: &data };
        let colors = block_colors(&pixels, &Rect::new(-5.0, -5.0, 40.0, 40.0), 3.0);
        assert_eq!(colors.background, [255, 255, 255]); // no ring pixels: default
    }
}
