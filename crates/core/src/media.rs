//! Keys have meaning only inside a single running media worker.
pub type SessionKey = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Auto,
    Selected(SessionKey),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target(pub SessionKey, pub u64);

impl Selection {
    /// Call only after a complete enumeration. A failed read is not an empty list.
    pub fn resolve(&mut self, keys: &[SessionKey], current: Option<SessionKey>) -> Option<SessionKey> {
        if let Self::Selected(k) = *self {
            if keys.contains(&k) {
                return Some(k);
            }
            *self = Self::Auto;
        }
        current.filter(|k| keys.contains(k))
    }
}
pub fn cycle(keys: &[SessionKey], current: Option<SessionKey>) -> Option<SessionKey> {
    let next = keys.iter().position(|k| Some(*k) == current).map_or(0, |i| i + 1);
    keys.get(next).or_else(|| keys.first()).copied()
}
pub fn valid(expected: Target, actual: Option<Target>) -> bool {
    Some(expected) == actual
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_source_identity_and_commands() {
        let mut mode = Selection::Selected(3);
        let mut log = vec![];
        for keys in [&[1, 2, 3][..], &[3, 1, 2], &[4, 1, 2]] {
            let at = mode.resolve(keys, Some(2));
            if valid(Target(3, 1), at.map(|k| Target(k, 1))) {
                log.push(at.unwrap());
            }
        }
        assert_eq!(log, [3, 3]);
        assert_eq!(mode, Selection::Auto);
        assert_eq!(mode.resolve(&[2, 4], Some(4)), Some(4));
        assert!(!valid(Target(4, 1), Some(Target(4, 2))));
        assert_eq!(cycle(&[2, 4], Some(4)), Some(2));
        assert_eq!(cycle(&[], None), None);
    }
}
