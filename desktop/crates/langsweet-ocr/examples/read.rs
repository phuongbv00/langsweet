//! `cargo run --release -p langsweet-ocr --example read -- <folder with the MODELS files> <png>…`
fn main() {
    let mut args = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(args.next().expect("model folder"));
    let start = std::time::Instant::now();
    let files = langsweet_ocr::MODELS.iter().map(|m| std::fs::read(folder.join(m.name)).expect(m.name)).collect();
    let ocr = langsweet_ocr::Ocr::load(files).unwrap();
    println!("loaded in {:?}", start.elapsed());
    for path in args {
        let image = image::open(&path).unwrap().to_rgb8();
        let start = std::time::Instant::now();
        let lines = ocr.recognize(&image).unwrap();
        println!("== {path}: {:?}", start.elapsed());
        for line in lines {
            let r = line.rect;
            println!("{:.2} [{:.0},{:.0} {:.0}x{:.0}] {}", line.confidence, r.x, r.y, r.width, r.height, line.text);
        }
    }
}
