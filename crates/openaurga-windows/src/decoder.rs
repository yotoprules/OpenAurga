//! H.264 and H.265 decoding with Media Foundation, on the graphics card when it can.

use std::mem::ManuallyDrop;
use windows::core::{Interface, Result, GUID};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;

/// Size and colour layout of decoded pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// Part of the picture meant to be seen. H.264 rounds sizes up to 16.
    pub visible: (u32, u32),
    pub stride: u32,
    pub bt601: bool,
    pub full_range: bool,
}

pub enum Picture {
    Texture { texture: ID3D11Texture2D, index: u32 },
    Memory(IMFMediaBuffer),
}

pub struct Decoder {
    mft: IMFTransform,
    provides_samples: bool,
    output_size: u32,
    pub layout: Layout,
    pub on_gpu: bool,
}

impl Decoder {
    pub fn new(hevc: bool, gpu: Option<&IMFDXGIDeviceManager>) -> Result<Self> {
        let subtype = if hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
        unsafe {
            let mft = find(subtype)?;
            let mut on_gpu = false;
            if let Ok(a) = mft.GetAttributes() {
                let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
                if let (Some(m), Ok(1)) = (gpu, a.GetUINT32(&MF_SA_D3D11_AWARE)) {
                    on_gpu = mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, m.as_raw() as usize).is_ok();
                }
            }
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, 1920 << 32 | 1080)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32)?;
            mft.SetInputType(0, &input, 0)?;
            let mut d = Self { mft, provides_samples: false, output_size: 0, layout: Layout::default(), on_gpu };
            d.choose_output()?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }

    fn choose_output(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let t = self.mft.GetOutputAvailableType(0, i)?;
                if t.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    self.mft.SetOutputType(0, &t, 0)?;
                    break;
                }
            }
            let t = self.mft.GetOutputCurrentType(0)?;
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut((&raw mut area).cast(), size_of::<MFVideoArea>());
            let visible = match t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None) {
                Ok(()) if area.Area.cx > 0 && area.Area.cy > 0 => (area.Area.cx as u32, area.Area.cy as u32),
                _ => (width, height),
            };
            // Streams that don't say follow the usual rule: BT.601 for SD and BT.709 for HD.
            let bt601 = match t.GetUINT32(&MF_MT_YUV_MATRIX) {
                Ok(m) if m == MFVideoTransferMatrix_BT601.0 as u32 => true,
                Ok(m) if m == MFVideoTransferMatrix_BT709.0 as u32 => false,
                _ => height < 720,
            };
            self.layout = Layout {
                width,
                height,
                visible: (visible.0.min(width), visible.1.min(height)),
                stride: t.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(width).max(width),
                bt601,
                full_range: t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) == Ok(MFNominalRange_0_255.0 as u32),
            };
            let info = self.mft.GetOutputStreamInfo(0)?;
            self.provides_samples = info.dwFlags
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32
                != 0;
            self.output_size = info.cbSize.max(width * height * 3 / 2);
            Ok(())
        }
    }

    /// Decodes one frame. Hands over each finished picture, normally the same frame's.
    pub fn decode(&mut self, data: &[u8], time_us: i64, out: &mut dyn FnMut(Picture, Layout)) -> Result<()> {
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time_us * 10)?;
            match self.mft.ProcessInput(0, &sample, 0) {
                Err(e) if e.code() == MF_E_NOTACCEPTING => {
                    self.drain(out)?;
                    self.mft.ProcessInput(0, &sample, 0)?;
                }
                r => r?,
            }
        }
        self.drain(out)
    }

    fn drain(&mut self, out: &mut dyn FnMut(Picture, Layout)) -> Result<()> {
        // A stream change needs one extra call. The limit guards against a decoder that never settles.
        for _ in 0..64 {
            unsafe {
                let mut o = [MFT_OUTPUT_DATA_BUFFER::default()];
                if !self.provides_samples {
                    let s = MFCreateSample()?;
                    s.AddBuffer(&MFCreateMemoryBuffer(self.output_size)?)?;
                    o[0].pSample = ManuallyDrop::new(Some(s));
                }
                let mut status = 0;
                let result = self.mft.ProcessOutput(0, &mut o, &mut status);
                let [o] = o;
                drop(ManuallyDrop::into_inner(o.pEvents));
                let sample = ManuallyDrop::into_inner(o.pSample);
                match result {
                    Ok(()) => {
                        if let Some(s) = sample {
                            out(picture(&s)?, self.layout);
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.choose_output()?,
                    Err(e) => return Err(e),
                }
            }
        }
        Err(E_FAIL.into())
    }
}

fn picture(s: &IMFSample) -> Result<Picture> {
    unsafe {
        let b = s.GetBufferByIndex(0)?;
        if let Ok(d) = b.cast::<IMFDXGIBuffer>() {
            let mut texture: Option<ID3D11Texture2D> = None;
            d.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            if let Some(texture) = texture {
                return Ok(Picture::Texture { texture, index: d.GetSubresourceIndex()? });
            }
        }
        Ok(Picture::Memory(s.ConvertToContiguousBuffer()?))
    }
}

unsafe fn find(subtype: GUID) -> Result<IMFTransform> {
    let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype };
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0;
    MFTEnumEx(
        MFT_CATEGORY_VIDEO_DECODER,
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
        Some(&input),
        None,
        &mut list,
        &mut count,
    )?;
    if list.is_null() {
        return Err(E_NOTIMPL.into());
    }
    let all: Vec<_> = (0..count as usize).filter_map(|i| std::ptr::read(list.add(i))).collect();
    CoTaskMemFree(Some(list.cast()));
    let mut result = Err(E_NOTIMPL.into());
    for a in all {
        result = a.ActivateObject::<IMFTransform>();
        if result.is_ok() {
            break;
        }
    }
    result
}
