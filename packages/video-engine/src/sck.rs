//! macOS screen capture: ScreenCaptureKit (macOS 14+).
//!
//! The system picker (`SCContentSharingPicker`) chooses a display or a
//! window, like the ScreenCast portal on Linux and `GraphicsCapturePicker`
//! on Windows. Content chosen there needs no Screen Recording permission.
//! The picked filter feeds an `SCStream` that scales the frames down to the
//! requested size itself and delivers them as full-range NV12 with the
//! BT.601 matrix, which is what JPEG stores: each frame admitted by the
//! frame-rate limit is encoded on the stream's serial sample queue, with no
//! colour conversion. While a frame is being encoded the stream drops newer
//! ones (`queueDepth`), so a slow encode skips frames instead of adding
//! latency.

use crate::backend::FrameSink;
use crate::format::Nv12;
use crate::screen::{
    fit, CancelToken, ScreenBackend, ScreenRequest, ScreenSource, SourceKind, Throttle,
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, AllocAnyThread, DefinedClass,
    Message,
};
use objc2_core_foundation::CFString;
use objc2_core_graphics::kCGDisplayStreamYCbCrMatrix_ITU_R_601_4;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVReturnSuccess, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSError, NSNumber, NSObject, NSObjectProtocol, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCContentSharingPicker, SCContentSharingPickerConfiguration,
    SCContentSharingPickerMode, SCContentSharingPickerObserver, SCFrameStatus,
    SCShareableContentStyle, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamErrorCode,
    SCStreamErrorDomain, SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Mutex,
    },
    time::{Duration, Instant},
};

/// How often a pending picker checks whether the UI cancelled it.
const PICK_POLL: Duration = Duration::from_millis(25);
/// How long the stream may take to start or stop before it is given up on.
const START_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
/// Frames the stream keeps for us: one being encoded, one waiting, one
/// spare so the system never stalls on us.
const QUEUE_DEPTH: isize = 3;
/// Screens carry text; a lower quality smears it (same as Linux/Windows).
const JPEG_QUALITY: u8 = 80;

const PICKER_FAILED: &str = "Não foi possível abrir o seletor de tela do macOS.";
const START_FAILED: &str = "Não foi possível iniciar a captura da tela.";
/// A stable code: the app shows it in its language, with a button that
/// opens Screen Recording in System Settings (`nativeError.ts`).
const DENIED: &str = "screen_capture_denied";
const ENDED: &str = "O compartilhamento de tela foi encerrado.";

/// The message the UI shows for a ScreenCaptureKit error; the details go to
/// the log only.
fn describe(context: &str, error: &NSError, fallback: &'static str) -> &'static str {
    eprintln!(
        "disc-video: {context}: {} {} ({})",
        error.domain(),
        error.code(),
        error.localizedDescription()
    );
    if *error.domain() != *unsafe { SCStreamErrorDomain } {
        return fallback;
    }
    message_for(SCStreamErrorCode(error.code()), fallback)
}

fn message_for(code: SCStreamErrorCode, fallback: &'static str) -> &'static str {
    match code {
        SCStreamErrorCode::UserDeclined | SCStreamErrorCode::MissingEntitlements => DENIED,
        SCStreamErrorCode::UserStopped
        | SCStreamErrorCode::SystemStoppedStream
        | SCStreamErrorCode::NoCaptureSource => ENDED,
        _ => fallback,
    }
}

/// Moves Objective-C objects into blocks run on another queue. Only used
/// for objects ScreenCaptureKit documents as usable from any thread (the
/// picker, filters, our own observer) or handed over without concurrent use.
struct Unshared<T>(T);

// SAFETY: see the type's documentation.
unsafe impl<T> Send for Unshared<T> {}

/// What the picker answered.
enum Pick {
    Chosen(Unshared<Retained<SCContentFilter>>),
    Cancelled,
    Failed(&'static str),
}

struct ObserverIvars {
    /// Taken by the first answer: later ones (e.g. from the menu bar while
    /// sharing) are ignored.
    answer: Mutex<Option<Sender<Pick>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does
    // not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "DiscVideoPickerObserver"]
    #[ivars = ObserverIvars]
    struct PickerObserver;

    unsafe impl NSObjectProtocol for PickerObserver {}

    unsafe impl SCContentSharingPickerObserver for PickerObserver {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        fn did_cancel(&self, _picker: &SCContentSharingPicker, stream: Option<&SCStream>) {
            if stream.is_none() {
                self.answer(Pick::Cancelled);
            }
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        fn did_update(
            &self,
            _picker: &SCContentSharingPicker,
            filter: &SCContentFilter,
            stream: Option<&SCStream>,
        ) {
            if stream.is_none() {
                self.answer(Pick::Chosen(Unshared(filter.retain())));
            }
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        fn start_did_fail(&self, error: &NSError) {
            self.answer(Pick::Failed(describe("picker", error, PICKER_FAILED)));
        }
    }
);

impl PickerObserver {
    fn new(answer: Sender<Pick>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ObserverIvars {
            answer: Mutex::new(Some(answer)),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn answer(&self, pick: Pick) {
        let sender = self
            .ivars()
            .answer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(pick);
        }
    }
}

/// The picker while it is shown and while its pick is shared: the system
/// keeps offering to change or stop the sharing (menu bar) while active.
/// Dropping it removes the observer and deactivates the picker.
struct PickerSession {
    observer: Retained<PickerObserver>,
}

impl PickerSession {
    /// Shows the picker for one display or one window. AppKit UI: it runs on
    /// the main queue, and the answer comes through the observer.
    fn present(answer: Sender<Pick>) -> Self {
        let observer = PickerObserver::new(answer);
        let shown = Unshared(observer.clone());
        DispatchQueue::main().exec_async(move || {
            let observer = shown;
            unsafe {
                let picker = SCContentSharingPicker::sharedPicker();
                let configuration = SCContentSharingPickerConfiguration::new();
                configuration.setAllowedPickerModes(
                    SCContentSharingPickerMode::SingleWindow
                        | SCContentSharingPickerMode::SingleDisplay,
                );
                // The stream is never handed back to the picker.
                configuration.setAllowsChangingSelectedContent(false);
                picker.setDefaultConfiguration(&configuration);
                picker.addObserver(ProtocolObject::from_ref(&*observer.0));
                picker.setActive(true);
                picker.present();
            }
        });
        Self { observer }
    }
}

impl Drop for PickerSession {
    fn drop(&mut self) {
        // Ignore anything the picker still says.
        self.observer.answer(Pick::Cancelled);
        let observer = Unshared(self.observer.clone());
        // Queued after `present`, so it always runs after it.
        DispatchQueue::main().exec_async(move || {
            let observer = observer;
            unsafe {
                let picker = SCContentSharingPicker::sharedPicker();
                picker.removeObserver(ProtocolObject::from_ref(&*observer.0));
                picker.setActive(false);
            }
        });
    }
}

/// Shows the system picker and waits for the user, polling `cancel`.
/// `Ok(None)` when dismissed or cancelled.
fn pick(
    cancel: &CancelToken,
) -> Result<Option<(PickerSession, Retained<SCContentFilter>)>, String> {
    let (answer, answers) = mpsc::channel();
    let session = PickerSession::present(answer);
    loop {
        match answers.recv_timeout(PICK_POLL) {
            Ok(Pick::Chosen(filter)) => return Ok(Some((session, filter.0))),
            Ok(Pick::Cancelled) | Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Ok(Pick::Failed(message)) => return Err(message.into()),
            // Dropping the session takes the picker down.
            Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => return Ok(None),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Starts ScreenCaptureKit captures from the system picker.
pub struct SckBackend;

impl SckBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

impl ScreenBackend for SckBackend {
    type Stream = SckStream;

    fn open(
        &mut self,
        request: &ScreenRequest,
        cancel: &CancelToken,
        sink: FrameSink,
    ) -> Result<Option<(SckStream, ScreenSource)>, String> {
        let Some((session, filter)) = pick(cancel)? else {
            return Ok(None);
        };
        let kind = match unsafe { filter.style() } {
            SCShareableContentStyle::Display => SourceKind::Monitor,
            SCShareableContentStyle::Window => SourceKind::Window,
            _ => SourceKind::Unknown,
        };
        let size = pixel_size(&filter);
        let max = (request.max_width, request.max_height);
        let output = fit(size.unwrap_or(max), max);
        let stream = SckStream::start(&filter, request, output, sink, session)?;
        Ok(Some((
            stream,
            ScreenSource {
                kind,
                size,
                // `contentRect` is not documented to be in the global
                // desktop space, so the position stays unknown.
                position: None,
            },
        )))
    }
}

/// The picked content's size in pixels (points × backing scale).
fn pixel_size(filter: &SCContentFilter) -> Option<(u32, u32)> {
    let (rect, scale) = unsafe { (filter.contentRect(), filter.pointPixelScale()) };
    let pixels = |points: f64| {
        let value = (points * f64::from(scale)).round();
        (value >= 1.0 && value <= f64::from(u32::MAX)).then_some(value as u32)
    };
    Some((pixels(rect.size.width)?, pixels(rect.size.height)?))
}

struct OutputIvars {
    sink: FrameSink,
    throttle: Mutex<Throttle>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class does
    // not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "DiscVideoScreenOutput"]
    #[ivars = OutputIvars]
    struct ScreenOutput;

    unsafe impl NSObjectProtocol for ScreenOutput {}

    unsafe impl SCStreamOutput for ScreenOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(
            &self,
            _stream: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            if kind == SCStreamOutputType::Screen {
                self.frame(sample);
            }
        }
    }

    unsafe impl SCStreamDelegate for ScreenOutput {
        #[unsafe(method(stream:didStopWithError:))]
        fn did_stop(&self, _stream: &SCStream, error: &NSError) {
            // The user stopped it from the menu bar, the window closed, the
            // display went away...
            self.ivars()
                .sink
                .fail(describe("screen capture ended", error, ENDED));
        }
    }
);

impl ScreenOutput {
    fn new(sink: FrameSink, frame_rate: u32) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars {
            sink,
            throttle: Mutex::new(Throttle::new(frame_rate)),
        });
        unsafe { msg_send![super(this), init] }
    }

    /// Runs on the stream's serial sample queue.
    fn frame(&self, sample: &CMSampleBuffer) {
        // Idle (unchanged screen), blank and suspended frames carry no image.
        if !is_complete(sample) {
            return;
        }
        // Throttle on arrival time, before any encode (see the Linux
        // pipeline: limiting after the work skews the rate).
        let admitted = self
            .ivars()
            .throttle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .admit(Instant::now());
        if !admitted {
            return;
        }
        let Some(buffer) = (unsafe { sample.image_buffer() }) else {
            return;
        };
        // A frame that fails to encode is skipped; the next one replaces it.
        if let Some(jpeg) = encode(&buffer) {
            self.ivars().sink.publish(&jpeg);
        }
    }
}

/// Whether the sample is a new picture (`SCFrameStatusComplete`).
fn is_complete(sample: &CMSampleBuffer) -> bool {
    let Some(attachments) = (unsafe { sample.sample_attachments_array(false) }) else {
        return false;
    };
    if attachments.count() < 1 {
        return false;
    }
    unsafe {
        let info = attachments.value_at_index(0);
        if info.is_null() {
            return false;
        }
        // A CFDictionary of NSString keys and CFNumber (NSNumber) values.
        let info = &*info.cast::<objc2_core_foundation::CFDictionary>();
        let key: *const NSString = SCStreamFrameInfoStatus;
        let status = info.value(key.cast());
        if status.is_null() {
            return false;
        }
        let status = &*status.cast::<NSNumber>();
        SCFrameStatus(status.integerValue()) == SCFrameStatus::Complete
    }
}

/// Encodes a locked NV12 pixel buffer to JPEG.
fn encode(buffer: &CVPixelBuffer) -> Option<Vec<u8>> {
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        || CVPixelBufferGetPlaneCount(buffer) != 2
    {
        return None;
    }
    let flags = CVPixelBufferLockFlags::ReadOnly;
    if unsafe { CVPixelBufferLockBaseAddress(buffer, flags) } != kCVReturnSuccess {
        return None;
    }
    let plane = |index: usize| -> Option<&[u8]> {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, index);
        let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, index);
        let rows = CVPixelBufferGetHeightOfPlane(buffer, index);
        // SAFETY: the base address stays valid while the buffer is locked,
        // and a plane spans `rows` rows of `stride` bytes.
        (!base.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(base.cast::<u8>(), stride * rows) })
    };
    let jpeg = plane(0).zip(plane(1)).and_then(|(luma, chroma)| {
        Nv12 {
            width: CVPixelBufferGetWidth(buffer),
            height: CVPixelBufferGetHeight(buffer),
            luma,
            luma_stride: CVPixelBufferGetBytesPerRowOfPlane(buffer, 0),
            chroma,
            chroma_stride: CVPixelBufferGetBytesPerRowOfPlane(buffer, 1),
        }
        .jpeg(JPEG_QUALITY)
    });
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    jpeg
}

/// Waits for a ScreenCaptureKit completion handler; `None` on timeout.
fn completion(
    timeout: Duration,
    call: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>),
    context: &'static str,
    fallback: &'static str,
) -> Option<Result<(), &'static str>> {
    let (done, finished): (Sender<_>, Receiver<_>) = mpsc::channel();
    let handler = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the handler gets a valid error or null.
        let result = match unsafe { error.as_ref() } {
            Some(error) => Err(describe(context, error, fallback)),
            None => Ok(()),
        };
        let _ = done.send(result);
    });
    call(&handler);
    finished.recv_timeout(timeout).ok()
}

/// A running capture. Dropping it stops the stream (and the system's
/// sharing indicator) and lets the picker go.
pub struct SckStream {
    stream: Retained<SCStream>,
    output: Retained<ScreenOutput>,
    queue: DispatchRetained<DispatchQueue>,
    _session: PickerSession,
}

impl SckStream {
    fn start(
        filter: &SCContentFilter,
        request: &ScreenRequest,
        (width, height): (u32, u32),
        sink: FrameSink,
        session: PickerSession,
    ) -> Result<Self, String> {
        let configuration = unsafe { SCStreamConfiguration::new() };
        let frame_rate = request.frame_rate.max(1);
        unsafe {
            configuration.setWidth(width as usize);
            configuration.setHeight(height as usize);
            configuration.setScalesToFit(true);
            configuration.setPreservesAspectRatio(true);
            configuration.setMinimumFrameInterval(CMTime::new(1, frame_rate as i32));
            configuration.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
            let matrix: &CFString = kCGDisplayStreamYCbCrMatrix_ITU_R_601_4;
            configuration.setColorMatrix(matrix);
            configuration.setShowsCursor(request.cursor);
            configuration.setQueueDepth(QUEUE_DEPTH);
        }

        let output = ScreenOutput::new(sink, frame_rate);
        let queue = DispatchQueue::new("disc-screen-frames", DispatchQueueAttr::SERIAL);
        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                &configuration,
                Some(ProtocolObject::from_ref(&*output)),
            )
        };
        unsafe {
            stream.addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*output),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
        }
        .map_err(|error| describe("addStreamOutput", &error, START_FAILED).to_string())?;

        let started = completion(
            START_TIMEOUT,
            |handler| unsafe { stream.startCaptureWithCompletionHandler(Some(handler)) },
            "startCapture",
            START_FAILED,
        );
        match started {
            Some(Ok(())) => Ok(Self {
                stream,
                output,
                queue,
                _session: session,
            }),
            Some(Err(message)) => Err(message.into()),
            None => {
                eprintln!("disc-video: startCapture timed out");
                // In case it starts after all.
                unsafe { stream.stopCaptureWithCompletionHandler(None) };
                Err(START_FAILED.into())
            }
        }
    }
}

impl Drop for SckStream {
    fn drop(&mut self) {
        let stopped = completion(
            STOP_TIMEOUT,
            |handler| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(handler)) },
            "stopCapture",
            START_FAILED,
        );
        if stopped.is_none() {
            eprintln!("disc-video: stopCapture timed out");
        }
        let output = ProtocolObject::from_ref(&*self.output);
        let _ = unsafe {
            self.stream
                .removeStreamOutput_type_error(output, SCStreamOutputType::Screen)
        };
        // Waits for a frame still being encoded, so nothing of this capture
        // runs after it is gone.
        self.queue.exec_sync(|| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_and_ending_errors_have_their_own_messages() {
        assert_eq!(
            message_for(SCStreamErrorCode::UserDeclined, START_FAILED),
            DENIED
        );
        assert_eq!(
            message_for(SCStreamErrorCode::UserStopped, START_FAILED),
            ENDED
        );
        assert_eq!(
            message_for(SCStreamErrorCode::SystemStoppedStream, START_FAILED),
            ENDED
        );
        assert_eq!(
            message_for(SCStreamErrorCode::InternalError, START_FAILED),
            START_FAILED
        );
    }
}
