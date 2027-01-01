//! An independent D3D11 device. Only the glass uses hardware. Text and icons
//! keep their WARP surfaces, and never pass through the lens.
use crate::{Bitmap, Shape};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{E_FAIL, HMODULE, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;

#[cfg(not(embedded_lens))]
#[path = "compiler.rs"]
mod compiler;
#[cfg(not(embedded_lens))]
use compiler::compile;

#[cfg(embedded_lens)]
type Bytecode = &'static [u8];
#[cfg(not(embedded_lens))]
type Bytecode = Vec<u8>;

struct Shaders {
    vs: Bytecode,
    ps: Bytecode,
    ultra: Option<Bytecode>,
    ray: Option<[Bytecode; 2]>,
    horizontal: Bytecode,
    vertical: Bytecode,
}

#[cfg(embedded_lens)]
fn shaders() -> Result<&'static Shaders> {
    static CODE: Shaders = Shaders {
        vs: include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")),
        ps: include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")),
        ultra: Some(include_bytes!(concat!(env!("OUT_DIR"), "/psUltra.cso"))),
        ray: Some([include_bytes!(concat!(env!("OUT_DIR"), "/psRtx.cso")), include_bytes!(concat!(env!("OUT_DIR"), "/psRtxUltra.cso"))]),
        horizontal: include_bytes!(concat!(env!("OUT_DIR"), "/horizontal.cso")),
        vertical: include_bytes!(concat!(env!("OUT_DIR"), "/vertical.cso")),
    };
    Ok(&CODE)
}

#[cfg(not(embedded_lens))]
fn shaders() -> Result<&'static Shaders> {
    static CODE: std::sync::OnceLock<Result<Shaders>> = std::sync::OnceLock::new();
    CODE.get_or_init(|| {
        Ok(Shaders {
            vs: compile(s!("vs"), s!("vs_4_0"))?,
            ps: compile(s!("ps"), s!("ps_4_0"))?,
            ultra: compile(s!("psUltra"), s!("ps_4_0")).ok(),
            ray: compile(s!("psRtx"), s!("ps_4_0")).ok().zip(compile(s!("psRtxUltra"), s!("ps_4_0")).ok()).map(|(a, b)| [a, b]),
            horizontal: compile(s!("horizontal"), s!("ps_4_0"))?,
            vertical: compile(s!("vertical"), s!("ps_4_0"))?,
        })
    })
    .as_ref()
    .map_err(Clone::clone)
}

pub(super) fn prepare() {
    let _ = shaders();
}

// Lens, one register for the expanded viewport and two per neighbour.
type Constants = [[f32; 4]; 19];

// Shared across engines on the UI thread, including after device replacement.
fn next_content_id() -> u64 {
    thread_local! { static SEQUENCE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
    SEQUENCE.with(|s| {
        let n = s.get() + 1;
        s.set(n);
        n
    })
}

pub(super) struct Texture {
    content_id: u64,
    pub image: ID3D11Texture2D,
    pub view: ID3D11ShaderResourceView,
    pub rect: Rect,
    density: f32,
    blur: RefCell<Option<Blur>>,
}

// Two small render targets belong to the source, not individual panes.
// Each pair of views keeps the underlying texture alive.
struct BlurTarget {
    output: ID3D11RenderTargetView,
    input: ID3D11ShaderResourceView,
}

struct Blur {
    temp: BlurTarget,
    result: BlurTarget,
    viewport: D3D11_VIEWPORT,
    step: f32,
    dirty: bool,
}

impl Texture {
    pub(super) fn refresh(&mut self, gpu: &Gpu) {
        self.content_id = next_content_id();
        #[cfg(feature = "gpu-timing")]
        super::count(|w| w.mips += 1);
        unsafe { gpu.context.GenerateMips(&self.view) };
        if let Some(blur) = self.blur.get_mut() {
            blur.dirty = true;
        }
    }
}

struct RayGlass {
    tracer: super::rtx::Tracer,
    shaders: [ID3D11PixelShader; 2],
}

impl RayGlass {
    fn open(device: &ID3D11Device) -> Result<Self> {
        let tracer = super::rtx::Tracer::new(device)?;
        let bytes = shaders()?.ray.as_ref().ok_or(E_FAIL)?;
        let pixel = |code: &Bytecode| -> Result<ID3D11PixelShader> {
            let mut ps = None;
            unsafe { device.CreatePixelShader(code.as_ref(), None, Some(&mut ps))? };
            Ok(ps.ok_or(E_FAIL)?)
        };
        Ok(Self { tracer, shaders: [pixel(&bytes[0])?, pixel(&bytes[1])?] })
    }
}

pub(crate) struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    // Offscreen views and previews draw straight to a texture.
    surfaces: Option<CompositionGraphicsDevice>,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    ultra: OnceCell<Option<ID3D11PixelShader>>,
    ray: RefCell<Option<Result<RayGlass>>>,
    horizontal: ID3D11PixelShader,
    vertical: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

impl Gpu {
    pub(crate) fn hardware_preview() -> Result<Self> {
        Self::on_device(Self::device(D3D_DRIVER_TYPE_HARDWARE)?, None)
    }

    pub(super) fn ray_unavailable(&self) -> bool {
        matches!(self.ray.borrow().as_ref(), Some(Err(_)))
    }

    pub(super) fn new(c: &Compositor, driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let device = Self::device(driver)?;
        let surfaces = unsafe { c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)? };
        Self::on_device(device, Some(surfaces))
    }

    pub(super) fn device(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
            Ok(device.ok_or(E_FAIL)?)
        }
    }

    pub(crate) fn on_device(device: ID3D11Device, surfaces: Option<CompositionGraphicsDevice>) -> Result<Self> {
        let code = shaders()?;
        unsafe {
            let context = device.GetImmediateContext()?;
            let (mut vertex, mut constants, mut sampler) = (None, None, None);
            device.CreateVertexShader(code.vs.as_ref(), None, Some(&mut vertex))?;
            let shader = |source: &Bytecode| -> Result<ID3D11PixelShader> {
                let mut shader = None;
                device.CreatePixelShader(source, None, Some(&mut shader))?;
                Ok(shader.ok_or(E_FAIL)?)
            };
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
            Ok(Self {
                ultra: OnceCell::new(),
                ray: RefCell::default(),
                pixel: shader(&code.ps)?,
                horizontal: shader(&code.horizontal)?,
                vertical: shader(&code.vertical)?,
                device,
                context,
                surfaces,
                vertex: vertex.ok_or(E_FAIL)?,
                constants: constants.ok_or(E_FAIL)?,
                sampler: sampler.ok_or(E_FAIL)?,
            })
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
            Ok(Texture { content_id: next_content_id(), image, view: view.ok_or(E_FAIL)?, rect, density: w as f32 / rect.w, blur: RefCell::default() })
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

    fn blur_target(&self, w: u32, h: u32) -> Result<BlurTarget> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let (mut image, mut output, mut input) = (None, None, None);
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut image))?;
            let image = image.ok_or(E_FAIL)?;
            self.device.CreateRenderTargetView(&image, None, Some(&mut output))?;
            self.device.CreateShaderResourceView(&image, None, Some(&mut input))?;
        }
        Ok(BlurTarget { output: output.ok_or(E_FAIL)?, input: input.ok_or(E_FAIL)? })
    }

    // Both passes use the current lens constants. Each output texel
    // covers about 8 logical pixels regardless of wallpaper resolution.
    fn blurred(&self, source: &Texture, step: f32) -> Result<ID3D11ShaderResourceView> {
        let mut slot = source.blur.borrow_mut();
        if slot.as_ref().is_none_or(|b| b.step != step) {
            let size = |length: f32| (length / step).ceil().max(1.) as u32;
            let (w, h) = (size(source.rect.w), size(source.rect.h));
            *slot = Some(Blur {
                temp: self.blur_target(w, h)?,
                result: self.blur_target(w, h)?,
                viewport: D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() },
                step,
                dirty: true,
            });
        }
        let blur = slot.as_mut().ok_or(E_FAIL)?;
        if blur.dirty {
            #[cfg(feature = "gpu-timing")]
            super::count(|w| w.blurs += 1);
            self.pass(&blur.temp.output, blur.viewport, &self.horizontal, &source.view, None);
            self.pass(&blur.result.output, blur.viewport, &self.vertical, &blur.temp.input, None);
            blur.dirty = false;
        }
        Ok(blur.result.input.clone())
    }

    fn pass(&self, target: &ID3D11RenderTargetView, vp: D3D11_VIEWPORT, ps: &ID3D11PixelShader, input: &ID3D11ShaderResourceView, soft: Option<ID3D11ShaderResourceView>) {
        unsafe {
            let ctx = &self.context;
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.PSSetShader(ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(input.clone()), soft]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }

    fn draw(&self, target: &ID3D11Texture2D, at: POINT, region: DrawRegion, scene: &Scene, shape: Shape) -> Result<()> {
        let DrawRegion { size, uv, adaptive } = region;
        let mut rtv = None;
        let r = shape.rect;
        let bg = scene.source;
        let pointer = scene.light(r);
        let (x, y) = pointer.unwrap_or_default();
        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        let mut data = Constants::default();
        data[..7].copy_from_slice(&[
            [r.x, r.y, r.w, r.h],
            [bg.rect.x, bg.rect.y, 1.0 / bg.rect.w, 1.0 / bg.rect.h],
            [shape.radius, scene.scale, bg.density, scene.palette.dark as u8 as f32],
            rgba(scene.palette.tint.0),
            rgba(scene.palette.tint.1),
            [x, y, pointer.map_or(0., |xy| light_gain(r, scene.scale, xy)), scene.strength],
            [scene.margin(), scene.joins.count as f32, scene.joins.travel[0], scene.joins.travel[1]],
        ]);
        data[17] = uv;
        data[18] = [adaptive as u8 as f32, at.x as f32, at.y as f32, 0.];
        data[7..15].copy_from_slice(&scene.joins.data);
        let [px, py, pressure] = scene.joins.pressure;
        data[15] = [px, py, pressure, scene.palette.liquid_clarity];
        let optics = scene.palette.optics;
        // Keep the work grid bounded when the blur slider approaches zero.
        let step = (if optics.smooth { 4.15 } else { 8. }) * optics.blur.max(0.5);
        data[16] = [optics.smooth as u8 as f32, optics.blur, optics.fringe, step];
        let vp = D3D11_VIEWPORT { TopLeftX: at.x as f32, TopLeftY: at.y as f32, Width: size.cx as f32, Height: size.cy as f32, MaxDepth: 1.0, ..Default::default() };
        unsafe {
            #[cfg(feature = "gpu-timing")]
            super::count(|w| w.drawn += size.cx as u64 * size.cy as u64);
            self.device.CreateRenderTargetView(target, None, Some(&mut rtv))?;
            let ctx = &self.context;
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.UpdateSubresource(&self.constants, 0, None, data.as_ptr().cast(), 0, 0);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
        // The shader interpolates the extents at a join. Even a narrow pill
        // needs the panel's cached blur there. An ordinary row stays sharp.
        let cutoff = 56. * scene.scale;
        let mut needs_blur = r.w.min(r.h) > cutoff;
        for i in 0..scene.joins.count {
            let [_, _, w, h] = scene.joins.data[2 * i];
            needs_blur |= r.w.max(2. * w).min(r.h.max(2. * h)) > cutoff;
        }
        let soft = if optics.blur > 0. && (needs_blur || optics.smooth) { self.blurred(bg, step * scene.scale)? } else { bg.view.clone() };
        // DWM may atlas surfaces together. Draw only the BeginDraw viewport.
        let pixel = if optics.ultra {
            self.ultra
                .get_or_init(|| {
                    let mut shader = None;
                    let code = shaders().ok()?.ultra.as_ref()?;
                    unsafe { self.device.CreatePixelShader(code.as_ref(), None, Some(&mut shader)).ok()? };
                    shader
                })
                .as_ref()
                .unwrap_or(&self.pixel)
        } else {
            &self.pixel
        };
        let rtv = rtv.ok_or(E_FAIL)?;
        let mut slot = self.ray.borrow_mut();
        if optics.rtx && scene.strength > 0. {
            let state = slot.get_or_insert_with(|| RayGlass::open(&self.device));
            if let Ok(ray) = state {
                let margin = scene.margin();
                let w = r.w + 2. * margin;
                let h = r.h + 2. * margin;
                let mut args = [[0.; 4]; 12];
                args[0] = [r.w, r.h, shape.radius.min(r.w.min(r.h) * 0.5).max(0.), scene.scale];
                args[1] = [uv[0] * w - margin, uv[1] * h - margin, uv[2] * w / size.cx as f32, uv[3] * h / size.cy as f32];
                let light = data[5][2];
                let [lx, ly] = if light > 0. { [x - r.x, y - r.y] } else { [0.; 2] };
                args[2] = [f32::from_bits(size.cx as u32), f32::from_bits(size.cy as u32), lx, ly];
                args[3] = [light, scene.joins.count as f32, if pressure > 0. { px - r.x } else { 0. }, pressure.max(0.)];
                args[4..].copy_from_slice(&scene.joins.data);
                for i in 0..scene.joins.count {
                    args[4 + 2 * i][0] -= r.x;
                    args[4 + 2 * i][1] -= r.y;
                    args[5 + 2 * i][1] -= r.x;
                    args[5 + 2 * i][2] -= r.y;
                }
                match ray.tracer.dispatch(&self.device, &args, [size.cx as u32, size.cy as u32]) {
                    Ok(map) => {
                        unsafe { self.context.PSSetShaderResources(2, Some(&[Some(map)])) };
                        self.pass(&rtv, vp, &ray.shaders[optics.ultra as usize], &bg.view, Some(soft));
                        unsafe { self.context.PSSetShaderResources(2, Some(&[None])) };
                        if let Err(e) = ray.tracer.consumed() {
                            *state = Err(e);
                        }
                        return Ok(());
                    }
                    Err(e) => {
                        *state = Err(e);
                    }
                }
            }
        } else if !optics.rtx {
            slot.take();
        }
        self.pass(&rtv, vp, pixel, &bg.view, Some(soft));
        Ok(())
    }

    fn render(&self, scene: &Scene, shape: Shape) -> Result<ID3D11Texture2D> {
        let margin = 2 * scene.margin() as u32;
        let (w, h) = (shape.rect.w.ceil() as u32 + margin, shape.rect.h.ceil() as u32 + margin);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let mut target = None;
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut target))?;
            let target = target.ok_or(E_FAIL)?;
            self.draw(&target, POINT::default(), DrawRegion::full(SIZE { cx: w as i32, cy: h as i32 }), scene, shape)?;
            Ok(target)
        }
    }

    // Only --render and tests read a texture back. The input is an app-owned
    // image. This function has no desktop or capture handle.
    pub(super) fn preview(&self, scene: &Scene, shape: Shape) -> Result<Rc<Bitmap>> {
        self.read_image(&self.render(scene, shape)?)
    }

    fn read_image(&self, target: &ID3D11Texture2D) -> Result<Rc<Bitmap>> {
        let (mut desc, mut read) = (D3D11_TEXTURE2D_DESC::default(), None);
        unsafe {
            target.GetDesc(&mut desc);
            let (w, h) = (desc.Width, desc.Height);
            desc.MipLevels = 1;
            desc.MiscFlags = 0;
            desc.BindFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            self.device.CreateTexture2D(&desc, None, Some(&mut read))?;
            let read = read.ok_or(E_FAIL)?;
            self.context.CopySubresourceRegion(&read, 0, 0, 0, 0, target, 0, None);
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

/// One small illustration shared by the lenses in the Appearance preview.
/// The illustration is supplied by the view, never by desktop duplication.
pub struct Preview {
    ray_source: OnceCell<Texture>,
    gpu: Rc<Gpu>,
    source: Texture,
    scale: f32,
    pointer: Option<(f32, f32)>,
}

impl Preview {
    pub fn point_at(&mut self, x: f32, y: f32) {
        self.pointer = Some((x * self.scale, y * self.scale));
    }
    pub(crate) fn new(gpu: Rc<Gpu>, area: Rect, scale: f32, draw: impl FnOnce(&IDXGISurface) -> Result<()>) -> Result<Self> {
        let r = area.scale(scale);
        let source = gpu.texture(r.w.ceil() as u32, r.h.ceil() as u32, r)?;
        unsafe {
            let surface = source.image.cast::<IDXGIResource1>()?.CreateSubresourceSurface(0)?;
            draw(&surface)?;
            gpu.context.GenerateMips(&source.view);
        }
        Ok(Self { gpu, source, scale, pointer: None, ray_source: OnceCell::new() })
    }

    pub(crate) fn ray_bitmap(&self, gpu: &Gpu, area: Rect, radius: f32, palette: &Palette, strength: f32) -> Result<Rc<Bitmap>> {
        if gpu.ray_unavailable() {
            return Err(DXGI_ERROR_UNSUPPORTED.into());
        }
        // Only the synthetic settings illustration crosses from Direct2D's WARP
        // device. Live wallpaper and desktop frames stay on the GPU.
        if self.ray_source.get().is_none() {
            let illustration = self.gpu.read_image(&self.source.image)?;
            let _ = self.ray_source.set(gpu.upload(&illustration, self.source.rect)?);
        }
        let source = self.ray_source.get().ok_or(E_FAIL)?;
        let scene = Scene { gpu, source, scale: self.scale, palette, revision: 0, pointer: self.pointer, strength, joins: Default::default() };
        gpu.preview(&scene, Shape { rect: area.scale(self.scale), radius: radius * self.scale })
    }

    pub(crate) fn lens(&self, area: Rect, radius: f32, palette: &Palette, strength: f32) -> Result<IDXGISurface> {
        let shape = Shape { rect: area.scale(self.scale), radius: radius * self.scale };
        let scene = Scene { gpu: &self.gpu, source: &self.source, scale: self.scale, palette, revision: 0, pointer: self.pointer, strength, joins: Default::default() };
        self.gpu.render(&scene, shape)?.cast()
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
    pub(super) joins: super::joins::Joins,
}

// The centred Apps group can leave hundreds of pixels of empty space.
// Map that distance to the natural glint radius of each facing rim.
pub(super) fn gap_anchor(r: Rect, scale: f32, (left, right): (f32, f32), (x, y): (f32, f32)) -> (f32, f32) {
    let radius = (0.82 * r.h.min(r.w)).min(54. * scale);
    if right - left <= radius || !(left..=right).contains(&x) {
        return (x, y);
    }
    let u = (x - left) / (right - left);
    if (r.right() - left).abs() <= scale {
        (left + u * radius, y)
    } else if (r.x - right).abs() <= scale {
        (right - (1. - u) * radius, y)
    } else {
        (x, y)
    }
}

// A normal gap is 8 DIPs. At its centre the two rims share the highlight.
// The shader also applies its own distance falloff beyond the bevel.
fn light_gain(r: Rect, scale: f32, (x, y): (f32, f32)) -> f32 {
    let dx = (r.x - x).max(x - r.right()).max(0.);
    let dy = (r.y - y).max(y - r.bottom()).max(0.);
    let t = (dx.max(dy) / (5. * scale)).min(1.);
    1. - 0.62 * t * t * (3. - 2. * t)
}

#[test]
fn gap_light_is_continuous_and_scales_with_dpi() {
    let a = smooth_shapes::rect(0., 0., 48., 40.);
    let b = smooth_shapes::rect(56., 0., 48., 40.);
    assert_eq!(gap_anchor(a, 1., (48., 56.), (52., 20.)), (52., 20.));
    let middle = gap_anchor(a, 1., (48., 648.), (348., 20.));
    assert!(middle.0 > 48. && middle.0 < 70. && near_rim(a, 1., middle));
    let brightness = |x| light_gain(a, 1., (x, 20.)).max(light_gain(b, 1., (x, 20.)));
    assert_eq!(brightness(48.), 1.);
    assert_eq!(brightness(56.), 1.);
    assert!((0.3..0.8).contains(&brightness(52.)));
    assert!(brightness(50.) > brightness(52.) && brightness(54.) > brightness(52.));
    assert_eq!(brightness(52.), light_gain(smooth_shapes::rect(0., 0., 96., 80.), 2., (104., 40.)));
}

// Keep in sync with the reach of glint() and the bevel in liquid.hlsl.
pub(super) fn near_rim(r: Rect, scale: f32, (x, y): (f32, f32)) -> bool {
    let reach = 94.0 * scale;
    let inner = reach + 15.0 * scale;
    r.inset(-reach, -reach).contains(x, y) && !r.inset(inner, inner).contains(x, y)
}

impl Scene<'_> {
    pub(crate) fn optics(&self) -> smooth_shapes::color::Optics {
        self.palette.optics
    }

    pub(crate) fn pressure(&self) -> ([f32; 3], f32) {
        (self.joins.pressure, self.scale)
    }

    pub(crate) fn margin(&self) -> f32 {
        // A smooth union reaches k/4 beyond the rim at the bisector.
        if self.joins.count == 0 {
            0.
        } else {
            (16. * self.scale).ceil()
        }
    }

    fn light(&self, r: Rect) -> Option<(f32, f32)> {
        self.pointer.filter(|&p| near_rim(r, self.scale, p))
    }
}

struct DrawRegion {
    size: SIZE,
    uv: [f32; 4],
    adaptive: bool,
}

impl DrawRegion {
    fn full(size: SIZE) -> Self {
        Self { size, uv: [0., 0., 1., 1.], adaptive: false }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct PaintKey {
    shape: Shape,
    revision: u64,
    source: u64,
    scale: f32,
    light: Option<(f32, f32)>,
    joins: super::joins::Joins,
    adaptive: bool,
}

impl DrawRegion {
    fn glint(r: Rect, size: SIZE, scale: f32, lights: [Option<(f32, f32)>; 2]) -> Option<(RECT, Self)> {
        // glint() has compact support inside 88 DIP on either axis.
        // Include the extinguished light, and round out by a filter pixel.
        let reach = 92. * scale;
        let (sx, sy) = (size.cx as f32 / r.w, size.cy as f32 / r.h);
        let mut dirty = RECT { left: size.cx, top: size.cy, right: 0, bottom: 0 };
        for (x, y) in lights.into_iter().flatten() {
            dirty.left = dirty.left.min(((x - r.x - reach) * sx).floor() as i32 - 1).max(0);
            dirty.top = dirty.top.min(((y - r.y - reach) * sy).floor() as i32 - 1).max(0);
            dirty.right = dirty.right.max(((x - r.x + reach) * sx).ceil() as i32 + 1).min(size.cx);
            dirty.bottom = dirty.bottom.max(((y - r.y + reach) * sy).ceil() as i32 + 1).min(size.cy);
        }
        let (w, h) = (dirty.right - dirty.left, dirty.bottom - dirty.top);
        if w <= 0 || h <= 0 || w * h >= size.cx * size.cy * 3 / 4 {
            return None;
        }
        let uv = [dirty.left as f32 / size.cx as f32, dirty.top as f32 / size.cy as f32, w as f32 / size.cx as f32, h as f32 / size.cy as f32];
        Some((dirty, Self { size: SIZE { cx: w, cy: h }, uv, adaptive: false }))
    }
}

pub(crate) struct Pane {
    surface: ICompositionDrawingSurfaceInterop,
    size: SIZE,
    pub brush: CompositionSurfaceBrush,
    pub fallback: CompositionBrush,
    last: Option<PaintKey>,
}

impl Pane {
    pub fn new(c: &Compositor, scene: &Scene, fallback: CompositionBrush, shape: Shape) -> Result<Self> {
        let size = buffer_size(shape, shape, scene.margin());
        let surfaces = scene.gpu.surfaces.as_ref().ok_or(E_FAIL)?;
        let surface = surfaces.CreateDrawingSurface(Size { Width: size.cx as f32, Height: size.cy as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok(Self { surface: surface.cast()?, size, brush, fallback, last: None })
    }

    pub fn paint(&mut self, scene: &Scene, shape: Shape, target: Shape, settled: bool) -> Result<()> {
        let key = PaintKey {
            shape,
            revision: scene.revision,
            source: scene.source.content_id,
            scale: scene.scale,
            light: scene.light(shape.rect),
            joins: scene.joins,
            adaptive: scene.optics().adaptive && !settled,
        };
        let mut size = buffer_size(shape, target, scene.margin());
        if !settled {
            // Reserve once for a growth. A shrinking pane releases its large
            // surface only after landing. Ignore small spring overshoots.
            let keep = |a: i32, b: i32| if b <= a + a / 8 { a } else { b };
            size = SIZE { cx: keep(self.size.cx, size.cx), cy: keep(self.size.cy, size.cy) };
        }
        if self.last == Some(key) && self.size == size {
            return Ok(());
        }
        let glint = self
            .last
            .filter(|old| settled && size == self.size && key.joins.count == 0 && key == (PaintKey { light: key.light, ..*old }))
            .and_then(|old| DrawRegion::glint(shape.rect, size, key.scale, [old.light, key.light]));
        let (update, mut region) = match glint {
            Some((dirty, part)) => (Some(dirty), part),
            None => (None, DrawRegion::full(size)),
        };
        region.adaptive = key.adaptive;
        if size != self.size {
            #[cfg(feature = "gpu-timing")]
            super::count(|w| w.resizes += 1);
            unsafe { self.surface.Resize(size)? };
            self.size = size;
        }
        let mut at = POINT::default();
        unsafe {
            let dx: IDXGISurface = self.surface.BeginDraw(update.as_ref().map(std::ptr::from_ref), &mut at)?;
            let draw = dx.cast().and_then(|tex| scene.gpu.draw(&tex, at, region, scene, shape));
            let end = self.surface.EndDraw();
            draw?;
            end?;
            crate::submitted();
        }
        self.last = Some(key);
        Ok(())
    }
}

#[test]
fn ultra_partial_glint_matches_whole_surface_and_erases_the_old_light() -> Result<()> {
    use smooth_shapes::{color::rgb, rect};
    let gpu = Gpu::on_device(Gpu::device(D3D_DRIVER_TYPE_WARP)?, None)?;
    let pixels = (0..640 * 256)
        .flat_map(|i| {
            let v = if (i % 640 + 2 * (i / 640)) % 12 < 5 { 220 } else { 42 };
            [v, v / 2, 255 - v, 255]
        })
        .collect();
    let source = gpu.upload(&Bitmap::new(640, 256, pixels), rect(0., 0., 640., 256.))?;
    let shape = Shape { rect: rect(31.5, 35., 489.5, 165.25), radius: 27.5 };
    let size = buffer_size(shape, shape, 0.);
    for smooth in [false, true] {
        let mut palette = Palette::new(true, rgb(0x4477ff), 0.62);
        palette.optics.ultra = true;
        palette.optics.smooth = smooth;
        let mut scene = Scene { gpu: &gpu, source: &source, scale: 1., palette: &palette, revision: 0, pointer: None, strength: 0.65, joins: Default::default() };
        let target = gpu.render(&scene, shape)?;
        for next in [Some((193., 36.)), Some((220., 38.)), None] {
            let (dirty, part) = DrawRegion::glint(shape.rect, size, scene.scale, [scene.pointer, next]).unwrap();
            scene.pointer = next;
            gpu.draw(&target, POINT { x: dirty.left, y: dirty.top }, part, &scene, shape)?;
            let partial = gpu.read_image(&target)?;
            let full = gpu.preview(&scene, shape)?;
            // Different viewport interpolation can round to adjacent 8-bit values.
            let error = partial.bgra.iter().zip(&full.bgra).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(error <= 1, "partial draw differs by {error}/255, smooth={smooth}");
        }
    }
    Ok(())
}

#[cfg(test)]
fn check_ray_glass(driver: D3D_DRIVER_TYPE, expect_hardware: bool) -> Result<()> {
    use smooth_shapes::{color::rgb, rect};
    let gpu = Gpu::on_device(Gpu::device(driver)?, None)?;
    let pixels = (0..480 * 240)
        .flat_map(|i| {
            let v = if (i % 480 + (i / 480) * 2) % 14 < 7 { 220 } else { 45 };
            [v, 255 - v, v / 2, 255]
        })
        .collect();
    let source = gpu.upload(&Bitmap::new(480, 240, pixels), rect(0., 0., 480., 240.))?;
    let shape = Shape { rect: rect(70., 35., 320., 162.), radius: 30. };
    let mut palette = Palette::new(true, rgb(0x4477ff), 0.62);
    for (smooth, ultra) in [(false, false), (true, false), (false, true), (true, true)] {
        palette.optics.smooth = smooth;
        palette.optics.ultra = ultra;
        let render = |p: &Palette| gpu.preview(&Scene { gpu: &gpu, source: &source, scale: 1., palette: p, revision: 0, pointer: Some((150., 36.)), strength: 0.65, joins: Default::default() }, shape);
        let plain = render(&palette)?;
        palette.optics.rtx = true;
        let traced = render(&palette)?;
        let state = gpu.ray.borrow().as_ref().unwrap().as_ref().map(|_| ()).map_err(Clone::clone);
        if expect_hardware {
            if let Err(e) = state {
                return Err(e.clone());
            }
            let mut changed = 0;
            for (i, (a, b)) in plain.bgra.as_chunks::<4>().0.iter().zip(traced.bgra.as_chunks::<4>().0).enumerate() {
                let x = i % 320;
                let y = i / 320;
                assert_eq!(a[3], b[3]);
                if (30..290).contains(&x) && (30..132).contains(&y) {
                    assert_eq!(a, b, "flat interior");
                }
                changed += usize::from(a != b);
            }
            assert!(changed > 1000, "only {changed} pixels changed");
            let mut scene = Scene { gpu: &gpu, source: &source, scale: 1., palette: &palette, revision: 0, pointer: None, strength: 0.65, joins: Default::default() };
            let target = gpu.render(&scene, shape)?;
            let size = buffer_size(shape, shape, 0.);
            for next in [Some((145., 36.)), Some((165., 41.)), None] {
                let (dirty, part) = DrawRegion::glint(shape.rect, size, 1., [scene.pointer, next]).unwrap();
                scene.pointer = next;
                gpu.draw(&target, POINT { x: dirty.left, y: dirty.top }, part, &scene, shape)?;
                let partial = gpu.read_image(&target)?;
                let whole = gpu.preview(&scene, shape)?;
                let error = partial.bgra.iter().zip(&whole.bgra).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(error <= 2, "DXR partial update differs by {error}/255");
            }
            eprintln!("DXR frame smooth={smooth}, ultra={ultra}, changed_pixels={changed}");
            assert_eq!(traced.bgra, render(&palette)?.bgra, "static ray result");
            // At 1.5 px the contact has displaced the lip past the sample.
            // No ray from the original profile should leak into the cutout.
            let mut off = palette;
            off.optics.rtx = false;
            scene.joins.pressure = [230., 36., 1.];
            let reference = gpu.preview(&Scene { palette: &off, ..scene }, shape)?;
            let pressed = gpu.preview(&scene, shape)?;
            let lip = (320 + 154) * 4..(320 + 166) * 4;
            assert_eq!(pressed.bgra[lip.clone()], reference.bgra[lip], "rays outside the deformed lip");
            #[cfg(feature = "gpu-timing")]
            {
                super::take_work();
                let again = gpu.preview(&scene, shape)?;
                assert_eq!(again.bgra, pressed.bgra);
                assert_eq!(super::take_work().rtx_dispatches, 0, "reuse the same optical paths");
                scene.joins.pressure[2] = 0.6;
                let release = gpu.preview(&scene, shape)?;
                assert_ne!(release.bgra, pressed.bgra);
                assert_eq!(super::take_work().rtx_dispatches, 1, "pressure changes the transport");
            }
            // A second capsule touches the upper lip. A press at the seam
            // must leave its shared highlight and coverage unchanged.
            scene.scale = 1.5;
            scene.joins.count = 1;
            scene.joins.data[0] = [230., 6., 84., 23.];
            scene.joins.data[1] = [23., 230., 32., 65.];
            scene.joins.pressure = [230., 36., 0.];
            let joined = gpu.preview(&scene, shape)?;
            scene.joins.pressure[2] = 1.;
            let touched = gpu.preview(&scene, shape)?;
            assert_ne!(joined.bgra, touched.bgra);
            let margin = scene.margin() as usize;
            let stride = 320 + margin * 2;
            for y in margin - 6..margin + 8 {
                let center = y * stride + margin + 160;
                let band = (center - 24) * 4..(center + 24) * 4;
                assert_eq!(joined.bgra[band.clone()], touched.bgra[band]);
            }
            let untraced = gpu.preview(&Scene { palette: &off, ..scene }, shape)?;
            assert!(untraced.bgra.as_chunks::<4>().0.iter().zip(touched.bgra.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3]));
        } else {
            assert!(state.is_err());
            assert_eq!(plain.bgra, traced.bgra);
        }
        palette.optics.rtx = false;
        assert_eq!(plain.bgra, render(&palette)?.bgra);
        assert!(gpu.ray.borrow().is_none());
    }
    Ok(())
}

#[test]
#[ignore = "requires a hardware DXR 1.1 adapter"]
fn rtx_live_hardware_rim() -> Result<()> {
    check_ray_glass(D3D_DRIVER_TYPE_HARDWARE, true)
}

#[test]
fn rtx_warp_uses_selected_optics() -> Result<()> {
    check_ray_glass(D3D_DRIVER_TYPE_WARP, false)
}

fn buffer_size(shape: Shape, target: Shape, margin: f32) -> SIZE {
    let side = |a: f32, b: f32| (a.max(b) + 2. * margin).ceil().clamp(1.0, 8192.0) as i32;
    SIZE { cx: side(shape.rect.w, target.rect.w), cy: side(shape.rect.h, target.rect.h) }
}
