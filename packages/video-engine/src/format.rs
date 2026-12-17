//! Platform-independent choice of the capture mode and frame validation.

/// Largest preview size requested from the camera.
pub const MAX_WIDTH: u32 = 1280;
pub const MAX_HEIGHT: u32 = 720;
/// Below this rate motion looks choppy, so a smaller smooth mode wins.
pub const SMOOTH_FPS: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Compressed by the camera; frames are forwarded without decoding.
    Jpeg,
    /// Uncompressed in system memory; encoded to JPEG by the engine.
    Raw,
}

/// One size and pixel format a camera offers, with its best frame rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub encoding: Encoding,
    /// GStreamer raw format name (e.g. `YUY2`); `None` for JPEG.
    pub raw_format: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Frame rate as a fraction, as the caps express it.
    pub fps_numerator: i32,
    pub fps_denominator: i32,
}

impl Mode {
    pub fn fps(&self) -> f64 {
        if self.fps_denominator == 0 {
            0.0
        } else {
            f64::from(self.fps_numerator) / f64::from(self.fps_denominator)
        }
    }

    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    fn fits(&self) -> bool {
        self.width <= MAX_WIDTH && self.height <= MAX_HEIGHT
    }
}

/// Smoothness first, then JPEG (no conversion), then size, then rate.
/// If every mode is larger than the preview limit, the smallest one wins.
pub fn choose(modes: &[Mode]) -> Option<Mode> {
    let best = modes.iter().filter(|mode| mode.fits()).max_by(|a, b| {
        let key = |mode: &Mode| {
            (
                mode.fps() >= SMOOTH_FPS,
                mode.encoding == Encoding::Jpeg,
                mode.area(),
            )
        };
        key(a).cmp(&key(b)).then(a.fps().total_cmp(&b.fps()))
    });
    best.or_else(|| modes.iter().min_by_key(|mode| mode.area()))
        .cloned()
}

/// Cameras sometimes deliver truncated MJPEG frames; drawing them shows
/// garbage, so they are dropped. Trailing zero padding is allowed.
pub fn is_complete_jpeg(data: &[u8]) -> bool {
    let end = data
        .iter()
        .rposition(|&byte| byte != 0)
        .map_or(0, |index| index + 1);
    data.len() >= 4 && data.starts_with(&[0xFF, 0xD8]) && data[..end].ends_with(&[0xFF, 0xD9])
}

/// A borrowed NV12 picture (a luma plane, then one plane of interleaved Cb/Cr
/// samples at half the size) in full range with the BT.601 matrix, e.g. as
/// ScreenCaptureKit delivers it when asked for `420f`. Those are JPEG's own
/// samples, so it is encoded without any colour conversion. Rows may be
/// padded (`*_stride` bytes apart).
#[cfg(any(target_os = "macos", test))]
pub(crate) struct Nv12<'a> {
    pub width: usize,
    pub height: usize,
    pub luma: &'a [u8],
    pub luma_stride: usize,
    pub chroma: &'a [u8],
    pub chroma_stride: usize,
}

#[cfg(any(target_os = "macos", test))]
impl Nv12<'_> {
    /// Bytes of one row of interleaved chroma (odd widths round up).
    fn chroma_row(&self) -> usize {
        self.width.div_ceil(2) * 2
    }

    /// Whether the planes hold every row the dimensions promise.
    fn is_valid(&self) -> bool {
        let rows = self.height.div_ceil(2);
        let holds = |plane: &[u8], stride: usize, row: usize, rows: usize| {
            stride >= row
                && stride
                    .checked_mul(rows - 1)
                    .and_then(|start| start.checked_add(row))
                    .is_some_and(|needed| plane.len() >= needed)
        };
        self.width > 0
            && self.height > 0
            && u16::try_from(self.width).is_ok()
            && u16::try_from(self.height).is_ok()
            && holds(self.luma, self.luma_stride, self.width, self.height)
            && holds(self.chroma, self.chroma_stride, self.chroma_row(), rows)
    }

    /// The picture as a JPEG; `None` when the planes are too small for the
    /// dimensions or the encoder fails.
    pub fn jpeg(&self, quality: u8) -> Option<Vec<u8>> {
        if !self.is_valid() {
            return None;
        }
        let mut out = Vec::with_capacity(self.width * self.height / 8);
        jpeg_encoder::Encoder::new(&mut out, quality)
            .encode_image(Nv12Rows(self))
            .ok()?;
        Some(out)
    }
}

/// Feeds a validated [`Nv12`] to the encoder row by row.
#[cfg(any(target_os = "macos", test))]
struct Nv12Rows<'a, 'b>(&'a Nv12<'b>);

#[cfg(any(target_os = "macos", test))]
impl jpeg_encoder::ImageBuffer for Nv12Rows<'_, '_> {
    fn get_jpeg_color_type(&self) -> jpeg_encoder::JpegColorType {
        jpeg_encoder::JpegColorType::Ycbcr
    }

    fn width(&self) -> u16 {
        self.0.width as u16
    }

    fn height(&self) -> u16 {
        self.0.height as u16
    }

    fn fill_buffers(&self, row: u16, buffers: &mut [Vec<u8>; 4]) {
        let picture = self.0;
        let row = usize::from(row);
        buffers[0].extend_from_slice(&picture.luma[row * picture.luma_stride..][..picture.width]);
        let chroma = &picture.chroma[(row / 2) * picture.chroma_stride..][..picture.chroma_row()];
        // Each chroma sample twice; the encoder averages the pair back to 4:2:0.
        for (buffer, offset) in [(1, 0), (2, 1)] {
            buffers[buffer].extend(
                chroma
                    .iter()
                    .skip(offset)
                    .step_by(2)
                    .flat_map(|&value| [value; 2])
                    .take(picture.width),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::ImageBuffer;

    fn mode(encoding: Encoding, width: u32, height: u32, fps: i32) -> Mode {
        Mode {
            raw_format: (encoding == Encoding::Raw).then(|| "YUY2".into()),
            encoding,
            width,
            height,
            fps_numerator: fps,
            fps_denominator: 1,
        }
    }

    #[test]
    fn prefers_smooth_jpeg_at_the_preview_limit() {
        // Modes a Logitech C920 offers through PipeWire.
        let modes = [
            mode(Encoding::Raw, 640, 480, 30),
            mode(Encoding::Raw, 1280, 720, 10),
            mode(Encoding::Raw, 1920, 1080, 5),
            mode(Encoding::Jpeg, 640, 480, 30),
            mode(Encoding::Jpeg, 1280, 720, 30),
            mode(Encoding::Jpeg, 1920, 1080, 30),
        ];
        assert_eq!(choose(&modes), Some(mode(Encoding::Jpeg, 1280, 720, 30)));
    }

    #[test]
    fn smoothness_beats_resolution_and_encoding() {
        let modes = [
            mode(Encoding::Jpeg, 1280, 720, 5),
            mode(Encoding::Raw, 1280, 720, 10),
            mode(Encoding::Raw, 640, 480, 30),
        ];
        assert_eq!(choose(&modes), Some(mode(Encoding::Raw, 640, 480, 30)));
    }

    #[test]
    fn raw_only_camera_uses_its_largest_smooth_mode() {
        let modes = [
            mode(Encoding::Raw, 320, 240, 30),
            mode(Encoding::Raw, 800, 448, 30),
            mode(Encoding::Raw, 1280, 720, 10),
        ];
        assert_eq!(choose(&modes), Some(mode(Encoding::Raw, 800, 448, 30)));
    }

    #[test]
    fn falls_back_to_the_smallest_oversized_mode() {
        let modes = [
            mode(Encoding::Jpeg, 3840, 2160, 30),
            mode(Encoding::Jpeg, 1920, 1080, 30),
        ];
        assert_eq!(choose(&modes), Some(mode(Encoding::Jpeg, 1920, 1080, 30)));
        assert_eq!(choose(&[]), None);
    }

    #[test]
    fn detects_truncated_jpeg_frames() {
        assert!(is_complete_jpeg(&[0xFF, 0xD8, 1, 2, 0xFF, 0xD9]));
        assert!(is_complete_jpeg(&[0xFF, 0xD8, 1, 0xFF, 0xD9, 0, 0, 0]));
        assert!(!is_complete_jpeg(&[0xFF, 0xD8, 1, 2, 3]));
        assert!(!is_complete_jpeg(&[0, 0xD8, 0xFF, 0xD9]));
        assert!(!is_complete_jpeg(&[]));
    }

    /// Width and height from a JPEG's baseline SOF segment.
    fn jpeg_size(jpeg: &[u8]) -> Option<(u32, u32)> {
        let mut index = 2;
        while index + 9 < jpeg.len() {
            if jpeg[index] != 0xFF {
                return None;
            }
            let marker = jpeg[index + 1];
            let length = usize::from(u16::from_be_bytes([jpeg[index + 2], jpeg[index + 3]]));
            if matches!(marker, 0xC0..=0xC2) {
                let height = u16::from_be_bytes([jpeg[index + 5], jpeg[index + 6]]);
                let width = u16::from_be_bytes([jpeg[index + 7], jpeg[index + 8]]);
                return Some((u32::from(width), u32::from(height)));
            }
            index += 2 + length;
        }
        None
    }

    #[test]
    fn nv12_rows_skip_padding_and_split_chroma() {
        // 3 x 3 pixels: luma rows padded to 4 bytes, chroma rows (2 pairs)
        // padded to 6 bytes.
        let luma = [
            1, 2, 3, 0, //
            4, 5, 6, 0, //
            7, 8, 9, 0,
        ];
        let chroma = [
            10, 20, 11, 21, 0, 0, //
            12, 22, 13, 23, 0, 0,
        ];
        let picture = Nv12 {
            width: 3,
            height: 3,
            luma: &luma,
            luma_stride: 4,
            chroma: &chroma,
            chroma_stride: 6,
        };
        assert!(picture.is_valid());
        let rows = Nv12Rows(&picture);
        let fill = |row| {
            let mut buffers: [Vec<u8>; 4] = Default::default();
            rows.fill_buffers(row, &mut buffers);
            buffers
        };
        let [y, cb, cr, _] = fill(1);
        assert_eq!(
            (y, cb, cr),
            (vec![4, 5, 6], vec![10, 10, 11], vec![20, 20, 21])
        );
        let [y, cb, cr, _] = fill(2);
        assert_eq!(
            (y, cb, cr),
            (vec![7, 8, 9], vec![12, 12, 13], vec![22, 22, 23])
        );
    }

    #[test]
    fn nv12_encodes_to_a_jpeg_of_its_size() {
        let (width, height, stride) = (640, 360, 704);
        let luma = vec![0x80; stride * height];
        let chroma = vec![0x80; stride * height / 2];
        let picture = Nv12 {
            width,
            height,
            luma: &luma,
            luma_stride: stride,
            chroma: &chroma,
            chroma_stride: stride,
        };
        let jpeg = picture.jpeg(80).unwrap();
        assert!(is_complete_jpeg(&jpeg));
        assert_eq!(jpeg_size(&jpeg), Some((640, 360)));
    }

    #[test]
    fn nv12_rejects_planes_smaller_than_the_picture() {
        let luma = [0; 16];
        let picture = |width, height, luma_stride, chroma: &'static [u8]| Nv12 {
            width,
            height,
            luma: &luma,
            luma_stride,
            chroma,
            chroma_stride: 4,
        };
        assert!(picture(4, 4, 4, &[0; 8]).jpeg(80).is_some());
        // A stride shorter than a row, too few rows, a short chroma plane,
        // and empty or oversized dimensions.
        assert!(picture(4, 4, 3, &[0; 8]).jpeg(80).is_none());
        assert!(picture(4, 5, 4, &[0; 12]).jpeg(80).is_none());
        assert!(picture(4, 4, 4, &[0; 7]).jpeg(80).is_none());
        assert!(picture(0, 4, 4, &[0; 8]).jpeg(80).is_none());
        assert!(picture(70_000, 1, 70_000, &[0; 8]).jpeg(80).is_none());
    }
}
