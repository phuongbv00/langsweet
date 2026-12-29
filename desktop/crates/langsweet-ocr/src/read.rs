//! Reads one line of text: the model names a character for each narrow column of the
//! picture, and repeats and blanks are dropped (CTC).

use image::RgbImage;
use image::imageops::{self, FilterType};
use langsweet_core::screenshot::{OcrLine, Rect};
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

/// The height the model reads at.
const HEIGHT: u32 = 48;
/// The narrowest picture it was trained with; shorter lines are padded.
const MIN_WIDTH: u32 = 320;

pub struct Reader {
    model: Model,
    /// Index 0 is "blank", the last one a space.
    characters: Vec<&'static str>,
}

impl Reader {
    pub fn new(model: Model, dictionary: &'static str) -> Self {
        let characters = std::iter::once("").chain(dictionary.lines()).chain(std::iter::once(" ")).collect();
        Self { model, characters }
    }

    pub fn read(&self, image: &RgbImage, rect: &Rect) -> Result<OcrLine, String> {
        let (x, y) = (rect.x as u32, rect.y as u32);
        let (w, h) = ((rect.width.ceil() as u32).max(1), (rect.height.ceil() as u32).max(1));
        let line = imageops::crop_imm(image, x, y, w, h).to_image();
        let width = ((w * HEIGHT) as f32 / h as f32).ceil().max(1.0) as u32;
        let line = imageops::resize(&line, width, HEIGHT, FilterType::Triangle);
        let padded = width.max(MIN_WIDTH) as usize;
        let input = NdTensor::from_fn([1, 3, HEIGHT as usize, padded], |[_, c, y, x]| {
            if x < width as usize { line.get_pixel(x as u32, y as u32)[2 - c] as f32 / 127.5 - 1.0 } else { 0.0 }
        });
        let output = self.model.run_one(input.view().into(), None).map_err(|e| e.to_string())?;
        let output: NdTensor<f32, 3> = output.try_into().map_err(|_| "unexpected reader output")?;
        let [_, columns, classes] = output.shape();
        if classes != self.characters.len() {
            return Err(format!("the model knows {classes} characters, not {}", self.characters.len()));
        }
        let output = output.to_vec();
        let best = output.chunks(classes).map(|column| {
            column.iter().copied().enumerate().fold((0, f32::MIN), |best, next| if next.1 > best.1 { next } else { best })
        });
        // Columns → pixels of the whole picture.
        let step = padded as f32 / columns as f32 * w as f32 / width as f32;
        Ok(self.decode(best, rect, step))
    }

    fn decode(&self, best: impl Iterator<Item = (usize, f32)>, rect: &Rect, step: f32) -> OcrLine {
        let mut line = OcrLine { text: String::new(), rect: *rect, confidence: 0.0, chars: Vec::new() };
        let (mut previous, mut count) = (0, 0);
        for (column, (class, probability)) in best.enumerate() {
            let repeated = class == previous;
            previous = class;
            if class == 0 || repeated {
                continue;
            }
            line.confidence += probability;
            count += 1;
            for c in self.characters[class].chars() {
                line.text.push(c);
                line.chars.push(rect.x + (column as f32 + 0.5) * step);
            }
        }
        line.confidence /= count.max(1) as f32;
        line
    }
}
