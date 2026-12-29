//! Finds lines of text: the model marks the core of each line, and every connected patch of
//! marks becomes a box. Text on a screen is level, so the boxes are upright rectangles.

use image::RgbImage;
use image::imageops::{self, FilterType};
use langsweet_core::screenshot::Rect;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

/// The model wants sides that are multiples of this.
const STEP: u32 = 32;
/// Small pictures are enlarged, since 13 px text is too small for the model...
const SCALE: f32 = 1.5;
/// ...but the longer side stays within this, which bounds the time.
const MAX_SIDE: f32 = 1920.0;

const MARKED: f32 = 0.3;
/// A patch counts when its marks average at least this.
const MIN_SCORE: f32 = 0.6;
/// The marks cover the core of a line; the box is this much larger (PaddleOCR's unclip ratio).
const UNCLIP: f32 = 1.5;

pub fn lines(model: &Model, image: &RgbImage) -> Result<Vec<Rect>, String> {
    let (w, h) = image.dimensions();
    let scale = SCALE.min(MAX_SIDE / w.max(h) as f32);
    let side = |length: u32| (((length as f32 * scale) / STEP as f32).round().max(1.0) as u32) * STEP;
    let (width, height) = (side(w), side(h));
    let resized = imageops::resize(image, width, height, FilterType::Triangle);

    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    // Channels in BGR order, as the model was trained.
    let input = NdTensor::from_fn([1, 3, height as usize, width as usize], |[_, c, y, x]| {
        (resized.get_pixel(x as u32, y as u32)[2 - c] as f32 / 255.0 - MEAN[c]) / STD[c]
    });
    let output = model.run_one(input.view().into(), None).map_err(|e| e.to_string())?;
    let map: NdTensor<f32, 4> = output.try_into().map_err(|_| "unexpected detector output")?;
    let map = map.to_vec();

    let (sx, sy) = (w as f32 / width as f32, h as f32 / height as f32);
    Ok(patches(&map, width as usize, height as usize)
        .into_iter()
        .map(|r| {
            let x = (r.x * sx).max(0.0);
            let y = (r.y * sy).max(0.0);
            Rect::new(x, y, (r.right() * sx).min(w as f32) - x, (r.bottom() * sy).min(h as f32) - y)
        })
        .collect())
}

fn patches(map: &[f32], width: usize, height: usize) -> Vec<Rect> {
    let mut seen = vec![false; map.len()];
    let mut stack = Vec::new();
    let mut found = Vec::new();
    for start in 0..map.len() {
        if seen[start] || map[start] <= MARKED {
            continue;
        }
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        let (mut sum, mut count) = (0.0, 0usize);
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % width, i / width);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
            sum += map[i];
            count += 1;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = ny * width + nx;
                    if !seen[next] && map[next] > MARKED {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
        }
        let (w, h) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
        if sum / (count as f32) < MIN_SCORE || w.min(h) < 3.0 {
            continue;
        }
        let margin = w * h * UNCLIP / (2.0 * (w + h));
        found.push(Rect::new(left as f32 - margin, top as f32 - margin, w + 2.0 * margin, h + 2.0 * margin));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_becomes_a_larger_box_and_specks_are_dropped() {
        let (width, height) = (100, 40);
        let mut map = vec![0.0; width * height];
        for y in 10..20 {
            for x in 20..60 {
                map[y * width + x] = 0.9;
            }
        }
        map[30 * width + 90] = 0.9;
        let found = patches(&map, width, height);
        assert_eq!(found, [Rect::new(14.0, 4.0, 52.0, 22.0)]);
    }
}
