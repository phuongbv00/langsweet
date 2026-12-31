//! macOS: Core Audio, for the microphone and, with a process tap (macOS 14.4), for everything
//! the Mac plays. The tap follows the sound to whatever output is in use, headphones too.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::{NonNull, null};
use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::AnyThread;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString};

use super::{CaptureError, Microphone, Sound};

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
pub async fn permission(sound: &Sound) -> Result<(), CaptureError> {
    let allowed = match sound {
        Sound::Microphone(_) => microphone_allowed().await,
        // The system asks by itself when the tap starts.
        Sound::System => !system_audio_denied(),
    };
    if allowed { Ok(()) } else { Err(CaptureError::Denied(sound.clone())) }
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
    sound: Sound,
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
    pub fn open<S>(sound: &Sound, sink: impl FnOnce(u32) -> S) -> Result<Self, CaptureError>
    where
        S: FnMut(&[f32]) + Send + 'static,
    {
        let (id, tap) = match sound {
            Sound::Microphone(uid) => (microphone(uid.as_deref())?, None),
            Sound::System if !system_audio() => {
                return Err(CaptureError::Failed("computer audio requires macOS 14.4 or later".into()));
            }
            Sound::System => {
                let tap = Tap::new()?;
                (tap.aggregate, Some(tap))
            }
        };
        let format: AudioStreamBasicDescription = property(id, kAudioDevicePropertyStreamFormat, kAudioObjectPropertyScopeInput)?;
        let sink = Sink { receive: Box::new(sink(format.mSampleRate as u32)), mono: Vec::new() };
        let mut device = Self { sound: sound.clone(), id, proc: None, sink: Box::into_raw(Box::new(sink)), _tap: tap };
        unsafe {
            check("create", AudioDeviceCreateIOProcID(id, Some(on_sound), device.sink.cast(), NonNull::from(&mut device.proc)))?;
            check("start", AudioDeviceStart(id, device.proc))?;
        }
        Ok(device)
    }

    /// False once another microphone is the one to use, or this one is gone.
    pub fn current(&self) -> bool {
        match &self.sound {
            Sound::Microphone(uid) => microphone(uid.as_deref()).is_ok_and(|id| id == self.id),
            Sound::System => true,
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

/// How the ids of the devices below begin.
const TAP_UID: &str = "io.github.phuongbv00.langsweet.";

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
                    object(NSString::from_str(&format!("{TAP_UID}{}", description.UUID().UUIDString()))),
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

/// The microphone `uid`, else the system's default.
fn microphone(uid: Option<&str>) -> Result<AudioObjectID, CaptureError> {
    let chosen = |uid: &str| devices().into_iter().find(|&id| is_microphone(id) && text(id, kAudioDevicePropertyDeviceUID).as_deref() == Some(uid));
    uid.and_then(chosen).map_or_else(default_microphone, Ok)
}

/// Every microphone that is connected, by name.
pub fn microphones() -> Vec<Microphone> {
    let default = default_microphone().ok();
    let describe = |id| {
        let microphone = Microphone { id: text(id, kAudioDevicePropertyDeviceUID)?, name: text(id, kAudioObjectPropertyName)?, is_default: default == Some(id), bluetooth: is_bluetooth(id) };
        Some(microphone)
    };
    let mut microphones: Vec<_> = devices().into_iter().filter(|&id| is_microphone(id)).filter_map(describe).collect();
    microphones.sort_by_key(|microphone| microphone.name.to_lowercase());
    microphones
}

fn is_bluetooth(id: AudioObjectID) -> bool {
    property::<u32>(id, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal)
        .is_ok_and(|kind| kind == kAudioDeviceTransportTypeBluetooth || kind == kAudioDeviceTransportTypeBluetoothLE)
}

/// Calls `changed` whenever a device comes or goes, or another microphone becomes the default.
/// Only the first call counts.
pub fn watch_microphones(changed: impl Fn() + Send + Sync + 'static) {
    static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    // On a thread of Core Audio, which must not be held up.
    unsafe extern "C-unwind" fn listener(_: AudioObjectID, _: u32, _: NonNull<AudioObjectPropertyAddress>, _: *mut c_void) -> i32 {
        if let Some(changed) = CHANGED.get() {
            changed();
        }
        0
    }
    if CHANGED.set(Box::new(changed)).is_err() {
        return;
    }
    for selector in [kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultInputDevice] {
        let address = AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain,
        };
        let system = kAudioObjectSystemObject as AudioObjectID;
        let status = unsafe { AudioObjectAddPropertyListener(system, NonNull::from(&address), Some(listener), std::ptr::null_mut()) };
        if let Err(error) = check("watch the microphones", status) {
            log::warn!("{error:?}");
        }
    }
}

fn default_microphone() -> Result<AudioObjectID, CaptureError> {
    let id = property(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal)?;
    if id == kAudioObjectUnknown { Err(CaptureError::Failed("no microphone is connected".into())) } else { Ok(id) }
}

fn devices() -> Vec<AudioObjectID> {
    list(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal)
}

/// Whether sound comes in through this device, and people should see it. Aggregates that apps
/// make for themselves (LangSweet's own is one) are not microphones.
fn is_microphone(id: AudioObjectID) -> bool {
    let inputs: Vec<AudioObjectID> = list(id, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput);
    let hidden = property::<u32>(id, kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal).is_ok_and(|hidden| hidden != 0);
    let made_by_app = text(id, kAudioDevicePropertyDeviceUID)
        .is_none_or(|uid| uid.starts_with(TAP_UID) || uid.starts_with("CADefaultDeviceAggregate"));
    !inputs.is_empty() && !hidden && !made_by_app
}

/// A property that is a text.
fn text(object: AudioObjectID, selector: u32) -> Option<String> {
    let text: *mut NSString = property(object, selector, kAudioObjectPropertyScopeGlobal).ok()?;
    // A CFString, which is an NSString; whoever asks for it has to release it.
    unsafe { Retained::from_raw(text) }.map(|text| text.to_string())
}

/// A property that is a list of objects; empty if it cannot be read.
fn list(object: AudioObjectID, selector: u32, scope: u32) -> Vec<AudioObjectID> {
    let address = AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain };
    let mut size = 0;
    if unsafe { AudioObjectGetPropertyDataSize(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size)) } != 0 {
        return Vec::new();
    }
    let mut ids = vec![kAudioObjectUnknown; size as usize / size_of::<AudioObjectID>()];
    let Some(first) = NonNull::new(ids.as_mut_ptr()).filter(|_| !ids.is_empty()) else { return Vec::new() };
    if unsafe { AudioObjectGetPropertyData(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size), first.cast()) } != 0 {
        return Vec::new();
    }
    // It may have become shorter since its size was asked.
    ids.truncate(size as usize / size_of::<AudioObjectID>());
    ids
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
