//! Draws the interface with Direct3D 11.

use crate::screen::{client_size, compile, create_device};
use egui::epaint::{textures::TexturesDelta, ClippedPrimitive, ImageDelta, Primitive, Vertex};
use egui::{ImageData, TextureId, TextureOptions};
use std::collections::HashMap;
use windows::core::{s, Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

const SHADER: &str = "
cbuffer C : register(b0) { float4 size; };
Texture2D picture : register(t0);
SamplerState smooth_sampler : register(s0);
struct V { float4 pos : SV_Position; float2 at : TEXCOORD0; float4 color : COLOR0; };
V vs(float2 pos : POSITION, float2 at : TEXCOORD0, float4 color : COLOR0) {
    V v; v.pos = float4(pos.x / size.x * 2 - 1, 1 - pos.y / size.y * 2, 0, 1); v.at = at; v.color = color; return v;
}
float4 ps(V v) : SV_Target { return v.color * picture.Sample(smooth_sampler, v.at); }";

pub struct Painter {
    window: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    sampler: Option<ID3D11SamplerState>,
    constants: Option<ID3D11Buffer>,
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    textures: HashMap<TextureId, (ID3D11Texture2D, Option<ID3D11ShaderResourceView>)>,
}

/// Interface colours are already multiplied by their opacity.
fn blending() -> D3D11_BLEND_DESC {
    let mut d = D3D11_BLEND_DESC::default();
    d.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    d
}

impl Painter {
    pub fn new(window: HWND) -> Result<Self> {
        unsafe {
            let (device, _) = create_device(false)?;
            let context = device.GetImmediateContext()?;
            let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let size = client_size(window);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&device, window, &desc, None, None)?;
            let _ = factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);

            let code = compile(SHADER, s!("vs"), s!("vs_4_0"))?;
            let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: name,
                Format: format,
                AlignedByteOffset: offset,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            };
            let elements = [
                element(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0),
                element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8),
                element(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16),
            ];
            let (mut vs, mut ps, mut layout, mut blend, mut raster) = (None, None, None, None, None);
            let (mut sampler, mut constants) = (None, None);
            device.CreateVertexShader(&code, None, Some(&mut vs))?;
            device.CreatePixelShader(&compile(SHADER, s!("ps"), s!("ps_4_0"))?, None, Some(&mut ps))?;
            device.CreateInputLayout(&elements, &code, Some(&mut layout))?;
            device.CreateBlendState(&blending(), Some(&mut blend))?;
            let desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                ScissorEnable: true.into(),
                DepthClipEnable: true.into(),
                ..Default::default()
            };
            device.CreateRasterizerState(&desc, Some(&mut raster))?;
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
            let desc =
                D3D11_BUFFER_DESC { ByteWidth: 16, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&desc, None, Some(&mut constants))?;
            Ok(Self {
                window,
                context,
                swap,
                vs: vs.ok_or(E_FAIL)?,
                ps: ps.ok_or(E_FAIL)?,
                layout: layout.ok_or(E_FAIL)?,
                blend: blend.ok_or(E_FAIL)?,
                raster: raster.ok_or(E_FAIL)?,
                sampler,
                constants,
                target: None,
                size,
                textures: HashMap::new(),
                device,
            })
        }
    }

    pub fn paint(&mut self, primitives: &[ClippedPrimitive], textures: &TexturesDelta, scale: f32) -> Result<()> {
        unsafe {
            for (id, deltas) in &textures.set {
                for d in deltas {
                    self.set_texture(*id, d)?;
                }
            }
            let size = client_size(self.window);
            if size != self.size {
                self.context.OMSetRenderTargets(None, None);
                self.target = None;
                self.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                self.size = size;
            }
            if self.target.is_none() {
                let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
                self.device.CreateRenderTargetView(&back, None, Some(&mut self.target))?;
            }
            self.draw(primitives, scale)?;
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
            for id in &textures.free {
                self.textures.remove(id);
            }
        }
        Ok(())
    }

    unsafe fn draw(&self, primitives: &[ClippedPrimitive], scale: f32) -> Result<()> {
        let c = &self.context;
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let points = [w / scale, h / scale, 0.0, 0.0];
        if let Some(b) = &self.constants {
            c.UpdateSubresource(b, 0, None, points.as_ptr().cast(), 0, 0);
        }
        c.OMSetRenderTargets(Some(std::slice::from_ref(&self.target)), None);
        c.OMSetBlendState(&self.blend, None, u32::MAX);
        c.RSSetState(&self.raster);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w, Height: h, MaxDepth: 1.0, ..Default::default() }]));
        c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        c.IASetInputLayout(&self.layout);
        c.VSSetShader(&self.vs, None);
        c.PSSetShader(&self.ps, None);
        c.VSSetConstantBuffers(0, Some(std::slice::from_ref(&self.constants)));
        c.PSSetSamplers(0, Some(std::slice::from_ref(&self.sampler)));
        for p in primitives {
            let Primitive::Mesh(mesh) = &p.primitive else { continue };
            let Some((_, view)) = self.textures.get(&mesh.texture_id) else { continue };
            if mesh.indices.is_empty() {
                continue;
            }
            let edge = |v: f32, most: u32| (v * scale).round().clamp(0.0, most as f32) as i32;
            let clip = RECT {
                left: edge(p.clip_rect.min.x, self.size.0),
                top: edge(p.clip_rect.min.y, self.size.1),
                right: edge(p.clip_rect.max.x, self.size.0),
                bottom: edge(p.clip_rect.max.y, self.size.1),
            };
            if clip.right <= clip.left || clip.bottom <= clip.top {
                continue;
            }
            let vertices = self.buffer(&mesh.vertices, D3D11_BIND_VERTEX_BUFFER)?;
            let indices = self.buffer(&mesh.indices, D3D11_BIND_INDEX_BUFFER)?;
            c.RSSetScissorRects(Some(&[clip]));
            c.IASetVertexBuffers(0, 1, Some(&vertices), Some(&(size_of::<Vertex>() as u32)), Some(&0));
            c.IASetIndexBuffer(indices.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            c.PSSetShaderResources(0, Some(std::slice::from_ref(view)));
            c.DrawIndexed(mesh.indices.len() as u32, 0, 0);
        }
        Ok(())
    }

    unsafe fn buffer<T>(&self, data: &[T], kind: D3D11_BIND_FLAG) -> Result<Option<ID3D11Buffer>> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of_val(data) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: kind.0 as u32,
            ..Default::default()
        };
        let first = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr().cast(), ..Default::default() };
        let mut b = None;
        self.device.CreateBuffer(&desc, Some(&first), Some(&mut b))?;
        Ok(b)
    }

    unsafe fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) -> Result<()> {
        debug_assert_eq!(delta.options, TextureOptions::LINEAR);
        let ImageData::Color(image) = &delta.image;
        let [w, h] = image.resolution().map(|v| v as u32);
        let from = image.pixels().as_ptr().cast();
        if let Some([x, y]) = delta.pos.map(|p| p.map(|v| v as u32)) {
            if let Some((t, _)) = self.textures.get(&id) {
                let part = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
                self.context.UpdateSubresource(t, 0, Some(&part), from, w * 4, 0);
            }
            return Ok(());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let first = D3D11_SUBRESOURCE_DATA { pSysMem: from, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let (mut t, mut view) = (None, None);
        self.device.CreateTexture2D(&desc, Some(&first), Some(&mut t))?;
        let t = t.ok_or(E_FAIL)?;
        self.device.CreateShaderResourceView(&t, None, Some(&mut view))?;
        self.textures.insert(id, (t, view));
        Ok(())
    }
}
