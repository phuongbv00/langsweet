use std::path::Path;
use std::sync::Arc;

use langsweet_core::stt::{LanguageMode, PcmFrame, SttCapabilities, SttConfig, SttError, SttEvent, SttProvider, SttSession};
use tinyasr::{DEFAULT_CONTEXT_SCORE, Models, Options, SAMPLE_RATE, Session, Vad, VadState, lid};
use tokio::sync::mpsc;

use crate::models;
use crate::pauses::{CHUNK, Cut, Pauses};
use crate::transcript::Transcript;

/// Audio before the first voiced chunk that belongs to the piece: speech is noticed a bit late.
const LEAD: usize = SAMPLE_RATE as usize * 2 / 5;
/// The same after a short silence within a piece.
const TURN_LEAD: usize = SAMPLE_RATE as usize * 4 / 25;

/// With several languages, speech waits this long until it is known which one it is…
const DECIDE: usize = SAMPLE_RATE as usize;
/// …and longer while that is not clear.
const DECIDE_LATEST: usize = 2 * DECIDE;
/// How likely a language must be to count as clear.
const CLEAR: f32 = 0.5;

/// While a piece goes on, its language is checked this often, on this much of the latest sound:
/// people take turns without any pause too.
const CHECK_EVERY: usize = SAMPLE_RATE as usize / 2;
const CHECK_ON: usize = SAMPLE_RATE as usize * 3 / 2;
/// The change is looked for in this much of the latest sound.
const RECENT: usize = SAMPLE_RATE as usize * 5 / 2;

/// Loudness (the sum of squares) of a chunk that is hardly heard.
const QUIET: f32 = 0.005;

type Events = mpsc::UnboundedSender<Result<SttEvent, SttError>>;

/// tinyasr with the models of one language or of several.
pub struct TinyAsr {
    engine: Arc<Engine>,
}

struct Engine {
    /// One for each group of languages.
    models: Vec<Models>,
    vad: Vad,
    /// Only with several languages.
    language_id: Option<lid::Model>,
}

impl TinyAsr {
    /// Loads the models for `languages` from `folder`, where [`models::download`] put them. Takes
    /// a tenth of a second for each.
    pub fn load(folder: &Path, languages: &[&str]) -> Result<Self, SttError> {
        let unavailable = |e: String| SttError::Unavailable(e);
        let vad_path = folder.join(models::VAD.name);
        let vad = std::fs::read(&vad_path).map_err(|e| unavailable(e.to_string()))?;
        let mut names: Vec<&str> = Vec::new();
        for language in languages {
            let model = models::for_language(language).ok_or_else(|| SttError::UnsupportedLanguage(language.to_string()))?;
            if !names.contains(&model.file.name) {
                names.push(model.file.name);
            }
        }
        let load = |name: &&str| Models::load_file(folder.join(name), &vad_path).map_err(|e| unavailable(e.into()));
        let language_id = match languages.len() {
            0 | 1 => None,
            _ => Some(lid::Model::from_file(folder.join(models::LANGUAGE_ID.name)).map_err(|e| unavailable(e.into()))?),
        };
        Ok(Self {
            engine: Arc::new(Engine {
                models: names.iter().map(load).collect::<Result<_, _>>()?,
                vad: Vad::from_onnx(&vad).map_err(|e| unavailable(e.into()))?,
                language_id,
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
            languages: LanguageMode::Chosen,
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
    let mut languages: Vec<Spoken> = Vec::new();
    for tag in &config.languages {
        let spoken = known_language(&engine.models, tag)?;
        if !languages.iter().any(|known| known.code == spoken.code) {
            languages.push(spoken);
        }
    }
    let detector = match &engine.language_id {
        _ if languages.len() == 1 => None,
        Some(model) => Some(model),
        None => return Err(SttError::Unavailable("loaded for one language only".into())),
    };
    let terms: Vec<&str> = config.key_terms.iter().map(String::as_str).collect();
    let runtime = tokio::runtime::Builder::new_current_thread().build().map_err(|e| SttError::Other(e.to_string()))?;
    let mut listener = Listener {
        engine,
        languages: &languages,
        detector,
        terms: &terms,
        voice: VadState::new(),
        pauses: Pauses::default(),
        transcript: Transcript::new(),
        piece: None,
        held: None,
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
    listener.decide(true, events)?;
    listener.end_piece(events);
    Ok(())
}

/// A language with its model.
struct Spoken<'a> {
    models: &'a Models,
    /// The model's own code: "en" for "en-US".
    code: &'a str,
}

fn known_language<'a>(models: &'a [Models], tag: &str) -> Result<Spoken<'a>, SttError> {
    let base = tag.split('-').next().unwrap_or(tag);
    [tag, base]
        .into_iter()
        .find_map(|wanted| {
            models.iter().find_map(|models| {
                let code = models.langs().into_iter().find(|code| code.eq_ignore_ascii_case(wanted))?;
                Some(Spoken { models, code })
            })
        })
        .ok_or_else(|| SttError::UnsupportedLanguage(tag.into()))
}

struct Listener<'a> {
    engine: &'a Engine,
    /// The first one is the likeliest.
    languages: &'a [Spoken<'a>],
    /// Only with several languages.
    detector: Option<&'a lid::Model>,
    terms: &'a [&'a str],
    voice: VadState,
    pauses: Pauses,
    transcript: Transcript,
    piece: Option<Piece<'a>>,
    held: Option<Held>,
    /// The latest audio, at most [`RECENT`] and without what belongs to an ended piece.
    before: Vec<f32>,
    /// Samples since the session started.
    heard: usize,
}

struct Piece<'a> {
    session: Session<'a>,
    /// Index of its language.
    language: usize,
    /// Audio since its language was last checked.
    unchecked: usize,
}

/// Speech that waits until its language is known: the beginning of a piece, or how one goes on
/// after a short silence, when someone else may be speaking.
struct Held {
    audio: Vec<f32>,
    /// How much of its beginning is from before the speech. The current piece, if there is one,
    /// has heard that part.
    lead: usize,
}

impl Listener<'_> {
    fn hear(&mut self, chunk: &[f32], events: &Events) -> Result<(), SttError> {
        let cut = self.pauses.next(self.engine.vad.chunk(&mut self.voice, chunk));
        if cut == Cut::Start || (cut == Cut::Resume && self.detector.is_some() && self.held.is_none()) {
            let lead = self.before.len().min(if cut == Cut::Start { LEAD } else { TURN_LEAD });
            self.held = Some(Held { audio: self.before[self.before.len() - lead..].to_vec(), lead });
        }
        self.heard += chunk.len();
        if cut != Cut::Silence {
            match &mut self.held {
                Some(held) => held.audio.extend_from_slice(chunk),
                None => self.feed(chunk, events),
            }
            self.decide(cut == Cut::End, events)?;
        }
        if cut == Cut::End {
            self.end_piece(events);
            self.before.clear();
        } else {
            self.before.extend_from_slice(chunk);
            let extra = self.before.len().saturating_sub(RECENT);
            self.before.drain(..extra);
            self.check(chunk.len(), events)?;
        }
        Ok(())
    }

    /// Cuts the piece where someone else went on in another language without a pause.
    fn check(&mut self, heard: usize, events: &Events) -> Result<(), SttError> {
        let (Some(detector), Some(piece), None) = (self.detector, &mut self.piece, &self.held) else { return Ok(()) };
        piece.unchecked += heard;
        if piece.unchecked < CHECK_EVERY || self.before.len() < CHECK_ON {
            return Ok(());
        }
        piece.unchecked = 0;
        let current = piece.language;
        let likely = self.likelihoods(detector, &self.before[self.before.len() - CHECK_ON..]);
        let Some(language) = (0..likely.len()).find(|&i| i != current && likely[i] >= CLEAR) else { return Ok(()) };
        // The change is at the latest quiet moment before the last second.
        let loudness = |chunk: &[f32]| chunk.iter().map(|sample| sample * sample).sum::<f32>();
        let chunks: Vec<f32> = self.before[..self.before.len() - DECIDE].chunks_exact(CHUNK).map(loudness).collect();
        let quiet = chunks.iter().copied().fold(f32::INFINITY, f32::min) * 4.0 + QUIET;
        let change = chunks.iter().rposition(|&chunk| chunk <= quiet).unwrap_or(0) * CHUNK;
        let audio = self.before.split_off(change);
        self.before = audio.clone();
        self.start_piece(language, &audio, events)
    }

    /// Lets the speech that is held go on to the recognizer once its language is known, or in
    /// any case if this is the `last` of it.
    fn decide(&mut self, last: bool, events: &Events) -> Result<(), SttError> {
        let Some(held) = &self.held else { return Ok(()) };
        let speech = held.audio.len() - held.lead;
        let current = self.piece.as_ref().map(|piece| piece.language);
        let language = match self.detector {
            None => 0,
            // Asked again every quarter of a second.
            Some(_) if !last && (speech < DECIDE || !((speech - DECIDE) / CHUNK).is_multiple_of(8)) => return Ok(()),
            Some(detector) => {
                let likely = self.likelihoods(detector, &held.audio);
                let best = (0..likely.len()).rev().max_by(|&a, &b| likely[a].total_cmp(&likely[b])).unwrap_or(0);
                let clear = likely[best] >= CLEAR;
                if !clear && !last && speech < DECIDE_LATEST {
                    return Ok(());
                }
                // To cut a piece in two takes more than a guess.
                if clear { best } else { current.unwrap_or(best) }
            }
        };
        let Some(held) = self.held.take() else { return Ok(()) };
        if current == Some(language) {
            self.feed(&held.audio[held.lead..], events);
            return Ok(());
        }
        self.start_piece(language, &held.audio, events)
    }

    /// Ends the current piece and begins one with `audio`, the latest that was heard.
    fn start_piece(&mut self, language: usize, audio: &[f32], events: &Events) -> Result<(), SttError> {
        self.end_piece(events);
        let spoken = &self.languages[language];
        let mut session = Session::new(spoken.models, spoken.code, Options::default()).map_err(SttError::Other)?;
        if !self.terms.is_empty() {
            session.set_context_phrases(self.terms, DEFAULT_CONTEXT_SCORE);
        }
        self.transcript.start_piece(to_ms(self.heard - audio.len()), spoken.code);
        self.piece = Some(Piece { session, language, unchecked: 0 });
        self.feed(audio, events);
        Ok(())
    }

    /// How likely each language is spoken in `audio`.
    fn likelihoods(&self, detector: &lid::Model, audio: &[f32]) -> Vec<f32> {
        let codes: Vec<&str> = self.languages.iter().map(|spoken| spoken.code).collect();
        let likely = detector.restrict(&detector.predict(audio, lid::Mode::Fast), &codes);
        let of = |code: &&str| detector.languages().iter().position(|known| known.eq_ignore_ascii_case(code)).map_or(0.0, |i| likely[i]);
        codes.iter().map(of).collect()
    }

    fn feed(&mut self, audio: &[f32], events: &Events) {
        let Some(piece) = &mut self.piece else { return };
        let reported = piece.session.push(audio);
        self.report(reported, false, events);
    }

    fn end_piece(&mut self, events: &Events) {
        let Some(mut piece) = self.piece.take() else { return };
        let reported = piece.session.finish();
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
