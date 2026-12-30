//! Optional timing of the Liquid Glass command stream. No queries are made
//! in a shipping binary or in the main WDDM utilization comparison.
use std::collections::VecDeque;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{E_FAIL, S_FALSE};
use windows::Win32::Graphics::Direct3D11::*;

struct Frame {
    clock: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
    painted: bool,
}

impl Frame {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let query = |kind| {
            let mut slot = None;
            let desc = D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 };
            unsafe { device.CreateQuery(&desc, Some(&mut slot))? };
            slot.ok_or_else(|| windows::core::Error::from(E_FAIL))
        };
        Ok(Self { clock: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?, start: query(D3D11_QUERY_TIMESTAMP)?, end: query(D3D11_QUERY_TIMESTAMP)?, painted: false })
    }

    fn elapsed(&self, context: &ID3D11DeviceContext, samples: &mut Vec<f64>) -> Result<bool> {
        // windows-rs maps both S_OK and S_FALSE to Ok(()). Keep the original
        // HRESULT to distinguish a completed timestamp from an unfinished query.
        let read = |q: &ID3D11Query, dest: *mut std::ffi::c_void, size| {
            let status = unsafe { (context.vtable().GetData)(context.as_raw(), q.as_raw(), dest, size, D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32) };
            status.ok().map(|()| status != S_FALSE)
        };
        let mut clock = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        if !read(&self.clock, std::ptr::from_mut(&mut clock).cast(), size_of_val(&clock) as u32)? {
            return Ok(false);
        }
        if !self.painted || clock.Disjoint.as_bool() || clock.Frequency == 0 {
            return Ok(true);
        }
        let (mut start, mut end) = (0u64, 0u64);
        if !read(&self.start, std::ptr::from_mut(&mut start).cast(), size_of::<u64>() as u32)? || !read(&self.end, std::ptr::from_mut(&mut end).cast(), size_of::<u64>() as u32)? {
            return Ok(false);
        }
        if end > start {
            samples.push((end - start) as f64 * 1000. / clock.Frequency as f64);
        }
        Ok(true)
    }
}

pub(super) struct Timer {
    context: ID3D11DeviceContext,
    free: Vec<Frame>,
    pending: VecDeque<Frame>,
    active: Option<Frame>,
}

impl Timer {
    pub fn new(context: ID3D11DeviceContext) -> Result<Self> {
        let device = unsafe { context.GetDevice()? };
        let free = (0..32).map(|_| Frame::new(&device)).collect::<Result<Vec<_>>>()?;
        Ok(Self { context, free, pending: VecDeque::new(), active: None })
    }

    pub fn start_interval(&mut self) {
        for frame in &mut self.pending {
            frame.painted = false;
        }
    }

    pub fn begin(&mut self, samples: &mut Vec<f64>) -> Result<()> {
        while let Some(frame) = self.pending.front() {
            if !frame.elapsed(&self.context, samples)? {
                break;
            }
            self.free.push(self.pending.pop_front().unwrap());
        }
        // Never block a frame waiting for a GPU timestamp.
        if let Some(frame) = self.free.pop() {
            unsafe {
                self.context.Begin(&frame.clock);
                self.context.End(&frame.start);
            }
            self.active = Some(frame);
        }
        Ok(())
    }

    pub fn end(&mut self, painted: bool) {
        if let Some(mut frame) = self.active.take() {
            unsafe {
                self.context.End(&frame.end);
                self.context.End(&frame.clock);
            }
            frame.painted = painted;
            self.pending.push_back(frame);
        }
    }
}
