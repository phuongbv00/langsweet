use std::path::Path;
use std::sync::Arc;

use langsweet_core::stt::{LanguageMode, PcmFrame, SttCapabilities, SttConfig, SttError, SttEvent, SttProvider, SttSession};
use tinyasr::{DEFAULT_CONTEXT_SCORE, Models, Options, SAMPLE_RATE, Session, Vad, VadState};
use tokio::sync::mpsc;

use crate::models;
use crate::pauses::{CHUNK, Cut, Pauses};
use crate::transcript::Transcript;

/// Audio before the first voiced chunk that belongs to the piece: speech is noticed a bit late.
const LEAD: usize = SAMPLE_RATE as usize * 2 / 5;

type Events = mpsc::UnboundedSender<Result<SttEvent, SttError>>;

/// tinyasr with the model of one language, or of a few related ones.
pub struct TinyAsr {
    engine: Arc<Engine>,
}

struct Engine {
    models: Models,
    vad: Vad,
}

impl TinyAsr {
    /// Loads the model for `language` from `folder`, where [`models::download`] put it. Takes a
    /// tenth of a second.
    pub fn load(folder: &Path, language: &str) -> Result<Self, SttError> {
        let model = models::for_language(language).ok_or_else(|| SttError::UnsupportedLanguage(language.into()))?;
        let unavailable = |e: String| SttError::Unavailable(e);
        let vad_path = folder.join(models::VAD.name);
        let vad = std::fs::read(&vad_path).map_err(|e| unavailable(e.to_string()))?;
        Ok(Self {
            engine: Arc::new(Engine {
                models: Models::load_file(folder.join(model.file.name), &vad_path).map_err(|e| unavailable(e.into()))?,
                vad: Vad::from_onnx(&vad).map_err(|e| unavailable(e.into()))?,
            }),
        })
    }
}

impl SttProvider for TinyAsr {
    fn display_name(&self) -> String {
        "On this device".into()
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            sample_rate: SAMPLE_RATE,
            languages: LanguageMode::One,
            endpointing: true,
            speakers: false,
            key_terms: true,
        }
    }

    fn open(&self, config: SttConfig) -> SttSession {
        let (audio, frames) = mpsc::channel(32);
        let (events, mut received) = mpsc::unbounded_channel();
        let engine = self.engine.clone();
        let checked = config.check(&self.capabilities());
        // Recognition keeps a core busy for up to half a second at a time: not for async threads.
        std::thread::spawn(move || {
            if let Err(error) = checked.and_then(|_| listen(&engine, &config, frames, &events)) {
                let _ = events.send(Err(error));
            }
        });
        SttSession { audio, events: Box::pin(futures_util::stream::poll_fn(move |cx| received.poll_recv(cx))) }
    }
}

/// Runs until the audio ends, or nobody wants the events any more.
fn listen(engine: &Engine, config: &SttConfig, mut frames: mpsc::Receiver<PcmFrame>, events: &Events) -> Result<(), SttError> {
    let language = known_language(&engine.models, &config.languages[0])?;
    let terms: Vec<&str> = config.key_terms.iter().map(String::as_str).collect();
    let runtime = tokio::runtime::Builder::new_current_thread().build().map_err(|e| SttError::Other(e.to_string()))?;
    let mut listener = Listener {
        engine,
        language: &language,
        terms: &terms,
        voice: VadState::new(),
        pauses: Pauses::default(),
        transcript: Transcript::new(&language),
        piece: None,
        before: Vec::new(),
        heard: 0,
    };
    let mut pending: Vec<f32> = Vec::new();
    loop {
        let frame = runtime.block_on(async {
            tokio::select! {
                biased;
                () = events.closed() => None,
                frame = frames.recv() => frame,
            }
        });
        let Some(frame) = frame else { break };
        pending.extend(frame.iter().map(|&sample| f32::from(sample) / 32768.0));
        let whole = pending.len() / CHUNK * CHUNK;
        for chunk in pending.drain(..whole).collect::<Vec<_>>().chunks_exact(CHUNK) {
            listener.hear(chunk, events)?;
        }
    }
    if events.is_closed() {
        return Ok(());
    }
    if !pending.is_empty() {
        pending.resize(CHUNK, 0.0);
        listener.hear(&pending, events)?;
    }
    listener.end_piece(events);
    Ok(())
}

/// The model's own code for a BCP 47 tag: "en" for "en-US".
fn known_language(models: &Models, tag: &str) -> Result<String, SttError> {
    let base = tag.split('-').next().unwrap_or(tag);
    let known = models.langs();
    [tag, base]
        .into_iter()
        .find_map(|wanted| known.iter().find(|code| code.eq_ignore_ascii_case(wanted)))
        .map(|code| code.to_string())
        .ok_or_else(|| SttError::UnsupportedLanguage(tag.into()))
}

struct Listener<'a> {
    engine: &'a Engine,
    language: &'a str,
    terms: &'a [&'a str],
    voice: VadState,
    pauses: Pauses,
    transcript: Transcript,
    piece: Option<Session<'a>>,
    /// The latest audio outside a piece, at most [`LEAD`].
    before: Vec<f32>,
    /// Samples since the session started.
    heard: usize,
}

impl Listener<'_> {
    fn hear(&mut self, chunk: &[f32], events: &Events) -> Result<(), SttError> {
        let cut = self.pauses.next(self.engine.vad.chunk(&mut self.voice, chunk));
        if cut == Cut::Start {
            let mut session = Session::new(&self.engine.models, self.language, Options::default()).map_err(SttError::Other)?;
            if !self.terms.is_empty() {
                session.set_context_phrases(self.terms, DEFAULT_CONTEXT_SCORE);
            }
            self.transcript.start_piece(to_ms(self.heard - self.before.len()));
            self.piece = Some(session);
            let before = std::mem::take(&mut self.before);
            self.feed(&before, events);
        }
        self.heard += chunk.len();
        match cut {
            Cut::Silence => {
                self.before.extend_from_slice(chunk);
                let extra = self.before.len().saturating_sub(LEAD);
                self.before.drain(..extra);
            }
            Cut::Start | Cut::Continue => self.feed(chunk, events),
            Cut::End => {
                self.feed(chunk, events);
                self.end_piece(events);
            }
        }
        Ok(())
    }

    fn feed(&mut self, audio: &[f32], events: &Events) {
        let Some(session) = &mut self.piece else { return };
        let reported = session.push(audio);
        self.report(reported, false, events);
    }

    fn end_piece(&mut self, events: &Events) {
        let Some(mut session) = self.piece.take() else { return };
        let reported = session.finish();
        self.report(reported, true, events);
    }

    fn report(&mut self, reported: Vec<tinyasr::Event>, last: bool, events: &Events) {
        let now = to_ms(self.heard);
        let mut out = Vec::new();
        for event in reported {
            self.transcript.apply(event, now, &mut out);
        }
        if last {
            self.transcript.end_piece(now, &mut out);
        }
        for event in out {
            let _ = events.send(Ok(event));
        }
    }
}

fn to_ms(samples: usize) -> u64 {
    samples as u64 * 1000 / u64::from(SAMPLE_RATE)
}
