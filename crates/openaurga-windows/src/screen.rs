//! Draws decoded pictures into a window with Direct3D 11.

use crate::decoder::{Layout, Picture};
use openaurga_client::bars::{Area, Luma};
use windows::core::{s, Interface, Result, BOOL, PCSTR};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::{IMF2DBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, MFCreateDXGIDeviceManager};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

const SHADER: &str = "
cbuffer C : register(b0) { float4 from; float4 limits; float4 y; float4 r; float4 g; float4 b; };
Texture2D<float> luma : register(t0);
Texture2D<float2> chroma : register(t1);
SamplerState smooth_sampler : register(s0);
struct V { float4 pos : SV_Position; float2 at : TEXCOORD0; };
V vs(uint i : SV_VertexID) {
    float2 t = float2((i << 1) & 2, i & 2);
    V v; v.pos = float4(t * float2(2, -2) + float2(-1, 1), 0, 1); v.at = t; return v;
}
float4 ps(V v) : SV_Target {
    float2 p = clamp(from.xy + v.at * from.zw, limits.xy, limits.zw);
    float3 c = float3(luma.Sample(smooth_sampler, p) - y.x, chroma.Sample(smooth_sampler, p) - y.y);
    return float4(saturate(float3(dot(c, r.xyz), dot(c, g.xyz), dot(c, b.xyz))), 1);
}";

struct Planes {
    /// One NV12 texture, or separate brightness and colour textures.
    textures: Vec<ID3D11Texture2D>,
    views: [Option<ID3D11ShaderResourceView>; 2],
    size: (u32, u32),
    layout: Layout,
    /// The part to show.
    area: Area,
    /// Copy that the processor can read.
    readable: Option<ID3D11Texture2D>,
}

pub struct Screen {
    window: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: Option<ID3D11SamplerState>,
    constants: ID3D11Buffer,
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    can_tear: bool,
    planes: Option<Planes>,
    pub manager: Option<IMFDXGIDeviceManager>,
    pub adapter: String,
}

/// Picture shapes the user can choose, for when the connected computer stretches its picture.
/// In the order of `openaurga_ui::SHAPES`, where the first one keeps the shape as it is sent.
const SHAPES: [Option<(u32, u32)>; openaurga_ui::SHAPES.len()] =
    [None, Some((16, 10)), Some((16, 9)), Some((4, 3)), Some((21, 9))];

pub fn shape(choice: usize, sent: (u32, u32)) -> (u32, u32) {
    SHAPES.get(choice).copied().flatten().unwrap_or(sent)
}

/// The largest area of `outer` with the shape of `inner`, centred.
pub fn fit(inner: (u32, u32), outer: (u32, u32)) -> (f32, f32, f32, f32) {
    let (iw, ih) = (inner.0.max(1) as f32, inner.1.max(1) as f32);
    let (ow, oh) = (outer.0 as f32, outer.1 as f32);
    let scale = (ow / iw).min(oh / ih);
    let (w, h) = ((iw * scale).round(), (ih * scale).round());
    (((ow - w) / 2.0).floor(), ((oh - h) / 2.0).floor(), w, h)
}

/// Rows that turn (Y, U, V) into R, G and B, and what to subtract first.
fn colours(l: &Layout) -> [[f32; 4]; 4] {
    let (kr, kb) = if l.bt601 { (0.299, 0.114) } else { (0.2126, 0.0722) };
    let kg = 1.0 - kr - kb;
    let (black, ys, cs) =
        if l.full_range { (0.0, 1.0, 1.0) } else { (16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0) };
    let (rv, bu) = (2.0 * (1.0 - kr) * cs, 2.0 * (1.0 - kb) * cs);
    [
        [black, 128.0 / 255.0, 0.0, 0.0],
        [ys, 0.0, rv, 0.0],
        [ys, -bu * kb / kg, -rv * kr / kg, 0.0],
        [ys, bu, 0.0, 0.0],
    ]
}

pub unsafe fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let mut code = None;
    D3DCompile(source.as_ptr().cast(), source.len(), None, None, None, entry, target, 0, 0, &mut code, None)?;
    let code = code.ok_or(E_FAIL)?;
    Ok(std::slice::from_raw_parts(code.GetBufferPointer().cast(), code.GetBufferSize()).to_vec())
}

/// Returns whether the device can also decode video, which is only tried if asked for.
pub unsafe fn create_device(decode: bool) -> Result<(ID3D11Device, bool)> {
    let mut last = E_FAIL.into();
    // Prefer a card that can decode video, then any card, then drawing in software.
    for (driver, video) in [
        (D3D_DRIVER_TYPE_HARDWARE, true),
        (D3D_DRIVER_TYPE_HARDWARE, false),
        (D3D_DRIVER_TYPE_WARP, false),
    ] {
        if video && !decode {
            continue;
        }
        let flags = if video { D3D11_CREATE_DEVICE_VIDEO_SUPPORT } else { D3D11_CREATE_DEVICE_FLAG(0) };
        let mut device = None;
        let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
        match D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            flags | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        ) {
            Ok(()) => return Ok((device.ok_or(E_FAIL)?, video)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl Screen {
    pub fn new(window: HWND) -> Result<Self> {
        unsafe {
            let (device, video) = create_device(true)?;
            let context = device.GetImmediateContext()?;
            let dxgi: IDXGIDevice1 = device.cast()?;
            let _ = dxgi.SetMaximumFrameLatency(1);
            let adapter = dxgi.GetAdapter()?;
            let name = adapter.GetDesc()?.Description;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let size = client_size(window);
            let mut can_tear = BOOL(0);
            if let Ok(f) = factory.cast::<IDXGIFactory5>() {
                let (at, len) = ((&raw mut can_tear).cast(), size_of::<BOOL>() as u32);
                let _ = f.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, at, len);
            }
            let can_tear = can_tear.as_bool();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Flags: swap_flags(can_tear).0 as u32,
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                // A newer picture replaces one still waiting for the display, so nothing queues up.
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&device, window, &desc, None, None)?;
            let _ = factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);

            let (mut vs, mut ps, mut sampler, mut constants) = (None, None, None, None);
            device.CreateVertexShader(&compile(SHADER, s!("vs"), s!("vs_4_0"))?, None, Some(&mut vs))?;
            device.CreatePixelShader(&compile(SHADER, s!("ps"), s!("ps_4_0"))?, None, Some(&mut ps))?;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: clamp,
                AddressV: clamp,
                AddressW: clamp,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            device.CreateSamplerState(&desc, Some(&mut sampler))?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: 96,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&desc, None, Some(&mut constants))?;

            let mut manager = None;
            if video {
                // The decoder uses the device from its own threads.
                if let Ok(m) = device.cast::<ID3D11Multithread>() {
                    let _ = m.SetMultithreadProtected(true);
                }
                let mut token = 0;
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                if let Some(m) = &manager {
                    m.ResetDevice(&device, token)?;
                }
            }
            Ok(Self {
                window,
                context,
                swap,
                vs: vs.ok_or(E_FAIL)?,
                ps: ps.ok_or(E_FAIL)?,
                sampler,
                constants: constants.ok_or(E_FAIL)?,
                target: None,
                size,
                can_tear,
                planes: None,
                manager,
                adapter: String::from_utf16_lossy(name.split(|c| *c == 0).next().unwrap_or(&[])),
                device,
            })
        }
    }

    /// Copies a decoded picture so the decoder can have its memory back.
    pub fn load(&mut self, p: &Picture, l: Layout) -> Result<()> {
        unsafe {
            match p {
                Picture::Texture { texture, index } => {
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    texture.GetDesc(&mut d);
                    self.prepare(l, (d.Width, d.Height), true)?;
                    let to = &self.planes.as_ref().unwrap().textures[0];
                    self.context.CopySubresourceRegion(to, 0, 0, 0, 0, texture, *index, None);
                    Ok(())
                }
                Picture::Memory(b) => {
                    self.prepare(l, (l.width, l.height), false)?;
                    self.upload(b, l)
                }
            }
        }
    }

    unsafe fn upload(&self, b: &IMFMediaBuffer, l: Layout) -> Result<()> {
        let to = &self.planes.as_ref().unwrap().textures;
        let copy = |from: *const u8, stride: usize| {
            let colour = from.add(stride * l.height as usize);
            self.context.UpdateSubresource(&to[0], 0, None, from.cast(), stride as u32, 0);
            self.context.UpdateSubresource(&to[1], 0, None, colour.cast(), stride as u32, 0);
        };
        let mut from = std::ptr::null_mut();
        if let Ok(two) = b.cast::<IMF2DBuffer>() {
            let mut stride = 0;
            two.Lock2D(&mut from, &mut stride)?;
            copy(from, stride as usize);
            return two.Unlock2D();
        }
        let mut length = 0;
        b.Lock(&mut from, None, Some(&mut length))?;
        let enough = length as usize >= l.stride as usize * l.height as usize * 3 / 2;
        if enough {
            copy(from, l.stride as usize);
        }
        b.Unlock()?;
        if enough { Ok(()) } else { Err(E_FAIL.into()) }
    }

    unsafe fn prepare(&mut self, l: Layout, size: (u32, u32), nv12: bool) -> Result<()> {
        if self.planes.as_ref().is_some_and(|p| p.layout == l && p.size == size && (p.textures.len() == 1) == nv12) {
            return Ok(());
        }
        let make = |format, (w, h): (u32, u32)| -> Result<ID3D11Texture2D> {
            let d = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut t = None;
            self.device.CreateTexture2D(&d, None, Some(&mut t))?;
            Ok(t.ok_or(E_FAIL)?)
        };
        let formats = [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM];
        let textures = if nv12 {
            vec![make(DXGI_FORMAT_NV12, size)?]
        } else {
            vec![make(formats[0], size)?, make(formats[1], (size.0.div_ceil(2), size.1.div_ceil(2)))?]
        };
        let mut views = [None, None];
        for i in 0..2 {
            let d = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: formats[i],
                ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
                },
            };
            self.device.CreateShaderResourceView(&textures[i % textures.len()], Some(&d), Some(&mut views[i]))?;
        }
        let area = Area { x: 0, y: 0, w: l.visible.0 as usize, h: l.visible.1 as usize };
        self.planes = Some(Planes { textures, views, size, layout: l, area, readable: None });
        self.send_constants();
        Ok(())
    }

    /// Chooses the part of the picture to show.
    pub fn set_area(&mut self, area: Area) {
        if let Some(p) = &mut self.planes {
            if p.area != area {
                p.area = area;
                self.send_constants();
            }
        }
    }

    fn send_constants(&self) {
        let Some(p) = &self.planes else { return };
        let (w, h) = (p.size.0 as f32, p.size.1 as f32);
        let (x, y, aw, ah) = (p.area.x as f32, p.area.y as f32, p.area.w as f32, p.area.h as f32);
        let mut c = [[0f32; 4]; 6];
        c[0] = [x / w, y / h, aw / w, ah / h];
        // The limits keep smoothing from mixing in what lies outside the area.
        c[1] = [(x + 1.0) / w, (y + 1.0) / h, (x + aw - 1.0) / w, (y + ah - 1.0) / h];
        c[2..].copy_from_slice(&colours(&p.layout));
        unsafe {
            self.context.UpdateSubresource(&self.constants, 0, None, c.as_ptr().cast(), 0, 0);
        }
    }

    /// Starts copying the brightness of the current picture to where the processor can read it.
    pub fn request_luma(&mut self) -> Result<()> {
        let Some(p) = &mut self.planes else { return Ok(()) };
        unsafe {
            if p.readable.is_none() {
                let mut d = D3D11_TEXTURE2D_DESC::default();
                p.textures[0].GetDesc(&mut d);
                d.Usage = D3D11_USAGE_STAGING;
                d.BindFlags = 0;
                d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                self.device.CreateTexture2D(&d, None, Some(&mut p.readable))?;
            }
            if let Some(r) = &p.readable {
                self.context.CopyResource(r, &p.textures[0]);
            }
        }
        Ok(())
    }

    /// Reads what `request_luma` copied. Without `wait`, returns `None` if it isn't ready yet.
    pub fn read_luma<T>(&self, wait: bool, read: impl FnOnce(&Luma) -> T) -> Result<Option<T>> {
        let Some(p) = &self.planes else { return Ok(None) };
        let Some(r) = &p.readable else { return Ok(None) };
        let l = &p.layout;
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            let flags = if wait { 0 } else { D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32 };
            match self.context.Map(r, 0, D3D11_MAP_READ, flags, Some(&mut m)) {
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
                e => e?,
            }
            let (stride, height) = (m.RowPitch as usize, l.visible.1 as usize);
            let luma = Luma {
                data: std::slice::from_raw_parts(m.pData.cast(), stride * height),
                stride,
                width: l.visible.0 as usize,
                height,
                black: if l.full_range { 8 } else { 24 },
            };
            let result = read(&luma);
            self.context.Unmap(r, 0);
            Ok(Some(result))
        }
    }

    /// Forgets the picture, so the next draw is black.
    pub fn clear(&mut self) {
        self.planes = None;
    }

    /// With `tear`, a picture replaces the previous one even while the display is partway through it.
    pub fn draw(&mut self, shape_choice: usize, tear: bool) -> Result<()> {
        unsafe {
            let size = client_size(self.window);
            if size != self.size {
                self.context.OMSetRenderTargets(None, None);
                self.target = None;
                self.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, swap_flags(self.can_tear))?;
                self.size = size;
            }
            if self.target.is_none() {
                let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
                self.device.CreateRenderTargetView(&back, None, Some(&mut self.target))?;
            }
            let c = &self.context;
            c.ClearRenderTargetView(self.target.as_ref().unwrap(), &[0.0, 0.0, 0.0, 1.0]);
            if let Some(p) = &self.planes {
                let (x, y, w, h) = fit(shape(shape_choice, (p.area.w as u32, p.area.h as u32)), size);
                let view = D3D11_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 };
                c.OMSetRenderTargets(Some(std::slice::from_ref(&self.target)), None);
                c.RSSetViewports(Some(&[view]));
                c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                c.VSSetShader(&self.vs, None);
                c.PSSetShader(&self.ps, None);
                c.PSSetShaderResources(0, Some(&p.views));
                c.PSSetSamplers(0, Some(std::slice::from_ref(&self.sampler)));
                c.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
                c.Draw(3, 0);
            }
            self.swap.Present(0, if tear && self.can_tear { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) }).ok()
        }
    }
}

fn swap_flags(can_tear: bool) -> DXGI_SWAP_CHAIN_FLAG {
    if can_tear { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING } else { DXGI_SWAP_CHAIN_FLAG(0) }
}

pub fn client_size(window: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(window, &mut r);
    }
    (r.right.max(1) as u32, r.bottom.max(1) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_keeps_its_shape() {
        assert_eq!(fit((1920, 1080), (1920, 1200)), (0.0, 60.0, 1920.0, 1080.0));
        assert_eq!(fit(shape(1, (1280, 1024)), (1280, 800)), (0.0, 0.0, 1280.0, 800.0));
        assert_eq!(fit((1920, 1080), (1280, 500)), (195.0, 0.0, 889.0, 500.0));
    }

    #[test]
    fn white_and_black() {
        for bt601 in [false, true] {
            let c = colours(&Layout { bt601, ..Default::default() });
            for (y, want) in [(235.0 / 255.0, 1.0), (16.0 / 255.0, 0.0)] {
                for row in &c[1..] {
                    assert!((row[0] * (y - c[0][0]) - want as f32).abs() < 1e-5);
                }
            }
        }
    }
}
