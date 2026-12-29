//! On-device text recognition with PaddleOCR's PP-OCRv5 mobile models, run in pure Rust
//! (`rten`), for systems without a good OCR engine of their own (Linux).
//!
//! One model finds the lines of text; then each script has a model that reads them. The
//! caller loads the model files (see [`MODELS`]): they are too large for the repository.

mod detect;
mod read;

use image::RgbImage;
use langsweet_core::screenshot::OcrLine;
use rten::Model;

/// A model file: where to download it from, and what it must be.
pub struct ModelFile {
    /// Its name on disk.
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

macro_rules! model {
    ($name:literal, $repo:literal, $revision:literal, $size:literal, $sha256:literal) => {
        ModelFile {
            name: concat!($name, ".onnx"),
            url: concat!("https://huggingface.co/PaddlePaddle/", $repo, "_onnx/resolve/", $revision, "/inference.onnx"),
            size: $size,
            sha256: $sha256,
        }
    };
}

/// The files [`Ocr::load`] wants, in this order: the detector, then one per script.
/// Apache-2.0, by the PaddlePaddle authors; pinned, so a change upstream cannot reach users.
pub const MODELS: &[ModelFile] = &[
    model!("det", "PP-OCRv5_mobile_det", "e6f4fa85f00e168c862bc462aebca69eef9b3d3d", 4826518, "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d"),
    model!("main", "PP-OCRv5_mobile_rec", "ed152b8b495f84de93cda5709d768548a9127622", 16534782, "da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092"),
    model!("latin", "latin_PP-OCRv5_mobile_rec", "89d3a50e2c27e2e7cceeab0e944c25c807d5db4f", 8042023, "7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498"),
    model!("korean", "korean_PP-OCRv5_mobile_rec", "5c6f574b8e2230adf4287b33e736d71b9fabd28e", 13418787, "92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08"),
    model!("cyrillic", "eslav_PP-OCRv5_mobile_rec", "9a32171fc5718746875e1a261818884517975013", 7887627, "b3018ef2b09a0250b6e0c8e871c927098363e5fd4df890cc68e8358eb0aaf1bd"),
    model!("thai", "th_PP-OCRv5_mobile_rec", "1d4adbbafb1034a2fd6618498575b81ea7b69f69", 7891015, "27618be66018f8598ac0a526a593f9f1cebf794e7eded93428e8fb016e537f5f"),
];

/// The characters each script's model knows, in the order of [`MODELS`] after the detector.
/// The first one reads Chinese (both scripts), Japanese and English.
const DICTIONARIES: &[&str] = &[
    include_str!("../dict/main.txt"),
    include_str!("../dict/latin.txt"),
    include_str!("../dict/korean.txt"),
    include_str!("../dict/cyrillic.txt"),
    include_str!("../dict/thai.txt"),
];

/// Lines read with less confidence are icons and noise.
const MIN_CONFIDENCE: f32 = 0.6;
/// How many lines are read with every model to tell which one suits the picture.
const SAMPLE_LINES: usize = 6;

pub struct Ocr {
    detector: Model,
    readers: Vec<read::Reader>,
}

impl Ocr {
    /// `files`: the contents of [`MODELS`], in order.
    pub fn load(files: Vec<Vec<u8>>) -> Result<Self, String> {
        if files.len() != MODELS.len() {
            return Err("a text recognition model is missing".into());
        }
        let mut models = files.into_iter().map(|file| Model::load(file).map_err(|e| e.to_string()));
        let detector = models.next().ok_or("no detector")??;
        let readers = models.zip(DICTIONARIES).map(|(model, dictionary)| Ok(read::Reader::new(model?, dictionary))).collect::<Result<_, String>>()?;
        Ok(Self { detector, readers })
    }

    pub fn recognize(&self, image: &RgbImage) -> Result<Vec<OcrLine>, String> {
        let boxes = detect::lines(&self.detector, image)?;
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        // A picture is mostly in one language: the widest lines tell which model reads it.
        let mut widest: Vec<usize> = (0..boxes.len()).collect();
        widest.sort_by(|&a, &b| boxes[b].width.total_cmp(&boxes[a].width));
        widest.truncate(SAMPLE_LINES);
        let mut best = (0, f32::MIN);
        for (i, reader) in self.readers.iter().enumerate() {
            let mut score = 0.0;
            for &line in &widest {
                let read = reader.read(image, &boxes[line])?;
                score += read.confidence * boxes[line].width;
            }
            if score > best.1 {
                best = (i, score);
            }
        }
        let mut lines = Vec::new();
        for rect in &boxes {
            let line = self.readers[best.0].read(image, rect)?;
            if line.confidence >= MIN_CONFIDENCE && !line.text.trim().is_empty() {
                lines.push(line);
            }
        }
        Ok(lines)
    }
}

