//! Processor, memory, disks, network traffic. Read only while something shows them.
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

mod footprint;
mod gpu;
pub use footprint::{Footprint, Reading};
pub use gpu::{GpuSnapshot, GpuUsage};

pub const CAPACITY_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

/// The counters currently consumed by a bar or an open details panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measures {
    pub cpu: bool,
    pub memory: bool,
    pub disks: bool,
    /// Physical drive counters are separate from logical volume capacity.
    pub disk_activity: bool,
    pub network: bool,
}

impl Measures {
    pub fn capacity_only(self) -> bool {
        self == Self { disks: true, ..Self::default() }
    }
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    /// Idle time and clock of each drive, by its number.
    drives: std::collections::HashMap<u32, (i64, i64)>,
    capacity: Option<(Instant, Vec<Disk>)>,
    #[cfg(test)]
    activity_samples: usize,
    #[cfg(test)]
    volume_reads: usize,
    per_process: std::collections::HashMap<u32, u64>,
    process_total: u64,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

impl Sampler {
    pub fn sample(&mut self) -> Stats {
        self.sample_for(Measures { cpu: true, memory: true, disks: true, disk_activity: true, network: true })
    }

    pub fn sample_for(&mut self, want: Measures) -> Stats {
        let mut out = Stats::default();
        if want.cpu {
            let (idle, total) = cpu_times();
            let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
            if self.cpu.1 != 0 && dt > 0 {
                out.cpu = 1. - di as f32 / dt as f32;
            }
            self.cpu = (idle, total);
        } else {
            self.cpu = (0, 0);
        }
        if want.memory {
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            unsafe {
                let _ = GlobalMemoryStatusEx(&mut m);
            }
            out.mem_total = m.ullTotalPhys;
            out.mem_used = m.ullTotalPhys - m.ullAvailPhys;
        }
        if want.network {
            let (rx, tx) = traffic();
            let now = Instant::now();
            if let Some((r0, t0, at)) = self.net {
                let s = (now - at).as_secs_f64().max(0.001);
                (out.down, out.up) = (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s);
            }
            self.net = Some((rx, tx, now));
        } else {
            self.net = None;
        }
        // The small free-space label changes much less often than the CPU graph.
        // Never replay cached data in the disk panel or across a hidden interval.
        if !want.disks || want.disk_activity {
            self.capacity = None;
        }
        if want.disks {
            // A standalone capacity timer already runs at CAPACITY_MS. Avoid
            // missing a refresh if its worker wakes a few milliseconds early.
            if let Some((_, disks)) = self.capacity.as_ref().filter(|(at, _)| !want.capacity_only() && at.elapsed() < std::time::Duration::from_millis(CAPACITY_MS)) {
                out.disks.clone_from(disks);
            } else {
                #[cfg(test)]
                {
                    self.volume_reads += 1;
                }
                out.disks = disks();
                if !want.disk_activity {
                    self.capacity = Some((Instant::now(), out.disks.clone()));
                }
            }
        }
        if want.disks && want.disk_activity {
            self.activity(&mut out.disks);
        } else {
            self.drives.clear();
        }
        out
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        #[cfg(test)]
        {
            self.activity_samples += 1;
        }
        let mut seen = std::collections::HashMap::new();
        for d in disks {
            let Some(n) = drive(d.letter) else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Vec<Process> {
        let mut out: Vec<Process> = vec![];
        let mut seen = std::collections::HashMap::new();
        let (_, total) = cpu_times();
        let dt = total.saturating_sub(self.process_total).max(1);
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if let Some(p) = (pid > 4).then(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()).flatten() {
                    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
                    let _ = GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                    let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let used = ft(k) + ft(u);
                    let cpu = self.per_process.get(&pid).map_or(0.0, |old| used.saturating_sub(*old) as f32 / dt as f32);
                    seen.insert(pid, used);
                    if !exe.is_empty() {
                        match out.iter_mut().find(|o| o.exe == exe) {
                            Some(o) => {
                                o.cpu += cpu;
                                o.memory += c.PrivateUsage as u64;
                            }
                            None => out.push(Process { exe, cpu, memory: c.PrivateUsage as u64 }),
                        }
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        if by_memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        out
    }
}

fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done = DeviceIoControl(h, code, None, 0, Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
fn drive(letter: char) -> Option<u32> {
    ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER).map(|d| d.DeviceNumber)
}
fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total, busy: 0.0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_counters_are_skipped_and_deltas_restart() {
        let mut sampler = Sampler { cpu: (1, 2), net: Some((5, 6, Instant::now())), ..Default::default() };
        sampler.drives.insert(0, (1, 2));
        let s = sampler.sample_for(Measures { memory: true, ..Default::default() });
        assert!(s.mem_total > 0 && s.disks.is_empty());
        assert!(sampler.net.is_none() && sampler.drives.is_empty());
        assert_eq!(sampler.cpu, (0, 0));
        let s = sampler.sample_for(Measures { cpu: true, ..Default::default() });
        assert_eq!(s, Stats::default());
        assert!(sampler.cpu.1 > 0);
    }
    #[test]
    fn resource_free_space_does_not_rescan_drives_on_cpu_ticks() {
        let mut sampler = Sampler::default();
        let bar = Measures { disks: true, cpu: true, ..Default::default() };
        let first = sampler.sample_for(bar);
        for _ in 0..5 {
            assert_eq!(sampler.sample_for(bar).disks, first.disks);
        }
        assert_eq!(sampler.volume_reads, 1, "static badge should reuse the capacity reading");
        sampler.capacity.as_mut().unwrap().0 -= std::time::Duration::from_secs(10);
        sampler.sample_for(bar);
        assert_eq!(sampler.volume_reads, 2, "stale free-space badge");
        sampler.sample_for(Measures { disk_activity: true, ..bar });
        sampler.sample_for(Measures { disk_activity: true, ..bar });
        assert_eq!((sampler.volume_reads, sampler.activity_samples), (4, 2), "details need current values");
        sampler.sample_for(Measures::default());
        sampler.sample_for(bar);
        assert_eq!(sampler.volume_reads, 5, "a newly shown badge must refresh immediately");
    }

    #[test]
    fn free_space_badge_skips_physical_drive_counters() {
        let mut sampler = Sampler::default();
        sampler.drives.insert(999, (1, 2));
        let stats = sampler.sample_for(Measures { disks: true, ..Default::default() });
        assert_eq!(sampler.activity_samples, 0);
        assert!(sampler.drives.is_empty());
        assert!(stats.disks.iter().all(|d| d.busy == 0.));
        sampler.sample();
        assert_eq!(sampler.activity_samples, 1);
    }

    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
}
