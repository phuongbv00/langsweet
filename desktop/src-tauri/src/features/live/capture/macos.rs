//! macOS: Core Audio, for the microphone and, with a process tap (macOS 14.4), for everything
//! the Mac plays. The tap follows the sound to whatever output is in use, headphones too.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::{NonNull, null};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::AnyThread;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString};

use super::CaptureError;
use crate::app::settings::LiveAudio;

pub fn supported() -> bool {
    true
}

/// Recording what the Mac plays needs macOS 14.4.
pub fn system_audio() -> bool {
    let needed = NSOperatingSystemVersion { majorVersion: 14, minorVersion: 4, patchVersion: 0 };
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(needed)
}

/// Whether LangSweet may listen; for the microphone, asks the user the first time. A device that
/// may not be heard gives silence and no error, so this has to be known before.
pub async fn permission(audio: LiveAudio) -> Result<(), CaptureError> {
    let allowed = match audio {
        LiveAudio::Microphone => microphone_allowed().await,
        // The system asks by itself when the tap starts.
        LiveAudio::System => !system_audio_denied(),
    };
    if allowed { Ok(()) } else { Err(CaptureError::Denied(audio)) }
}

async fn microphone_allowed() -> bool {
    let answer = {
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return true };
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
            AVAuthorizationStatus::Authorized => return true,
            AVAuthorizationStatus::NotDetermined => {}
            _ => return false,
        }
        let (sender, answer) = tokio::sync::oneshot::channel();
        let sender = std::sync::Mutex::new(Some(sender));
        let handler = RcBlock::new(move |granted: Bool| {
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(granted.as_bool());
            }
        });
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
        answer
    };
    answer.await.unwrap_or(false)
}

/// Whether the user has refused. There is no public way to ask; if this private one is missing,
/// the answer is no, and a refusal then only shows as silence.
fn system_audio_denied() -> bool {
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    const LAZY: c_int = 1;
    const DENIED: c_int = 1;
    type Preflight = unsafe extern "C" fn(service: *const NSString, options: *const c_void) -> c_int;
    unsafe {
        let library = dlopen(c"/System/Library/PrivateFrameworks/TCC.framework/TCC".as_ptr(), LAZY);
        if library.is_null() {
            return false;
        }
        let preflight = dlsym(library, c"TCCAccessPreflight".as_ptr());
        if preflight.is_null() {
            return false;
        }
        let preflight = std::mem::transmute::<*mut c_void, Preflight>(preflight);
        preflight(Retained::as_ptr(&NSString::from_str("kTCCServiceAudioCapture")), null()) == DENIED
    }
}

type Receive = dyn FnMut(&[f32]) + Send;

/// What the device calls with new sound, mixed to one channel.
struct Sink {
    receive: Box<Receive>,
    mono: Vec<f32>,
}

/// A running device. Dropping it stops it.
pub struct Device {
    audio: LiveAudio,
    id: AudioObjectID,
    proc: AudioDeviceIOProcID,
    sink: *mut Sink,
    // After `Drop::drop` has stopped the device that uses it.
    _tap: Option<Tap>,
}

// Core Audio may be called from any thread, and `sink` is only touched by the device while it runs.
unsafe impl Send for Device {}
unsafe impl Sync for Device {}

impl Device {
    /// `sink` gets the device's sample rate and returns what is called with the sound, which is
    /// on a thread that must not wait.
    pub fn open<S>(audio: LiveAudio, sink: impl FnOnce(u32) -> S) -> Result<Self, CaptureError>
    where
        S: FnMut(&[f32]) + Send + 'static,
    {
        let (id, tap) = match audio {
            LiveAudio::Microphone => (default_microphone()?, None),
            LiveAudio::System if !system_audio() => {
                return Err(CaptureError::Failed("listening to this Mac's sound needs macOS 14.4 or later".into()));
            }
            LiveAudio::System => {
                let tap = Tap::new()?;
                (tap.aggregate, Some(tap))
            }
        };
        let format: AudioStreamBasicDescription = property(id, kAudioDevicePropertyStreamFormat, kAudioObjectPropertyScopeInput)?;
        let sink = Sink { receive: Box::new(sink(format.mSampleRate as u32)), mono: Vec::new() };
        let mut device = Self { audio, id, proc: None, sink: Box::into_raw(Box::new(sink)), _tap: tap };
        unsafe {
            check("create", AudioDeviceCreateIOProcID(id, Some(on_sound), device.sink.cast(), NonNull::from(&mut device.proc)))?;
            check("start", AudioDeviceStart(id, device.proc))?;
        }
        Ok(device)
    }

    /// False once another microphone is the one to use, or this one is gone.
    pub fn current(&self) -> bool {
        match self.audio {
            LiveAudio::Microphone => default_microphone().is_ok_and(|id| id == self.id),
            LiveAudio::System => true,
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            if self.proc.is_some() {
                AudioDeviceStop(self.id, self.proc);
                AudioDeviceDestroyIOProcID(self.id, self.proc);
            }
            drop(Box::from_raw(self.sink));
        }
    }
}

unsafe extern "C-unwind" fn on_sound(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    sink: *mut c_void,
) -> i32 {
    // Core Audio gives 32-bit floats, in one buffer for all channels or in several.
    let (sink, buffers) = unsafe {
        let list = input.as_ref();
        (&mut *sink.cast::<Sink>(), std::slice::from_raw_parts(list.mBuffers.as_ptr(), list.mNumberBuffers as usize))
    };
    sink.mono.clear();
    let mut channels = 0;
    for buffer in buffers {
        if buffer.mData.is_null() || buffer.mNumberChannels == 0 {
            continue;
        }
        let samples = unsafe { std::slice::from_raw_parts(buffer.mData.cast::<f32>(), buffer.mDataByteSize as usize / 4) };
        let frames = samples.chunks_exact(buffer.mNumberChannels as usize);
        sink.mono.resize(sink.mono.len().max(frames.len()), 0.0);
        for (mono, frame) in sink.mono.iter_mut().zip(frames) {
            *mono += frame.iter().sum::<f32>();
        }
        channels += buffer.mNumberChannels;
    }
    sink.mono.iter_mut().for_each(|sample| *sample /= channels.max(1) as f32);
    if !sink.mono.is_empty() {
        (sink.receive)(&sink.mono);
    }
    0
}

/// Everything the Mac plays, as a device that can be listened to. It is still heard as usual.
struct Tap {
    tap: AudioObjectID,
    aggregate: AudioObjectID,
}

impl Tap {
    fn new() -> Result<Self, CaptureError> {
        let mut this = Self { tap: 0, aggregate: 0 };
        unsafe {
            let description = CATapDescription::initStereoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &NSArray::new());
            description.setName(&NSString::from_str("LangSweet"));
            description.setPrivate(true);
            check("create the tap", AudioHardwareCreateProcessTap(Some(&description), &mut this.tap))?;

            // Taps are heard through a device made of them, visible only to this process.
            let tap = NSDictionary::from_retained_objects(
                &[&*key(kAudioSubTapUIDKey), &*key(kAudioSubTapDriftCompensationKey)],
                &[object(description.UUID().UUIDString()), object(NSNumber::new_bool(true))],
            );
            let properties = NSDictionary::from_retained_objects(
                &[
                    &*key(kAudioAggregateDeviceNameKey),
                    &*key(kAudioAggregateDeviceUIDKey),
                    &*key(kAudioAggregateDeviceIsPrivateKey),
                    &*key(kAudioAggregateDeviceTapAutoStartKey),
                    &*key(kAudioAggregateDeviceTapListKey),
                ],
                &[
                    object(NSString::from_str("LangSweet")),
                    object(NSString::from_str(&format!("io.github.phuongbv00.langsweet.{}", description.UUID().UUIDString()))),
                    object(NSNumber::new_bool(true)),
                    object(NSNumber::new_bool(true)),
                    object(NSArray::from_retained_slice(&[tap])),
                ],
            );
            // The same object, by its other name.
            let properties = &*Retained::as_ptr(&properties).cast::<CFDictionary>();
            check("create the device", AudioHardwareCreateAggregateDevice(properties, NonNull::from(&mut this.aggregate)))?;
        }
        Ok(this)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        unsafe {
            if self.aggregate != 0 {
                AudioHardwareDestroyAggregateDevice(self.aggregate);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
        }
    }
}

fn key(name: &CStr) -> Retained<NSString> {
    NSString::from_str(&name.to_string_lossy())
}

fn object<T: objc2::Message>(value: Retained<T>) -> Retained<AnyObject> {
    unsafe { Retained::cast_unchecked(value) }
}

fn default_microphone() -> Result<AudioObjectID, CaptureError> {
    let id = property(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal)?;
    if id == kAudioObjectUnknown { Err(CaptureError::Failed("there is no microphone".into())) } else { Ok(id) }
}

/// A property that is a plain C value of type `T`: all zeros must be a value of it.
fn property<T: Copy>(object: AudioObjectID, selector: u32, scope: u32) -> Result<T, CaptureError> {
    let address = AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain };
    let mut value = MaybeUninit::<T>::zeroed();
    let mut size = size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    check("read a property", status)?;
    Ok(unsafe { value.assume_init() })
}

fn check(what: &str, status: i32) -> Result<(), CaptureError> {
    match status {
        0 => Ok(()),
        status => Err(CaptureError::Failed(format!("could not {what} (Core Audio error {status})"))),
    }
}
