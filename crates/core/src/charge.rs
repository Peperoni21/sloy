//! Only confirmed identities participate in threshold crossings.
use std::collections::HashMap;

#[derive(Default)]
pub struct Monitor(HashMap<u128, bool>);
impl Monitor {
    pub fn observe(&mut self, key: u128, level: u8, threshold: u8) -> bool {
        if level > 100 {
            return false;
        }
        let armed = self.0.entry(key).or_insert(level > threshold);
        if level >= threshold + 5 {
            *armed = true;
        }
        if level <= threshold && *armed {
            *armed = false;
            true
        } else {
            false
        }
    }
}
#[derive(Clone, Copy)]
pub struct Identity<'a> {
    pub name: &'a str,
    pub container: Option<u128>,
}
/// Prefer the common Windows container. A name match is display-only, and
/// neither side may have another candidate, including a disconnected twin.
pub fn match_levels(devices: &[Identity<'_>], readings: &[(Identity<'_>, u8)]) -> Vec<Option<(u8, bool)>> {
    devices
        .iter()
        .map(|d| {
            if let Some(id) = d.container {
                let same = |p: &Identity<'_>| p.container == Some(id);
                if devices.iter().filter(|p| same(p)).count() != 1 {
                    return None;
                }
                let mut candidates = readings.iter().filter(|(p, _)| same(p));
                if let Some((_, level)) = candidates.next() {
                    return (*level <= 100 && candidates.next().is_none()).then_some((*level, true));
                }
            }
            let same = |p: &Identity<'_>| !d.name.trim().is_empty() && d.name.trim().eq_ignore_ascii_case(p.name.trim());
            if devices.iter().filter(|p| same(p)).count() != 1 {
                return None;
            }
            let mut candidates = readings.iter().filter(|(p, _)| same(p));
            let (p, level) = candidates.next()?;
            (*level <= 100 && candidates.next().is_none() && (d.container.is_none() || p.container.is_none())).then_some((*level, false))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_charge_thresholds() {
        for (samples, count) in [(&[35, 21, 20, 19, 20, 21, 20][..], 1), (&[21, 18, 24, 19, 25, 20], 2), (&[12, 11, 255, 10], 0), (&[28, 0], 1)] {
            let mut monitor = Monitor::default();
            assert_eq!(samples.iter().filter(|v| monitor.observe(1, **v, 20)).count(), count);
        }
    }
    #[test]
    fn device_charge_independent_recovery() {
        let mut m = Monitor::default();
        for key in [1, 2] {
            assert!(!m.observe(key, 21, 20));
            assert!(m.observe(key, 20, 20));
        }
        assert!(!m.observe(1, 25, 20));
        assert!(!m.observe(2, 19, 20));
        assert!(m.observe(1, 18, 20));
        assert!(!m.observe(2, 18, 20));
    }
    #[test]
    fn device_charge_matching() {
        let a = Identity { name: "headset", container: Some(1) };
        let b = Identity { name: "headset", container: Some(2) };
        let unknown = Identity { name: "headset", container: None };
        assert_eq!(match_levels(&[a, b], &[(unknown, 9)]), [None, None]);
        assert_eq!(match_levels(&[a], &[(unknown, 9), (unknown, 10)]), [None]);
        assert_eq!(match_levels(&[a, b], &[(b, 0), (a, 255)]), [None, Some((0, true))]);
        assert_eq!(match_levels(&[a], &[(unknown, 9)]), [Some((9, false))]);
        assert_eq!(match_levels(&[a], &[(b, 9)]), [None]);
    }
    #[test]
    fn device_charge_config() {
        for t in ["45", "'broken'"] {
            let c = crate::config::Config::parse(&format!("[alerts]\nbluetooth_low=true\nseconds=10\nbluetooth_threshold={t}"));
            assert!(c.alerts.bluetooth_low);
            assert_eq!((c.alerts.seconds, c.alerts.bluetooth_threshold), (10, 20));
        }
    }
}
