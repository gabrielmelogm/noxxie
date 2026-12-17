//! System audio on macOS: an audio-only ScreenCaptureKit stream of the whole
//! system, leaving out what this app plays (macOS 14 and later).
//!
//! ScreenCaptureKit cannot capture audio without a video source before
//! macOS 15, so the stream asks for a tiny, rarely updated picture of the
//! main display and never adds an output for it. Needs the screen recording
//! permission, like sharing the screen itself.

use crate::system::{
    interleaved_to_stereo, planar_to_stereo, ChunkSink, Pacer, CHANNELS, CHUNK_SAMPLES, RATE,
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    AllocAnyThread, DefinedClass,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved, kAudioFormatLinearPCM, AudioBuffer,
    AudioBufferList,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
    CMAudioFormatDescriptionGetStreamBasicDescription, CMBlockBuffer, CMSampleBuffer, CMTime,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamErrorCode,
    SCStreamOutput, SCStreamOutputType,
};
use std::{
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const FAILED: &str = "Não foi possível capturar o áudio do computador. \
                      A tela será compartilhada sem áudio.";
/// A stable code: the app shows it in its language, with a button that
/// opens Screen Recording in System Settings (`nativeError.ts`).
const DENIED: &str = "screen_capture_denied";
const NOT_RESPONDING: &str = "O macOS não respondeu ao iniciar a captura do áudio do computador.";

/// The permission prompt may be on screen while ScreenCaptureKit answers.
const CONTENT_TIMEOUT: Duration = Duration::from_secs(10);
const START_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(5);
/// Captured buffers waiting for the pacer; about 2 s of audio at the
/// usual 10-20 ms per buffer. Beyond that new audio is dropped.
const QUEUE: usize = 128;
/// The unavoidable video: 2x2 pixels, at most once a second.
const VIDEO_SIDE: usize = 2;

/// Objective-C objects handed across threads: ScreenCaptureKit's objects
/// are safe to use from any thread, but the bindings do not mark them so.
struct Sendable<T>(T);
// SAFETY: only used for ScreenCaptureKit objects, documented as usable from
// any thread (its completion handlers run on arbitrary queues).
unsafe impl<T> Send for Sendable<T> {}

/// What an `NSError` says, for the log and to recognize a refused permission.
struct Failure {
    code: isize,
    detail: String,
}

impl Failure {
    /// Safety: `error` must be null or point to a valid `NSError`.
    unsafe fn from_ptr(error: *mut NSError) -> Option<Self> {
        // SAFETY: per this function's contract.
        unsafe { error.as_ref() }.map(Self::new)
    }

    fn new(error: &NSError) -> Self {
        Self {
            code: error.code(),
            detail: format!(
                "{} ({} {})",
                error.localizedDescription(),
                error.domain(),
                error.code()
            ),
        }
    }

    /// Logs the details and returns what the UI may show.
    fn message(&self, step: &str) -> String {
        eprintln!("[system-audio] {step}: {}", self.detail);
        if self.code == SCStreamErrorCode::UserDeclined.0 {
            DENIED.into()
        } else {
            FAILED.into()
        }
    }
}

struct OutputIvars {
    audio: SyncSender<Vec<f32>>,
}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - `AudioOutput` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "NoxxieSystemAudioOutput"]
    #[ivars = OutputIvars]
    struct AudioOutput;

    unsafe impl NSObjectProtocol for AudioOutput {}

    unsafe impl SCStreamOutput for AudioOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output(
            &self,
            _stream: &SCStream,
            buffer: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            if kind != SCStreamOutputType::Audio {
                return;
            }
            if let Some(samples) = stereo_samples(buffer) {
                // Full means the pacer thread is stuck or gone: drop audio
                // rather than block ScreenCaptureKit's queue.
                let _ = self.ivars().audio.try_send(samples);
            }
        }
    }
);

impl AudioOutput {
    fn new(audio: SyncSender<Vec<f32>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars { audio });
        // SAFETY: NSObject's `init` on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The audio in a sample buffer as interleaved stereo `f32`, or `None` when
/// it holds nothing usable.
fn stereo_samples(buffer: &CMSampleBuffer) -> Option<Vec<f32>> {
    // SAFETY: `buffer` is a valid sample buffer for the whole call; every
    // pointer read below comes from Core Media for that buffer, and the
    // audio stays alive while `_block` (its retained backing) does.
    unsafe {
        if !buffer.is_valid() || !buffer.data_is_ready() {
            return None;
        }
        let format = buffer.format_description()?;
        let description = CMAudioFormatDescriptionGetStreamBasicDescription(&format).as_ref()?;
        if description.mFormatID != kAudioFormatLinearPCM
            || description.mFormatFlags & kAudioFormatFlagIsFloat == 0
            || description.mBitsPerChannel != 32
        {
            return None;
        }
        let flags = kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment;
        // First ask how large the buffer list is: one entry per channel when
        // the audio is not interleaved.
        let mut size = 0;
        let status = buffer.audio_buffer_list_with_retained_block_buffer(
            &mut size,
            ptr::null_mut(),
            0,
            None,
            None,
            flags,
            ptr::null_mut(),
        );
        if status != 0 || size < std::mem::size_of::<AudioBufferList>() {
            return None;
        }
        // `u64` storage keeps the list's pointers aligned.
        let mut storage = vec![0_u64; size.div_ceil(8)];
        let list = storage.as_mut_ptr().cast::<AudioBufferList>();
        let mut block: *mut CMBlockBuffer = ptr::null_mut();
        let status = buffer.audio_buffer_list_with_retained_block_buffer(
            ptr::null_mut(),
            list,
            size,
            None,
            None,
            flags,
            &mut block,
        );
        let _block = NonNull::new(block).map(|block| CFRetained::from_raw(block));
        if status != 0 {
            return None;
        }
        let count = (*list).mNumberBuffers as usize;
        let first = ptr::addr_of!((*list).mBuffers).cast::<AudioBuffer>();
        let room = (size - std::mem::offset_of!(AudioBufferList, mBuffers))
            / std::mem::size_of::<AudioBuffer>();
        let buffers = std::slice::from_raw_parts(first, count.min(room));
        let channels: Vec<&[f32]> = buffers
            .iter()
            .map(|buffer| {
                if buffer.mData.is_null() {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(
                        buffer.mData.cast::<f32>(),
                        buffer.mDataByteSize as usize / std::mem::size_of::<f32>(),
                    )
                }
            })
            .collect();
        let mut out = Vec::with_capacity(CHUNK_SAMPLES);
        if description.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0 {
            planar_to_stereo(&channels, &mut out);
        } else if let Some(samples) = channels.first() {
            interleaved_to_stereo(samples, description.mChannelsPerFrame as usize, &mut out);
        }
        Some(out)
    }
}

/// What can be captured; asking for it shows the permission prompt the
/// first time.
fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    type Answer = Result<Sendable<Retained<SCShareableContent>>, Option<Failure>>;
    let (done, answer) = mpsc::channel::<Answer>();
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: ScreenCaptureKit passes valid or null pointers.
            let result = match unsafe { Retained::retain(content) } {
                Some(content) => Ok(Sendable(content)),
                None => Err(unsafe { Failure::from_ptr(error) }),
            };
            let _ = done.send(result);
        },
    );
    // SAFETY: the handler matches the signature ScreenCaptureKit expects.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&handler) };
    match answer.recv_timeout(CONTENT_TIMEOUT) {
        Ok(Ok(content)) => Ok(content.0),
        Ok(Err(Some(failure))) => Err(failure.message("shareable content")),
        Ok(Err(None)) => {
            eprintln!("[system-audio] shareable content: no content and no error");
            Err(FAILED.into())
        }
        Err(_) => Err(NOT_RESPONDING.into()),
    }
}

/// Runs a ScreenCaptureKit call that reports through a completion handler
/// and waits for it.
fn complete(
    step: &str,
    timeout: Duration,
    call: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>),
) -> Result<(), String> {
    let (done, answer) = mpsc::channel::<Option<Failure>>();
    let handler = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: ScreenCaptureKit passes a valid or null error.
        let _ = done.send(unsafe { Failure::from_ptr(error) });
    });
    call(&handler);
    match answer.recv_timeout(timeout) {
        Ok(None) => Ok(()),
        Ok(Some(failure)) => Err(failure.message(step)),
        Err(_) => Err(NOT_RESPONDING.into()),
    }
}

fn open(audio: SyncSender<Vec<f32>>) -> Result<Stream, String> {
    let content = shareable_content()?;
    // SAFETY: plain ScreenCaptureKit calls with valid, retained arguments.
    unsafe {
        // System audio does not depend on the display; any one will do.
        let Some(display) = content.displays().firstObject() else {
            eprintln!("[system-audio] no display to attach the stream to");
            return Err(FAILED.into());
        };
        let filter = SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::new(),
        );
        let config = SCStreamConfiguration::new();
        config.setWidth(VIDEO_SIDE);
        config.setHeight(VIDEO_SIDE);
        config.setMinimumFrameInterval(CMTime::new(1, 1));
        config.setQueueDepth(3);
        config.setShowsCursor(false);
        config.setCapturesAudio(true);
        config.setSampleRate(RATE as isize);
        config.setChannelCount(CHANNELS as isize);
        // Leaves out the call and the app's sounds, so nobody hears
        // themselves back.
        config.setExcludesCurrentProcessAudio(true);

        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &config,
            None,
        );
        let output = AudioOutput::new(audio);
        let queue = DispatchQueue::new("app.noxxie.system-audio", None);
        if let Err(error) = stream.addStreamOutput_type_sampleHandlerQueue_error(
            ProtocolObject::from_ref(&*output),
            SCStreamOutputType::Audio,
            Some(&queue),
        ) {
            return Err(Failure::new(&error).message("add output"));
        }
        if let Err(error) = complete("start", START_TIMEOUT, |handler| {
            stream.startCaptureWithCompletionHandler(Some(handler));
        }) {
            // A late start would keep capturing with nobody to stop it (and the
            // recording indicator on); stopping a stream that never started is harmless.
            stream.stopCaptureWithCompletionHandler(None);
            return Err(error);
        }
        Ok(Stream {
            stream: Sendable(stream),
            _output: Sendable(output),
            _queue: Sendable(queue),
        })
    }
}

/// The running ScreenCaptureKit stream and what it calls into.
struct Stream {
    stream: Sendable<Retained<SCStream>>,
    _output: Sendable<Retained<AudioOutput>>,
    _queue: Sendable<DispatchRetained<DispatchQueue>>,
}

impl Stream {
    fn stop(&self) {
        let stream = &self.stream.0;
        let result = complete("stop", STOP_TIMEOUT, |handler| {
            // SAFETY: stopping a stream we started.
            unsafe { stream.stopCaptureWithCompletionHandler(Some(handler)) };
        });
        if let Err(error) = result {
            eprintln!("[system-audio] stop: {error}");
        }
    }
}

/// Feeds captured audio to the pacer and keeps the silence going.
fn pace(audio: Receiver<Vec<f32>>, sink: ChunkSink, stop: Arc<AtomicBool>) {
    let mut pacer = Pacer::new(sink, Instant::now());
    while !stop.load(Ordering::Relaxed) {
        match audio.recv_timeout(POLL) {
            Ok(samples) => pacer.push(&samples, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        pacer.tick(Instant::now());
    }
}

pub(crate) struct Capture {
    stream: Stream,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start(sink: ChunkSink) -> Result<Self, String> {
        let (sender, audio) = mpsc::sync_channel(QUEUE);
        let stream = open(sender)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::Builder::new()
            .name("disc-system-audio".into())
            .spawn(move || pace(audio, sink, flag));
        match thread {
            Ok(thread) => Ok(Self {
                stream,
                stop,
                thread: Some(thread),
            }),
            Err(error) => {
                eprintln!("[system-audio] thread: {error}");
                stream.stop();
                Err(FAILED.into())
            }
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stream.stop();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
