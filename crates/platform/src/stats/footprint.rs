//! Two snapshots for the Resources page. Never poll all applications or read
//! their command lines. Only Layers, its mod workers and their WebViews count.
use super::{cpu_times, ft};
use super::{GpuSnapshot, GpuUsage};
use std::collections::{BTreeMap, BTreeSet};
use windows::core::Result;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;

pub struct Footprint {
    machine: u64,
    times: BTreeMap<(u32, u64), u64>,
    private: u64,
    gpu: Option<GpuSnapshot>,
}

pub struct Reading {
    pub cpu_percent: f64,
    pub private_bytes: u64,
    pub gpu: Option<GpuUsage>,
}

fn include_webviews(pids: &mut BTreeSet<u32>, browsers: &[(u32, u32)]) {
    loop {
        let before = pids.len();
        for &(child, parent) in browsers {
            if pids.contains(&parent) {
                pids.insert(child);
            }
        }
        if pids.len() == before {
            break;
        }
    }
}

impl Footprint {
    pub fn capture(workers: impl Iterator<Item = u32>) -> Result<Self> {
        let mut pids = BTreeSet::from([std::process::id()]);
        pids.extend(workers);
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
            let mut item = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut browsers = Vec::new();
            let mut more = Process32FirstW(snapshot, &mut item).is_ok();
            while more {
                if crate::util::text(&item.szExeFile).eq_ignore_ascii_case("msedgewebview2.exe") {
                    browsers.push((item.th32ProcessID, item.th32ParentProcessID));
                }
                more = Process32NextW(snapshot, &mut item).is_ok();
            }
            CloseHandle(snapshot)?;
            include_webviews(&mut pids, &browsers);
            let gpu = GpuSnapshot::capture(&pids.iter().copied().collect::<Vec<_>>());
            let mut sample = Self { machine: cpu_times().1, times: BTreeMap::new(), private: 0, gpu };
            for pid in pids {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
                let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
                let (mut birth, mut end, mut kernel, mut user) = Default::default();
                let read = GetProcessTimes(handle, &mut birth, &mut end, &mut kernel, &mut user)
                    .and_then(|_| GetProcessMemoryInfo(handle, &mut memory as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32));
                CloseHandle(handle)?;
                read?;
                sample.times.insert((pid, ft(birth)), ft(kernel) + ft(user));
                sample.private += memory.PrivateUsage as u64;
            }
            Ok(sample)
        }
    }

    pub fn since(&self, before: &Self) -> Option<Reading> {
        // A renderer that started or exited halfway through the interval
        // makes the CPU delta ambiguous. Avoid displaying a partial total.
        let total = self.machine.checked_sub(before.machine)?;
        if total == 0 || !self.times.keys().eq(before.times.keys()) {
            return None;
        }
        let used = self.times.iter().map(|(key, value)| value.saturating_sub(before.times[key])).sum::<u64>();
        let gpu = self.gpu.as_ref().zip(before.gpu.as_ref()).and_then(|(a, b)| a.since(b, &self.times.keys().map(|k| k.0).collect::<Vec<_>>()));
        Some(Reading { cpu_percent: 100. * used as f64 / total as f64, private_bytes: self.private, gpu })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_meter_excludes_other_apps_and_counts_nested_renderers_once() {
        let mut pids = BTreeSet::from([1, 2]);
        include_webviews(&mut pids, &[(10, 9), (8, 1), (9, 2), (60, 59), (10, 9)]);
        assert_eq!(pids, BTreeSet::from([1, 2, 8, 9, 10]));
    }

    #[test]
    fn resource_meter_uses_total_cpu_and_rejects_recycled_process_ids() {
        let start = Footprint { machine: 100, times: BTreeMap::from([((8, 3), 10), ((9, 4), 20)]), private: 5, gpu: None };
        let mut end = Footprint { machine: 500, times: BTreeMap::from([((8, 3), 15), ((9, 4), 25)]), private: 12, gpu: None };
        let reading = end.since(&start).unwrap();
        assert_eq!((reading.cpu_percent, reading.private_bytes), (2.5, 12));
        assert!(start.since(&start).is_none());
        end.times.remove(&(8, 3));
        assert!(end.since(&start).is_none());
        end.times.insert((8, 7), 12);
        assert!(end.since(&start).is_none());
    }
}
