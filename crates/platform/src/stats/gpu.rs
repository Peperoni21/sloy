//! WDDM process counters. Two snapshots per measurement, no background polling.
use std::collections::BTreeMap;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

#[derive(Default)]
pub struct GpuSnapshot {
    time: u64,
    engines: BTreeMap<(u32, String), u64>,
    memory: BTreeMap<u32, (u64, u64)>,
}

#[derive(Clone, Copy, Debug)]
pub struct GpuUsage {
    pub percent: f64,
    pub dedicated: u64,
    pub shared: u64,
    pub busy_ms: f64,
}

#[derive(Clone, Copy)]
enum Counter {
    Engine,
    Dedicated,
    Shared,
}

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.0);
        }
    }
}

impl GpuSnapshot {
    pub fn capture(pids: &[u32]) -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let query = Query(query);
            let mut counters = [
                (Counter::Engine, w!("\\GPU Engine(*)\\Running Time"), PDH_HCOUNTER::default()),
                (Counter::Dedicated, w!("\\GPU Process Memory(*)\\Dedicated Usage"), PDH_HCOUNTER::default()),
                (Counter::Shared, w!("\\GPU Process Memory(*)\\Shared Usage"), PDH_HCOUNTER::default()),
            ];
            for (_, name, handle) in &mut counters {
                if PdhAddEnglishCounterW(query.0, *name, 0, handle) != 0 {
                    return None;
                }
            }
            if PdhCollectQueryData(query.0) != 0 {
                return None;
            }
            let mut sample = Self::default();
            for (counter, _, handle) in counters {
                let (mut bytes, mut count) = (0, 0);
                if PdhGetRawCounterArrayW(handle, &mut bytes, &mut count, None) != PDH_MORE_DATA || bytes > 64 * 1024 * 1024 {
                    return None;
                }
                // The UTF-16 instance names live at the end of the same aligned buffer.
                let mut data = vec![PDH_RAW_COUNTER_ITEM_W::default(); (bytes as usize).div_ceil(size_of::<PDH_RAW_COUNTER_ITEM_W>())];
                if PdhGetRawCounterArrayW(handle, &mut bytes, &mut count, Some(data.as_mut_ptr())) != 0 {
                    return None;
                }
                for item in data.iter().take(count as usize) {
                    let raw = item.RawValue;
                    if raw.CStatus > 1 || raw.FirstValue < 0 || item.szName.is_null() {
                        continue;
                    }
                    let Ok(name) = item.szName.to_string() else { continue };
                    let Some(pid) = name.strip_prefix("pid_").and_then(|s| s.split_once('_')).and_then(|(id, _)| id.parse::<u32>().ok()) else { continue };
                    if !pids.contains(&pid) {
                        continue;
                    }
                    if matches!(counter, Counter::Engine) {
                        sample.time = super::ft(raw.TimeStamp);
                    }
                    sample.insert(&name, raw.FirstValue as u64, counter);
                }
            }
            (sample.time > 0).then_some(sample)
        }
    }

    fn insert(&mut self, name: &str, value: u64, counter: Counter) {
        let Some((pid, label)) = name.strip_prefix("pid_").and_then(|s| s.split_once('_')) else { return };
        let Ok(pid) = pid.parse::<u32>() else { return };
        match counter {
            Counter::Engine => {
                self.engines.insert((pid, label.to_owned()), value);
            }
            Counter::Dedicated => self.memory.entry(pid).or_default().0 += value,
            Counter::Shared => self.memory.entry(pid).or_default().1 += value,
        }
    }

    pub fn since(&self, before: &Self, pids: &[u32]) -> Option<GpuUsage> {
        let elapsed = self.time.checked_sub(before.time)?;
        if elapsed == 0 {
            return None;
        }
        // Parallel engines overlap. Group the same physical engine across the
        // process tree, then use its busiest engine rather than summing percentages.
        let mut totals = BTreeMap::new();
        for (key, ticks) in &self.engines {
            if !pids.contains(&key.0) {
                continue;
            }
            if let Some(old) = before.engines.get(key) {
                *totals.entry(&key.1).or_insert(0u64) += ticks.checked_sub(*old)?;
            }
        }
        let busy = *totals.values().max()?;
        let (mut dedicated, mut shared) = (0, 0);
        let mut found = false;
        for (id, (d, s)) in &self.memory {
            if pids.contains(id) {
                dedicated += d;
                shared += s;
                found = true;
            }
        }
        found.then_some(GpuUsage { percent: (100. * busy as f64 / elapsed as f64).min(100.), busy_ms: busy as f64 / 10_000., dedicated, shared })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engines_are_grouped_by_adapter_and_engine_not_by_process_or_type() {
        let mut a = GpuSnapshot::default();
        let mut b = GpuSnapshot::default();
        for (pid, engine, ticks) in [(7, 0, 180_000), (8, 0, 200_000), (7, 1, 310_000), (9, 0, 900_000)] {
            let name = format!("pid_{pid}_luid_0x0000_0xDD_phys_0_eng_{engine}_engtype_3D");
            a.insert(&name, 20, Counter::Engine);
            b.insert(&name, 20 + ticks, Counter::Engine);
        }
        a.time = 100;
        b.time = 1_000_100;
        b.insert("pid_8_luid_0x0000_0xDD_phys_0", 350, Counter::Dedicated);
        b.insert("pid_9_luid_0x0000_0xDD_phys_0", 999, Counter::Dedicated);
        let usage = b.since(&a, &[7, 8]).unwrap();
        assert_eq!((usage.percent, usage.dedicated, usage.busy_ms), (38., 350, 38.));
        assert!(b.since(&a, &[77]).is_none());
    }
}
