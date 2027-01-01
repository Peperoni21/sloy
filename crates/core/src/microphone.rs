//! Ephemeral communications input. Never serialized or exposed to mods.
#[derive(Clone, PartialEq, Eq, Default)]
pub enum MicState {
    Missing,
    #[default]
    Unavailable,
    Ready {
        id: String,
        generation: u64,
        name: String,
        muted: bool,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub generation: u64,
    pub muted: bool,
    pub serial: u64,
}
impl Request {
    pub fn valid(&self, state: &MicState) -> bool {
        matches!(state,MicState::Ready{id,generation,muted,..} if id==&self.id && *generation==self.generation && *muted!=self.muted)
    }
}
#[derive(Default)]
pub struct Control {
    pub state: MicState,
    pub pending: Option<Request>,
    serial: u64,
}
impl Control {
    pub fn request(&self) -> Option<Request> {
        let MicState::Ready { id, generation, muted, .. } = &self.state else { return None };
        self.pending.is_none().then(|| Request { id: id.clone(), generation: *generation, muted: !*muted, serial: self.serial })
    }
    pub fn begin(&mut self, req: &Request) -> bool {
        if self.request().as_ref() != Some(req) {
            return false;
        }
        self.serial += 1;
        self.pending = Some(req.clone());
        true
    }
    pub fn timeout(&mut self) {
        self.pending = None;
        self.state = MicState::Unavailable;
    }
    /// Returns true only for a completed request that was not confirmed.
    pub fn update(&mut self, state: MicState, reply: Option<Request>) -> bool {
        if reply.is_some() && self.pending != reply {
            return false;
        }
        if let Some(req) = &self.pending {
            let same = matches!(&state,MicState::Ready{id,generation,..} if id==&req.id && *generation==req.generation);
            if same && reply.is_none() {
                return false;
            }
            let failed = !same || !matches!(&state,MicState::Ready{muted,..} if *muted==req.muted);
            self.pending = None;
            self.state = state;
            return failed;
        }
        self.state = state;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(id: &str, generation: u64, muted: bool) -> MicState {
        MicState::Ready { id: id.into(), generation, name: "Test".into(), muted }
    }
    #[test]
    fn mic_control_confirm_and_reconnect() {
        let mut m = Control { state: input("a", 1, false), ..Default::default() };
        let r = m.request().unwrap();
        assert!(m.begin(&r));
        assert!(!m.begin(&r));
        let mut writes = vec![];
        for state in [input("a", 1, false), input("b", 2, false), input("a", 3, false), MicState::Unavailable] {
            if r.valid(&state) {
                writes.push(r.muted);
            }
        }
        assert_eq!(writes, [true]);
        m.update(input("b", 2, false), None);
        m.update(input("a", 1, true), Some(r));
        assert!(m.state == input("b", 2, false));
        assert!(m.pending.is_none());
    }
    #[test]
    fn mic_control_timeout() {
        let mut m = Control { state: input("b", 1, true), ..Default::default() };
        let r = m.request().unwrap();
        assert!(m.begin(&r));
        m.timeout();
        assert!(m.request().is_none());
        assert!(m.state == MicState::Unavailable);
    }
}
