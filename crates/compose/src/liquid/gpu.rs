//! An independent D3D11 device. Only the glass uses hardware. Text and icons
//! keep their WARP surfaces, and never pass through the lens.
use crate::{Bitmap, Shape};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{E_FAIL, HMODULE, POINT, SIZE};
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let source = include_bytes!("../liquid.hlsl");
    let (mut shader, mut errors) = (None, None);
    unsafe {
        if let Err(e) = D3DCompile(source.as_ptr().cast(), source.len(), s!("liquid.hlsl"), None, None, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut shader, Some(&mut errors)) {
            if let Some(log) = errors {
                let bytes = std::slice::from_raw_parts(log.GetBufferPointer().cast::<u8>(), log.GetBufferSize());
                return Err(Error::new(e.code(), String::from_utf8_lossy(bytes)));
            }
            return Err(e);
        }
        let blob = shader.ok_or(E_FAIL)?;
        Ok(std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec())
    }
}

struct Shaders {
    vs: Vec<u8>,
    ps: Vec<u8>,
}

fn shaders() -> Result<&'static Shaders> {
    static CODE: OnceLock<Result<Shaders>> = OnceLock::new();
    CODE.get_or_init(|| Ok(Shaders { vs: compile(s!("vs"), s!("vs_4_0"))?, ps: compile(s!("ps"), s!("ps_4_0"))? })).as_ref().map_err(Clone::clone)
}

pub(super) fn prepare() {
    let _ = shaders();
}

// Matches six float4 registers in liquid.hlsl.
type Constants = [[f32; 4]; 6];

pub(super) struct Texture {
    pub image: ID3D11Texture2D,
    pub view: ID3D11ShaderResourceView,
    pub rect: Rect,
    density: f32,
}

pub(crate) struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    surfaces: CompositionGraphicsDevice,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

impl Gpu {
    pub(super) fn new(c: &Compositor, driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let code = shaders()?;
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
            let device = device.ok_or(E_FAIL)?;
            let context = device.GetImmediateContext()?;
            let surfaces = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            let (mut vertex, mut pixel, mut constants, mut sampler) = (None, None, None, None);
            device.CreateVertexShader(&code.vs, None, Some(&mut vertex))?;
            device.CreatePixelShader(&code.ps, None, Some(&mut pixel))?;
            let desc = D3D11_BUFFER_DESC { ByteWidth: size_of::<Constants>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&desc, None, Some(&mut constants))?;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: clamp,
                AddressV: clamp,
                AddressW: clamp,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxAnisotropy: 1,
                MaxLOD: 6.0,
                ..Default::default()
            };
            device.CreateSamplerState(&desc, Some(&mut sampler))?;
            Ok(Self { device, context, surfaces, vertex: vertex.ok_or(E_FAIL)?, pixel: pixel.ok_or(E_FAIL)?, constants: constants.ok_or(E_FAIL)?, sampler: sampler.ok_or(E_FAIL)? })
        }
    }

    pub(super) fn texture(&self, w: u32, h: u32, rect: Rect) -> Result<Texture> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            ..Default::default()
        };
        let (mut image, mut view) = (None, None);
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut image))?;
            let image = image.ok_or(E_FAIL)?;
            self.device.CreateShaderResourceView(&image, None, Some(&mut view))?;
            Ok(Texture { image, view: view.ok_or(E_FAIL)?, rect, density: w as f32 / rect.w })
        }
    }

    pub(super) fn upload(&self, wall: &Bitmap, region: Rect) -> Result<Texture> {
        let texture = self.texture(wall.w, wall.h, region)?;
        unsafe {
            self.context.UpdateSubresource(&texture.image, 0, None, wall.bgra.as_ptr().cast(), wall.w * 4, 0);
            self.context.GenerateMips(&texture.view);
        }
        Ok(texture)
    }

    fn draw(&self, target: &ID3D11Texture2D, at: POINT, size: SIZE, scene: &Scene, shape: Shape) -> Result<()> {
        let mut rtv = None;
        let r = shape.rect;
        let bg = scene.source;
        let pointer = scene.light(r);
        let (x, y) = pointer.unwrap_or_default();
        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        let data: Constants = [
            [r.x, r.y, r.w, r.h],
            [bg.rect.x, bg.rect.y, 1.0 / bg.rect.w, 1.0 / bg.rect.h],
            [shape.radius, scene.scale, bg.density, scene.palette.dark as u8 as f32],
            rgba(scene.palette.tint.0),
            rgba(scene.palette.tint.1),
            [x, y, pointer.is_some() as u8 as f32, scene.strength],
        ];
        let vp = D3D11_VIEWPORT { TopLeftX: at.x as f32, TopLeftY: at.y as f32, Width: size.cx as f32, Height: size.cy as f32, MaxDepth: 1.0, ..Default::default() };
        unsafe {
            self.device.CreateRenderTargetView(target, None, Some(&mut rtv))?;
            let ctx = &self.context;
            // DWM may atlas surfaces together. The viewport includes BeginDraw's
            // offset, and a triangle writes only our rectangle. Never clear the atlas.
            ctx.OMSetRenderTargets(Some(&[rtv]), None);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.pixel, None);
            ctx.UpdateSubresource(&self.constants, 0, None, data.as_ptr().cast(), 0, 0);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(bg.view.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    }

    // Only --render and tests read a texture back. The input is an app-owned
    // image. This function has no desktop or capture handle.
    pub(super) fn preview(&self, scene: &Scene, shape: Shape) -> Result<Rc<Bitmap>> {
        let (w, h) = (shape.rect.w.ceil() as u32, shape.rect.h.ceil() as u32);
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let (mut target, mut read) = (None, None);
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut target))?;
            let target = target.ok_or(E_FAIL)?;
            self.draw(&target, POINT::default(), SIZE { cx: w as i32, cy: h as i32 }, scene, shape)?;
            desc.BindFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            self.device.CreateTexture2D(&desc, None, Some(&mut read))?;
            let read = read.ok_or(E_FAIL)?;
            self.context.CopyResource(&read, &target);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(map.pData.cast::<u8>().add(y * map.RowPitch as usize), w as usize * 4));
            }
            self.context.Unmap(&read, 0);
            Ok(Bitmap::new(w, h, out))
        }
    }
}

pub(crate) struct Scene<'a> {
    pub(super) gpu: &'a Gpu,
    pub(super) source: &'a Texture,
    pub(super) scale: f32,
    pub(super) palette: &'a Palette,
    pub(super) revision: u64,
    pub(super) pointer: Option<(f32, f32)>,
    pub(super) strength: f32,
}

impl Scene<'_> {
    fn light(&self, r: Rect) -> Option<(f32, f32)> {
        let reach = 94.0 * self.scale;
        // The glint only affects the bevel. Avoid repainting a large settings
        // panel when moving over controls well inside the flat part.
        let inner = reach + 15.0 * self.scale;
        self.pointer.filter(|&(x, y)| r.inset(-reach, -reach).contains(x, y) && !r.inset(inner, inner).contains(x, y))
    }
}

type PaintKey = (Shape, u64, Option<(f32, f32)>);

pub(crate) struct Pane {
    surface: ICompositionDrawingSurfaceInterop,
    size: SIZE,
    pub brush: CompositionSurfaceBrush,
    pub fallback: CompositionBrush,
    last: Option<PaintKey>,
}

impl Pane {
    pub fn new(c: &Compositor, scene: &Scene, fallback: CompositionBrush, shape: Shape) -> Result<Self> {
        let size = buffer_size(shape, shape);
        let surface = scene.gpu.surfaces.CreateDrawingSurface(Size { Width: size.cx as f32, Height: size.cy as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok(Self { surface: surface.cast()?, size, brush, fallback, last: None })
    }

    pub fn paint(&mut self, scene: &Scene, shape: Shape, target: Shape, settled: bool) -> Result<()> {
        let key = (shape, scene.revision, scene.light(shape.rect));
        let mut size = buffer_size(shape, target);
        if !settled {
            // Reserve once for a growth. A shrinking pane releases its large
            // surface only after landing. Ignore small spring overshoots.
            let keep = |a: i32, b: i32| if b <= a + a / 8 { a } else { b };
            size = SIZE { cx: keep(self.size.cx, size.cx), cy: keep(self.size.cy, size.cy) };
        }
        if self.last == Some(key) && self.size == size {
            return Ok(());
        }
        if size != self.size {
            unsafe { self.surface.Resize(size)? };
            self.size = size;
        }
        let mut at = POINT::default();
        unsafe {
            let dx: IDXGISurface = self.surface.BeginDraw(None, &mut at)?;
            let draw = dx.cast().and_then(|tex| scene.gpu.draw(&tex, at, self.size, scene, shape));
            let end = self.surface.EndDraw();
            draw?;
            end?;
        }
        self.last = Some(key);
        Ok(())
    }
}

fn buffer_size(shape: Shape, target: Shape) -> SIZE {
    let side = |a: f32, b: f32| a.max(b).ceil().clamp(1.0, 8192.0) as i32;
    SIZE { cx: side(shape.rect.w, target.rect.w), cy: side(shape.rect.h, target.rect.h) }
}
