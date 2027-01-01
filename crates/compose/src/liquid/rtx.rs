//! DXR 1.1 traces the normal section of the moving glass rim. Only optical
//! offsets cross the device boundary. The compositor keeps its original D3D11
//! device, wallpaper cache, capture filtering and native text surfaces.
use std::mem::ManuallyDrop;
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, GENERIC_ALL, HANDLE};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

#[cfg(embedded_dxr)]
const CODE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass.dxil"));
#[cfg(not(embedded_dxr))]
const CODE: &[u8] = &[];

fn barrier(list: &ID3D12GraphicsCommandList4) {
    // A null UAV barrier orders all previous UAV / AS writes on this queue.
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    unsafe { list.ResourceBarrier(&[barrier]) };
}

unsafe fn transition(list: &ID3D12GraphicsCommandList4, texture: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) {
    let mut barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER { pResource: ManuallyDrop::new(Some(texture.clone())), Subresource: 0, StateBefore: before, StateAfter: after }),
        },
        ..Default::default()
    };
    list.ResourceBarrier(std::slice::from_ref(&barrier));
    ManuallyDrop::drop(&mut (*barrier.Anonymous.Transition).pResource);
}

unsafe fn resource(device: &ID3D12Device5, heap: D3D12_HEAP_TYPE, flags: D3D12_HEAP_FLAGS, desc: D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource> {
    let properties = D3D12_HEAP_PROPERTIES { Type: heap, CreationNodeMask: 1, VisibleNodeMask: 1, ..Default::default() };
    let mut res = None;
    device.CreateCommittedResource(&properties, flags, &desc, state, None, &mut res)?;
    Ok(res.ok_or(E_FAIL)?)
}

unsafe fn buffer(device: &ID3D12Device5, bytes: u64, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if heap == D3D12_HEAP_TYPE_DEFAULT { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    resource(device, heap, D3D12_HEAP_FLAG_NONE, desc, state)
}

unsafe fn upload<T: Copy>(device: &ID3D12Device5, data: &[T]) -> Result<ID3D12Resource> {
    let bytes = size_of_val(data);
    let res = buffer(device, bytes as u64, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ)?;
    let mut ptr = std::ptr::null_mut();
    res.Map(0, Some(&D3D12_RANGE::default()), Some(&mut ptr))?;
    std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), ptr.cast(), bytes);
    res.Unmap(0, None);
    Ok(res)
}

fn glass_section() -> Vec<[f32; 3]> {
    // A closed section with two flat faces and a half-elliptical polished edge.
    let mut contour = vec![(12., -0.62)];
    for i in 0..=96 {
        let angle = std::f32::consts::PI * (i as f32 / 96. - 0.5);
        contour.push((1. - angle.cos(), 0.62 * angle.sin()));
    }
    contour.extend([(12., 0.62), (12., -0.62)]);
    let mut vertices = Vec::new();
    for pair in contour.windows(2) {
        let [(ax, az), (bx, bz)] = [pair[0], pair[1]];
        vertices.extend([[ax, -2., az], [bx, -2., bz], [bx, 2., bz], [ax, -2., az], [bx, 2., bz], [ax, 2., az]]);
    }
    vertices
}

unsafe fn build_structure(device: &ID3D12Device5, list: &ID3D12GraphicsCommandList4, inputs: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS) -> Result<(ID3D12Resource, ID3D12Resource)> {
    let mut sizes = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
    device.GetRaytracingAccelerationStructurePrebuildInfo(&inputs, &mut sizes);
    let result = buffer(device, sizes.ResultDataMaxSizeInBytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)?;
    let scratch = buffer(device, sizes.ScratchDataSizeInBytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
    list.BuildRaytracingAccelerationStructure(
        &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            Inputs: inputs,
            DestAccelerationStructureData: result.GetGPUVirtualAddress(),
            ScratchAccelerationStructureData: scratch.GetGPUVirtualAddress(),
            ..Default::default()
        },
        None,
    );
    barrier(list);
    Ok((result, scratch))
}

struct SharedMap {
    texture: ID3D12Resource,
    input: ID3D11ShaderResourceView,
    heap: ID3D12DescriptorHeap,
    width: u32,
    height: u32,
    // Includes the exact output size (packed u32), draw origin and sample step.
    // The paths are independent of the backdrop, tint, blur and colour pass.
    paths: Option<[[u32; 4]; 12]>,
}

struct Recording {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList4,
    submitted: u64,
}

pub(super) struct Tracer {
    device: ID3D12Device5,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    context: ID3D11DeviceContext4,
    shared_fence: ID3D11Fence,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    _geometry: ID3D12Resource,
    scene: ID3D12Resource,
    records: Vec<Recording>,
    next_record: usize,
    map: Option<SharedMap>,
    submitted: u64,
}

impl Tracer {
    pub fn new(lens: &ID3D11Device) -> Result<Self> {
        unsafe {
            let adapter = lens.cast::<IDXGIDevice>()?.GetAdapter()?;
            if adapter.cast::<IDXGIAdapter1>()?.GetDesc1()?.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || CODE.is_empty() {
                return Err(DXGI_ERROR_UNSUPPORTED.into());
            }
            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?;
            let device: ID3D12Device5 = device.ok_or(E_FAIL)?;
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&mut options as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS5).cast(), size_of_val(&options) as u32)?;
            if options.RaytracingTier.0 < D3D12_RAYTRACING_TIER_1_1.0 {
                return Err(DXGI_ERROR_UNSUPPORTED.into());
            }
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })?;
            let root: ID3D12RootSignature = device.CreateRootSignature(0, CODE)?;
            let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: CODE.as_ptr().cast(), BytecodeLength: CODE.len() },
                ..Default::default()
            };
            let pipeline = device.CreateComputePipelineState(&desc);
            ManuallyDrop::drop(&mut desc.pRootSignature);
            let pipeline: ID3D12PipelineState = pipeline?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_SHARED)?;
            let handle = device.CreateSharedHandle(&fence, None, GENERIC_ALL.0, PCWSTR::null())?;
            let mut shared_fence = None;
            let shared = lens.cast::<ID3D11Device5>().and_then(|d| d.OpenSharedFence(handle, &mut shared_fence));
            let _ = CloseHandle(handle);
            shared?;
            let shared_fence = shared_fence.ok_or(E_FAIL)?;
            let context = lens.GetImmediateContext()?.cast()?;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList4 = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            let mesh = glass_section();
            let vertices = upload(&device, &mesh)?;
            let tri = D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                VertexCount: mesh.len() as u32,
                VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: vertices.GetGPUVirtualAddress(), StrideInBytes: 12 },
                ..Default::default()
            };
            let geometry = D3D12_RAYTRACING_GEOMETRY_DESC {
                Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
                Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
                Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 { Triangles: tri },
            };
            let base = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
                Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
                Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
                NumDescs: 1,
                DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
                Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &geometry },
            };
            let (blas, _scratch) = build_structure(&device, &list, base)?;
            let instances = upload(
                &device,
                &[D3D12_RAYTRACING_INSTANCE_DESC {
                    Transform: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                    _bitfield1: 0xff00_0000,
                    AccelerationStructure: blas.GetGPUVirtualAddress(),
                    ..Default::default()
                }],
            )?;
            let (scene, _top_scratch) = build_structure(
                &device,
                &list,
                D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
                    Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
                    Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { InstanceDescs: instances.GetGPUVirtualAddress() },
                    ..base
                },
            )?;
            list.Close()?;
            queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            queue.Signal(&fence, 1)?;
            fence.SetEventOnCompletion(1, HANDLE::default())?;
            device.GetDeviceRemovedReason()?;
            Ok(Self {
                device,
                queue,
                fence,
                context,
                shared_fence,
                root,
                pipeline,
                _geometry: blas,
                scene,
                records: vec![Recording { allocator, list, submitted: 1 }],
                next_record: 0,
                map: None,
                submitted: 1,
            })
        }
    }

    unsafe fn wait(&self, n: u64) -> Result<()> {
        if self.fence.GetCompletedValue() < n {
            self.fence.SetEventOnCompletion(n, HANDLE::default())?;
        }
        self.device.GetDeviceRemovedReason()
    }

    unsafe fn output(&mut self, lens: &ID3D11Device, w: u32, h: u32) -> Result<()> {
        if self.map.as_ref().is_some_and(|m| m.width >= w && m.height >= h) {
            return Ok(());
        }
        // Only grow in 64-pixel increments. Keep the old texture and descriptor
        // live until both queues finish reading it.
        self.wait(self.submitted)?;
        let w = w.max(self.map.as_ref().map_or(0, |m| m.width)).next_multiple_of(64);
        let h = h.max(self.map.as_ref().map_or(0, |m| m.height)).next_multiple_of(64);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_UNORDERED_ACCESS).0 as u32,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED).0 as u32,
            ..Default::default()
        };
        let mut image = None;
        lens.CreateTexture2D(&desc, None, Some(&mut image))?;
        let image = image.ok_or(E_FAIL)?;
        let handle = image.cast::<IDXGIResource1>()?.CreateSharedHandle(None, (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0, PCWSTR::null())?;
        let mut texture = None;
        let opened = self.device.OpenSharedHandle(handle, &mut texture);
        let _ = CloseHandle(handle);
        opened?;
        let texture: ID3D12Resource = texture.ok_or(E_FAIL)?;
        let mut input = None;
        lens.CreateShaderResourceView(&image, None, Some(&mut input))?;
        let heap: ID3D12DescriptorHeap = self.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })?;
        self.device.CreateUnorderedAccessView(&texture, None, None, heap.GetCPUDescriptorHandleForHeapStart());
        self.map = Some(SharedMap { texture, input: input.ok_or(E_FAIL)?, heap, width: w, height: h, paths: None });
        Ok(())
    }

    pub fn dispatch(&mut self, lens: &ID3D11Device, constants: &[[f32; 4]; 12], size: [u32; 2]) -> Result<ID3D11ShaderResourceView> {
        unsafe {
            self.output(lens, size[0], size[1])?;
            let map = self.map.as_ref().ok_or(E_FAIL)?;
            let key = constants.map(|v| v.map(f32::to_bits));
            if map.paths == Some(key) {
                // Still call consumed() after every D3D11 draw. The next writer
                // must wait for the most recent reader, including cache hits.
                return Ok(map.input.clone());
            }
            // A burst of several panes can be queued before DWM presents. A
            // command allocator is reset only after its own DXR list completes.
            let i = self.next_record;
            if self.records[i].submitted > self.fence.GetCompletedValue() && self.records.len() < 16 {
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                let list: ID3D12GraphicsCommandList4 = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                list.Close()?;
                self.records.push(Recording { allocator, list, submitted: 0 });
                self.next_record = self.records.len() - 1;
            }
            let i = self.next_record;
            self.next_record = (i + 1) % self.records.len();
            self.wait(self.records[i].submitted)?;
            let record = &mut self.records[i];
            record.allocator.Reset()?;
            let list = &record.list;
            list.Reset(&record.allocator, &self.pipeline)?;
            list.SetComputeRootSignature(&self.root);
            list.SetDescriptorHeaps(&[Some(map.heap.clone())]);
            list.SetComputeRoot32BitConstants(0, 48, constants.as_ptr().cast(), 0);
            list.SetComputeRootShaderResourceView(1, self.scene.GetGPUVirtualAddress());
            list.SetComputeRootDescriptorTable(2, map.heap.GetGPUDescriptorHandleForHeapStart());
            transition(list, &map.texture, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
            transition(list, &map.texture, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
            list.Close()?;
            self.queue.Wait(&self.fence, self.submitted)?;
            self.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            let written = self.submitted + 1;
            self.queue.Signal(&self.fence, written)?;
            self.submitted = written;
            record.submitted = written;
            self.context.Wait(&self.shared_fence, written)?;
            #[cfg(feature = "gpu-timing")]
            super::count(|w| w.rtx_dispatches += 1);
            let input = map.input.clone();
            self.map.as_mut().unwrap().paths = Some(key);
            Ok(input)
        }
    }

    pub fn consumed(&mut self) -> Result<()> {
        unsafe {
            self.context.Signal(&self.shared_fence, self.submitted + 1)?;
            self.context.Flush();
            self.submitted += 1;
        }
        Ok(())
    }
}

impl Drop for Tracer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.wait(self.submitted);
        }
    }
}
