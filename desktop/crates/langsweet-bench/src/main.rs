//! Live translation from sound to translated lines, measured: every speech-to-text × every model
//! × with and without the talk as context. See README.md.
//!
//! The recognition of a case is recorded once, in real time, then played again to every model at
//! the same moments. So models are compared on the very same input, and can run at the same time.

mod case;
mod score;
mod vendors;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use case::{Case, RATE};
use futures_util::{StreamExt, future::join_all, stream};
use langsweet_core::live::{self, Command, Line, LineStatus, Memory, Translation, Update};
use langsweet_core::llm::{ChatProvider, ChatRequest, TextStream, http_client};
use langsweet_core::stt::{Span, SttConfig, SttError, SttEvent, SttProvider, SttSession, TimeRange};
use langsweet_core::translate::Language;
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;

const USAGE: &str = "langsweet-bench [--stt a,b] [--llm a,b] [--memory session,short,none] [--case part-of-name] [--judge model] [--cases folder] [--out file.json]";

struct Options {
    stt: Vec<String>,
    llm: Vec<String>,
    memory: Vec<String>,
    case: String,
    judge: Option<String>,
    cases: PathBuf,
    out: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let list = |text: &str| text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let mut options = Options {
        stt: list("tinyasr,reference"),
        llm: list("claude"),
        memory: list("session,none"),
        case: String::new(),
        judge: None,
        cases: Path::new(env!("CARGO_MANIFEST_DIR")).join("cases"),
        out: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        let value = args.next().ok_or_else(|| format!("{USAGE}\n\n--stt: {}\n--llm, --judge: {}", vendors::STT, vendors::LLM))?;
        match name.as_str() {
            "--stt" => options.stt = list(&value),
            "--llm" => options.llm = list(&value),
            "--memory" => options.memory = list(&value),
            "--case" => options.case = value,
            "--judge" => options.judge = Some(value),
            "--cases" => options.cases = value.into(),
            "--out" => options.out = Some(value.into()),
            _ => return Err(format!("unknown option {name}\n{USAGE}")),
        }
    }
    if let Some(unknown) = options.memory.iter().find(|m| !["session", "short", "none"].contains(&m.as_str())) {
        return Err(format!("--memory is session, short or none, not {unknown}"));
    }
    Ok(options)
}

/// What a recognizer said, and when (since the start of the sound).
type Recording = Vec<(Duration, Result<SttEvent, SttError>)>;

/// One line of the report.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    case: String,
    stt: String,
    llm: String,
    memory: String,
    /// Wrong characters in what was recognized, 0–1.
    character_errors: f64,
    terms_found: usize,
    terms_expected: usize,
    /// 0–100.
    judge: Option<f64>,
    /// From the end of a line's speech to its final text, its translation's first words, and
    /// the end of its translation.
    recognized_ms: Option<u128>,
    first_words_ms: Option<u128>,
    translated_ms: Option<u128>,
    /// The slow lines: 90 of 100 are faster.
    translated_p90_ms: Option<u128>,
    lines_revised: usize,
    lines_failed: usize,
    requests: usize,
    /// Characters sent, which is what the context costs (before the provider's cache).
    characters_sent: usize,
    problems: Vec<String>,
    lines: Vec<Line>,
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let options = options()?;
    let client = http_client();
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bench");
    // Everything that can be wrong with the options comes before the long part.
    let models = options.llm.iter().map(|name| Ok((name.clone(), vendors::llm(name, &client)?))).collect::<Result<Vec<_>, String>>()?;
    let judge = options.judge.as_deref().map(|name| vendors::llm(name, &client)).transpose()?;
    let cases: Vec<_> = case::load(&options.cases, &options.case, &cache)?.into_iter().map(|(case, sound)| (Arc::new(case), sound)).collect();

    let mut playing = Vec::new();
    for stt in &options.stt {
        for (case, sound) in &cases {
            // One at a time: recognizers on this computer would slow each other down.
            eprintln!("listening: {} with {stt} ({} s)", case.name, sound.len() / RATE as usize);
            let recording = match vendors::stt(stt, &case.language, &client, &cache).await? {
                Some(provider) => record(provider.as_ref(), case, sound.clone()).await,
                None => truth(case),
            };
            let recording = Arc::new(recording);
            for (llm, provider) in &models {
                for memory in &options.memory {
                    let (case, recording, provider, judge) = (case.clone(), recording.clone(), provider.clone(), judge.clone());
                    let names = (stt.clone(), llm.clone(), memory.clone());
                    playing.push(tokio::spawn(async move { measure(&case, names, &recording, provider, judge).await }));
                }
            }
        }
    }
    eprintln!("translating…");
    let rows = join_all(playing).await.into_iter().collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    print!("{}", report(&rows));
    let out = options.out.unwrap_or_else(|| cache.join("latest.json"));
    std::fs::write(&out, serde_json::to_vec_pretty(&rows).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    eprintln!("\nEvery line of every run: {}", out.display());
    Ok(())
}

/// Lets `provider` hear `sound` as if it were live.
async fn record(provider: &dyn SttProvider, case: &Case, sound: Vec<i16>) -> Recording {
    let rate = provider.capabilities().sample_rate;
    let sound = if rate == RATE {
        sound
    } else {
        let samples: Vec<f32> = sound.iter().map(|&s| f32::from(s) / 32768.0).collect();
        langsweet_core::stt::audio::Converter::new(RATE, 1, rate).push(&samples)
    };
    let SttSession { audio, mut events } = provider.open(SttConfig { languages: vec![case.language.clone()], key_terms: Vec::new() });
    let start = Instant::now();
    tokio::spawn(async move {
        // A frame is sent when its last sample would have been heard.
        for (n, frame) in sound.chunks(rate as usize / 20).enumerate() {
            tokio::time::sleep_until(start + Duration::from_millis(50) * (n as u32 + 1)).await;
            if audio.send(frame.to_vec()).await.is_err() {
                break;
            }
        }
    });
    let mut recording = Vec::new();
    while let Some(event) = events.next().await {
        recording.push((start.elapsed(), event));
    }
    recording
}

/// A perfect recognizer: the true text at the moment each line ends.
fn truth(case: &Case) -> Recording {
    let line = |(n, said): (usize, &case::Said)| {
        let (item, at) = (n as u64 + 1, Duration::from_millis(said.end_ms));
        let time = Some(TimeRange { start_ms: said.start_ms, end_ms: said.end_ms });
        let stable = vec![Span { text: said.text.clone(), time, ..Span::default() }];
        [(at, Ok(SttEvent::Transcript { item, stable, tentative: String::new() })), (at, Ok(SttEvent::EndOfUtterance { item }))]
    };
    case.lines.iter().enumerate().flat_map(line).collect()
}

/// Counts what is sent.
struct Counting {
    provider: Arc<dyn ChatProvider>,
    requests: AtomicUsize,
    characters: AtomicUsize,
}

impl ChatProvider for Counting {
    fn display_name(&self) -> String {
        self.provider.display_name()
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        let characters = request.system.chars().count() + request.messages.iter().map(|m| m.content.chars().count()).sum::<usize>();
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.characters.fetch_add(characters, Ordering::Relaxed);
        self.provider.stream(request)
    }
}

/// When a line got its final text, its first translated words and its whole translation.
#[derive(Default, Clone, Copy)]
struct Moments {
    recognized: Option<Duration>,
    first_words: Option<Duration>,
    translated: Option<Duration>,
}

async fn measure(
    case: &Case,
    (stt, llm, memory): (String, String, String),
    recording: &Recording,
    provider: Arc<dyn ChatProvider>,
    judge: Option<Arc<dyn ChatProvider>>,
) -> Row {
    let provider = Arc::new(Counting { provider, requests: AtomicUsize::new(0), characters: AtomicUsize::new(0) });
    let (commands, receiver) = mpsc::unbounded_channel();
    let start = Instant::now();
    let events = stream::iter(recording.clone()).then(move |(at, event)| async move {
        tokio::time::sleep_until(start + at).await;
        event
    });
    let translation = Translation::To {
        provider: provider.clone(),
        target: Language::with_id(&case.target).unwrap_or_else(Language::english),
        brief: case.brief.clone(),
        memory: match memory.as_str() {
            "none" => Memory::None,
            "short" => Memory::Short,
            _ => Memory::Session,
        },
    };
    let _ = commands.send(Command::Translate(translation));
    let _ = commands.send(Command::Listen { id: 0, events: Box::pin(events), offset_ms: 0, from: None });
    drop(commands);

    let mut lines: BTreeMap<usize, (Line, Moments)> = BTreeMap::new();
    let mut problems = Vec::new();
    live::run(receiver, |update| match update {
        Update::Line(line) => {
            let now = start.elapsed();
            let (old, moments) = lines.entry(line.id).or_default();
            if line.status != LineStatus::Speaking {
                moments.recognized.get_or_insert(now);
            }
            if line.translation.is_some() {
                moments.first_words.get_or_insert(now);
            }
            if line.status == LineStatus::Done {
                moments.translated.get_or_insert(now);
            }
            *old = line;
        }
        Update::Notice(Some(error)) => problems.push(error.to_string()),
        Update::Ended { error: Some(error), .. } => problems.push(error.to_string()),
        Update::Notice(None) | Update::Ended { .. } => {}
    })
    .await;

    let (lines, moments): (Vec<Line>, Vec<Moments>) = lines.into_values().unzip();
    let delays = |moment: fn(&Moments) -> Option<Duration>| -> Vec<Duration> {
        case.lines
            .iter()
            .filter_map(|said| Some(moment(&moments[score::line_at(&lines, said.end_ms)?])?.saturating_sub(Duration::from_millis(said.end_ms))))
            .collect()
    };
    let millis = |mut delays: Vec<Duration>, percent| score::percentile(&mut delays, percent).map(|d| d.as_millis());
    let joined = |texts: Vec<&str>| texts.concat();
    let (terms_found, terms_expected) = score::terms(case, &lines);
    let graded = match judge {
        Some(judge) => score::judge(judge.as_ref(), case, &lines).await.map_err(|e| problems.push(format!("judge: {e}"))).ok(),
        None => None,
    };
    problems.dedup();
    Row {
        case: case.name.clone(),
        stt,
        llm,
        memory,
        character_errors: score::character_errors(
            &joined(case.lines.iter().map(|l| l.text.as_str()).collect()),
            &joined(lines.iter().map(|l| l.source.as_str()).collect()),
        ),
        terms_found,
        terms_expected,
        judge: graded,
        recognized_ms: millis(delays(|m| m.recognized), 50),
        first_words_ms: millis(delays(|m| m.first_words), 50),
        translated_ms: millis(delays(|m| m.translated), 50),
        translated_p90_ms: millis(delays(|m| m.translated), 90),
        lines_revised: lines.iter().filter(|l| l.revised).count(),
        lines_failed: lines.iter().filter(|l| l.status == LineStatus::Error).count(),
        requests: provider.requests.load(Ordering::Relaxed),
        characters_sent: provider.characters.load(Ordering::Relaxed),
        problems,
        lines,
    }
}

fn report(rows: &[Row]) -> String {
    let seconds = |ms: Option<u128>| ms.map_or("–".into(), |ms| format!("{:.2} s", ms as f64 / 1000.0));
    let mut text = String::from(
        "| Case | Speech-to-text | Model | Memory | Characters wrong | Terms right | Judge | Recognized | First words | Translated | Slowest 10% | Revised | Failed | Sent |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for row in rows {
        text += &format!(
            "| {} | {} | {} | {} | {:.0}% | {}/{} | {} | {} | {} | {} | {} | {} | {} | {} req, {} chars |\n",
            row.case,
            row.stt,
            row.llm,
            row.memory,
            row.character_errors * 100.0,
            row.terms_found,
            row.terms_expected,
            row.judge.map_or("–".into(), |j| format!("{j:.0}")),
            seconds(row.recognized_ms),
            seconds(row.first_words_ms),
            seconds(row.translated_ms),
            seconds(row.translated_p90_ms),
            row.lines_revised,
            row.lines_failed,
            row.requests,
            row.characters_sent,
        );
    }
    for row in rows.iter().filter(|r| !r.problems.is_empty()) {
        text += &format!("\n{} · {} · {} · {}: {}\n", row.case, row.stt, row.llm, row.memory, row.problems.join("; "));
    }
    text
}
