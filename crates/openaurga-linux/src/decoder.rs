//! H.264 and H.265 decoding with FFmpeg, on the graphics card when it can.

use crate::va;
use openaurga_client::bars::{Area, Luma};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::time::Instant;

#[repr(C)]
struct Raw {
    frame: *mut c_void,
    planes: [*const u8; 3],
    strides: [c_int; 3],
    width: c_int,
    height: c_int,
    two_planes: c_int,
    bt601: c_int,
    full_range: c_int,
    on_gpu: c_int,
}

extern "C" {
    fn oa_decoder_open(hevc: c_int, method: c_int, device: *const c_char, threads: c_int, out: *mut *mut c_void) -> c_int;
    fn oa_decoder_close(d: *mut c_void);
    fn oa_decoder_send(d: *mut c_void, data: *const u8, size: c_int, time: i64) -> c_int;
    fn oa_decoder_receive(d: *mut c_void, p: *mut Raw) -> c_int;
    fn oa_picture_free(frame: *mut c_void);
    fn oa_error(error: c_int, text: *mut c_char, size: c_int);
    fn oa_log_to(line: extern "C" fn(*const c_char));
}

/// Size and colour layout of decoded pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// The colours are in one plane with two values each, not in two planes.
    pub two_planes: bool,
    pub bt601: bool,
    pub full_range: bool,
}

/// A decoded picture in memory.
pub struct Picture {
    raw: Raw,
    pub layout: Layout,
    /// The part to show.
    pub area: Area,
    /// When the frame arrived over the network.
    pub at: Instant,
}

// FFmpeg counts the uses of the memory in a way that is safe across threads.
unsafe impl Send for Picture {}

impl Picture {
    pub fn on_gpu(&self) -> bool {
        self.raw.on_gpu != 0
    }

    pub fn planes(&self) -> impl Iterator<Item = (*const u8, i32)> + '_ {
        self.raw.planes.iter().copied().zip(self.raw.strides).take(if self.layout.two_planes { 2 } else { 3 })
    }

    pub fn luma(&self) -> Luma<'_> {
        let (stride, height) = (self.raw.strides[0] as usize, self.layout.height as usize);
        // The last row may end right after its last pixel.
        let size = stride * (height - 1) + self.layout.width as usize;
        Luma {
            data: unsafe { std::slice::from_raw_parts(self.raw.planes[0], size) },
            stride,
            width: self.layout.width as usize,
            height,
            black: if self.layout.full_range { 8 } else { 24 },
        }
    }
}

#[cfg(test)]
impl Picture {
    /// One colour everywhere, given as Y, U and V, in both arrangements that decoders use.
    pub fn of_one_colour(width: u32, height: u32, two_planes: bool, (y, u, v): (u8, u8, u8)) -> Self {
        // A row is wider than the picture, as it often is from decoders. The rest must not show.
        let stride = width as usize + 32;
        let fill = |stride: usize, used: usize, rows: u32, colour: &[u8]| -> *const u8 {
            let row: Vec<u8> = (0..stride).map(|i| if i < used { colour[i % colour.len()] } else { 0 }).collect();
            row.repeat(rows as usize).leak().as_ptr()
        };
        let (w, half) = (width as usize, height / 2);
        let (planes, strides) = if two_planes {
            ([fill(stride, w, height, &[y]), fill(stride, w, half, &[u, v]), std::ptr::null()], [stride, stride, 0])
        } else {
            let small = |c| fill(stride / 2, w / 2, half, &[c]);
            ([fill(stride, w, height, &[y]), small(u), small(v)], [stride, stride / 2, stride / 2])
        };
        let raw = Raw {
            frame: null_mut(),
            planes,
            strides: strides.map(|s| s as c_int),
            width: width as c_int,
            height: height as c_int,
            two_planes: two_planes.into(),
            bt601: 0,
            full_range: 0,
            on_gpu: two_planes.into(),
        };
        let layout = Layout { width, height, two_planes, bt601: false, full_range: false };
        Self { raw, layout, area: Area { x: 0, y: 0, w, h: height as usize }, at: Instant::now() }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { oa_picture_free(self.raw.frame) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// Intel and AMD, through this device.
    Vaapi(PathBuf),
    /// NVIDIA.
    Nvdec,
    Processor,
}

impl Method {
    /// Everything worth trying on this computer, best first.
    pub fn all() -> Vec<Self> {
        let mut cards: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
            .map(|d| d.filter_map(|e| Some(e.ok()?.path())).collect())
            .unwrap_or_default();
        cards.retain(|p| p.to_string_lossy().contains("renderD") && va::load());
        cards.sort();
        let mut all: Vec<Self> = cards.into_iter().map(Self::Vaapi).collect();
        all.extend([Self::Nvdec, Self::Processor]);
        all
    }
}

pub struct Decoder {
    raw: *mut c_void,
}

impl Decoder {
    pub fn new(hevc: bool, method: &Method) -> Result<Self, String> {
        let (number, device) = match method {
            Method::Processor => (0, None),
            Method::Vaapi(p) => (1, CString::new(p.to_string_lossy().as_bytes()).ok()),
            Method::Nvdec => (2, None),
        };
        let device = device.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) as c_int;
        let mut raw = null_mut();
        check(unsafe { oa_decoder_open(hevc.into(), number, device, threads, &mut raw) })?;
        Ok(Self { raw })
    }

    /// Decodes one frame. Hands over each finished picture, normally the same frame's.
    pub fn decode(&mut self, data: &[u8], time_us: i64, at: Instant, out: &mut dyn FnMut(Picture)) -> Result<(), String> {
        check(unsafe { oa_decoder_send(self.raw, data.as_ptr(), data.len() as c_int, time_us) })?;
        loop {
            let mut raw = Raw {
                frame: null_mut(),
                planes: [std::ptr::null(); 3],
                strides: [0; 3],
                width: 0,
                height: 0,
                two_planes: 0,
                bt601: 0,
                full_range: 0,
                on_gpu: 0,
            };
            if check(unsafe { oa_decoder_receive(self.raw, &mut raw) })? == 0 {
                return Ok(());
            }
            let layout = Layout {
                width: raw.width as u32,
                height: raw.height as u32,
                two_planes: raw.two_planes != 0,
                bt601: raw.bt601 != 0,
                full_range: raw.full_range != 0,
            };
            let area = Area { x: 0, y: 0, w: raw.width as usize, h: raw.height as usize };
            out(Picture { raw, layout, area, at });
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { oa_decoder_close(self.raw) }
    }
}

fn check(result: c_int) -> Result<c_int, String> {
    if result >= 0 {
        return Ok(result);
    }
    let mut text = [0 as c_char; 128];
    unsafe {
        oa_error(result, text.as_mut_ptr(), text.len() as c_int);
        Err(CStr::from_ptr(text.as_ptr()).to_string_lossy().into())
    }
}

extern "C" fn log_line(text: *const c_char) {
    crate::log::line(&format!("video: FFmpeg: {}", unsafe { CStr::from_ptr(text) }.to_string_lossy()));
}

pub fn start_log() {
    unsafe { oa_log_to(log_line) }
}
