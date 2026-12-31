//! Recognizes a recording as if it were spoken now, and checks the adapter's rules on the way:
//! `cargo run --release -p langsweet-asr --example listen -- <model folder> <language> <16 kHz mono WAV> [term,term…]`
//! Models that are missing are downloaded into the folder.
use std::path::Path;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use langsweet_asr::{TinyAsr, models};
use langsweet_core::stt::conformance::{self, Checker};
use langsweet_core::stt::{SttConfig, SttEvent, SttProvider, SttSession};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, language, wav, terms @ ..] = &args[..] else { panic!("see the top of this example") };
    let folder = Path::new(folder);
    if !models::ready(folder, language) {
        println!("downloading…");
        models::download(&langsweet_core::llm::reqwest::Client::new(), folder, language).await.unwrap();
    }
    let provider = TinyAsr::load(folder, language).unwrap();
    let key_terms = terms.iter().flat_map(|t| t.split(',')).map(str::to_string).collect();
    let config = SttConfig { languages: vec![language.clone()], key_terms };
    let samples = samples(&std::fs::read(wav).unwrap());

    conformance::cancel(&provider, config.clone(), Duration::from_secs(5)).await.unwrap();

    let SttSession { audio, mut events } = provider.open(config);
    let start = Instant::now();
    tokio::spawn(async move {
        for (i, frame) in samples.chunks(1600).enumerate() {
            tokio::time::sleep_until((start + Duration::from_millis(100 * (i as u64 + 1))).into()).await;
            if audio.send(frame.to_vec()).await.is_err() {
                break;
            }
        }
    });
    let mut checker = Checker::new(provider.capabilities());
    while let Some(event) = events.next().await {
        let event = event.unwrap();
        checker.event(&event).unwrap();
        let now = start.elapsed().as_secs_f32();
        match event {
            SttEvent::Transcript { item, stable, tentative } if stable.is_empty() => println!("{now:6.2}s {item} ~ {tentative}"),
            SttEvent::Transcript { item, stable, .. } => {
                let time = stable[0].time.unwrap();
                println!("{now:6.2}s {item} = {} [{}–{} ms]", stable[0].text, time.start_ms, time.end_ms);
            }
            _ => {}
        }
    }
    checker.finish().unwrap();
    println!("ended after {:.2}s", start.elapsed().as_secs_f32());
}

fn samples(wav: &[u8]) -> Vec<i16> {
    let data = wav.windows(4).position(|w| w == b"data").expect("not a WAV file") + 8;
    wav[data..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}
