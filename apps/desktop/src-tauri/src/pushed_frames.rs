//! Camera frames the page draws itself (background effects) and hands to the
//! native call engine. The page composes each frame on a canvas, converts it
//! to I420 and pushes it here; the call reads them like the camera engine's
//! raw frames. Only the latest frame is kept: a slow encoder skips frames
//! instead of queueing them.

use disc_video::RawFrame;
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::Duration,
};

/// Larger than any camera quality the app sends (720p).
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;

const BAD_FRAME: &str = "Quadro da câmera inválido.";

#[derive(Default)]
struct State {
    /// Whether a call is reading; frames pushed while not are dropped.
    open: bool,
    sequence: u64,
    delivered: u64,
    latest: Option<Arc<RawFrame>>,
}

#[derive(Clone, Default)]
pub struct PushedFrames {
    inner: Arc<(Mutex<State>, Condvar)>,
}

/// Checks a pushed frame's size against its I420 bytes.
pub fn validate(width: u32, height: u32, bytes: usize) -> Result<(), &'static str> {
    if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
        return Err(BAD_FRAME);
    }
    if width > MAX_WIDTH || height > MAX_HEIGHT {
        return Err(BAD_FRAME);
    }
    let expected = (width as usize) * (height as usize) * 3 / 2;
    if bytes != expected {
        return Err(BAD_FRAME);
    }
    Ok(())
}

impl PushedFrames {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Starts accepting frames, forgetting any from an earlier call.
    pub fn open(&self) {
        let mut state = self.lock();
        *state = State {
            open: true,
            ..State::default()
        };
        self.inner.1.notify_all();
    }

    /// Stops accepting frames and wakes the reader.
    pub fn close(&self) {
        let mut state = self.lock();
        state.open = false;
        state.latest = None;
        self.inner.1.notify_all();
    }

    pub fn push(&self, width: u32, height: u32, i420: Vec<u8>) -> Result<(), &'static str> {
        validate(width, height, i420.len())?;
        let mut state = self.lock();
        if !state.open {
            return Ok(());
        }
        state.latest = Some(Arc::new(RawFrame {
            width,
            height,
            i420,
        }));
        state.sequence += 1;
        self.inner.1.notify_all();
        Ok(())
    }

    /// Waits up to `timeout` for a frame newer than the last one returned;
    /// `None` on timeout or once closed.
    pub fn next(&self, timeout: Duration) -> Option<Arc<RawFrame>> {
        let state = self.lock();
        let (mut state, _) = self
            .inner
            .1
            .wait_timeout_while(state, timeout, |state| {
                state.open && state.sequence == state.delivered
            })
            .unwrap_or_else(|error| error.into_inner());
        if !state.open || state.sequence == state.delivered {
            return None;
        }
        state.delivered = state.sequence;
        state.latest.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Vec<u8> {
        vec![0; (width * height * 3 / 2) as usize]
    }

    #[test]
    fn rejects_frames_whose_size_does_not_match() {
        assert!(validate(4, 2, 12).is_ok());
        assert!(validate(3, 2, 9).is_err());
        assert!(validate(4, 2, 11).is_err());
        assert!(validate(0, 2, 0).is_err());
        assert!(validate(MAX_WIDTH + 2, 2, (MAX_WIDTH as usize + 2) * 3).is_err());
    }

    #[test]
    fn hands_the_latest_frame_over_once() {
        let frames = PushedFrames::default();
        frames.open();
        frames.push(4, 2, frame(4, 2)).unwrap();
        frames.push(2, 2, frame(2, 2)).unwrap();
        let first = frames.next(Duration::from_millis(1)).unwrap();
        assert_eq!(first.width, 2);
        assert!(frames.next(Duration::from_millis(1)).is_none());
    }

    #[test]
    fn drops_frames_while_closed() {
        let frames = PushedFrames::default();
        frames.push(2, 2, frame(2, 2)).unwrap();
        frames.open();
        assert!(frames.next(Duration::from_millis(1)).is_none());
        frames.push(2, 2, frame(2, 2)).unwrap();
        frames.close();
        assert!(frames.next(Duration::from_millis(1)).is_none());
    }
}
