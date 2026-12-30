//! An independent D3D11 device. Only the glass uses hardware. Text and icons
//! keep their WARP surfaces, and never pass through the lens.
use crate::{Bitmap, Shape};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::cell::RefCell;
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
    horizontal: Vec<u8>,
    vertical: Vec<u8>,
}

fn shaders() -> Result<&'static Shaders> {
    static CODE: OnceLock<Result<Shaders>> = OnceLock::new();
    CODE.get_or_init(|| {
        Ok(Shaders {
            vs: compile(s!("vs"), s!("vs_4_0"))?,
            ps: compile(s!("ps"), s!("ps_4_0"))?,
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
type Constants = [[f32; 4]; 17];

pub(super) struct Texture {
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
        unsafe { gpu.context.GenerateMips(&self.view) };
        if let Some(blur) = self.blur.get_mut() {
            blur.dirty = true;
        }
    }
}

pub(crate) struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    // Offscreen views and previews draw straight to a texture.
    surfaces: Option<CompositionGraphicsDevice>,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    horizontal: ID3D11PixelShader,
    vertical: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

impl Gpu {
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
            device.CreateVertexShader(&code.vs, None, Some(&mut vertex))?;
            let shader = |source: &[u8]| -> Result<ID3D11PixelShader> {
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
            Ok(Texture { image, view: view.ok_or(E_FAIL)?, rect, density: w as f32 / rect.w, blur: RefCell::default() })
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

    fn draw(&self, target: &ID3D11Texture2D, at: POINT, size: SIZE, scene: &Scene, shape: Shape) -> Result<()> {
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
        data[7..15].copy_from_slice(&scene.joins.data);
        let [px, py, pressure] = scene.joins.pressure;
        data[15] = [px, py, pressure, scene.palette.liquid_clarity];
        let optics = scene.palette.optics;
        // Keep the work grid bounded when the blur slider approaches zero.
        let step = (if optics.smooth { 4.15 } else { 8. }) * optics.blur.max(0.5);
        data[16] = [optics.smooth as u8 as f32, optics.blur, optics.fringe, step];
        let vp = D3D11_VIEWPORT { TopLeftX: at.x as f32, TopLeftY: at.y as f32, Width: size.cx as f32, Height: size.cy as f32, MaxDepth: 1.0, ..Default::default() };
        unsafe {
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
        self.pass(&rtv.ok_or(E_FAIL)?, vp, &self.pixel, &bg.view, Some(soft));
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
            self.draw(&target, POINT::default(), SIZE { cx: w as i32, cy: h as i32 }, scene, shape)?;
            Ok(target)
        }
    }

    // Only --render and tests read a texture back. The input is an app-owned
    // image. This function has no desktop or capture handle.
    pub(super) fn preview(&self, scene: &Scene, shape: Shape) -> Result<Rc<Bitmap>> {
        let target = self.render(scene, shape)?;
        let (mut desc, mut read) = (D3D11_TEXTURE2D_DESC::default(), None);
        unsafe {
            target.GetDesc(&mut desc);
            let (w, h) = (desc.Width, desc.Height);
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

/// One small illustration shared by the lenses in the Appearance preview.
/// The illustration is supplied by the view, never by desktop duplication.
pub struct Preview {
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
        Ok(Self { gpu, source, scale, pointer: None })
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

type PaintKey = (Shape, u64, Option<(f32, f32)>, super::joins::Joins);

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
        let key = (shape, scene.revision, scene.light(shape.rect), scene.joins);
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
            crate::submitted();
        }
        self.last = Some(key);
        Ok(())
    }
}

fn buffer_size(shape: Shape, target: Shape, margin: f32) -> SIZE {
    let side = |a: f32, b: f32| (a.max(b) + 2. * margin).ceil().clamp(1.0, 8192.0) as i32;
    SIZE { cx: side(shape.rect.w, target.rect.w), cy: side(shape.rect.h, target.rect.h) }
}
