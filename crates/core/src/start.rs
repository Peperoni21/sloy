//! Start groups are metadata over a backwards-compatible, ordered list of app IDs.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartFolder {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartTile {
    App(String),
    Folder(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Pin(String, bool),
    Create(String, String, String),
    Add(String, String),
    Rename(String, String),
    Out(String),
    Ungroup(String),
    Step(StartTile, isize),
    Place(StartTile, StartTile, bool),
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Board {
    pub pins: Vec<String>,
    pub folders: Vec<StartFolder>,
}

fn name(s: &str) -> String {
    s.trim().chars().take(40).collect::<String>().trim_end().to_owned()
}
pub fn tiles(pins: &[String], folders: &[StartFolder]) -> Vec<StartTile> {
    let board = Board::new(pins, folders);
    board.top()
}
impl Board {
    pub fn new(pins: &[String], folders: &[StartFolder]) -> Self {
        let mut unique = HashSet::new();
        let mut pins: Vec<_> = pins.iter().filter(|id| !id.trim().is_empty() && unique.insert(id.as_str())).cloned().collect();
        let mut taken = HashSet::new();
        let mut ids = HashSet::new();
        let mut valid = vec![];
        for f in folders {
            let mut seen = HashSet::new();
            let members: Vec<_> = f.members.iter().filter(|m| unique.contains(m.as_str()) && !taken.contains(m.as_str()) && seen.insert(m.as_str())).cloned().collect();
            let label = name(&f.name);
            if members.len() < 2 || label.is_empty() || f.id.trim().is_empty() || !ids.insert(&f.id) {
                continue;
            }
            taken.extend(seen);
            // Collapse all members at the first member's position, preserving unrelated pins.
            let i = pins.iter().take_while(|x| **x != members[0]).filter(|x| !members.contains(x)).count();
            pins.retain(|p| !members.contains(p));
            pins.splice(i..i, members.clone());
            valid.push(StartFolder { id: f.id.clone(), name: label, members });
        }
        Self { pins, folders: valid }
    }
    fn top(&self) -> Vec<StartTile> {
        self.pins
            .iter()
            .filter_map(|p| match self.folders.iter().find(|f| f.members.contains(p)) {
                Some(f) => (f.members.first() == Some(p)).then(|| StartTile::Folder(f.id.clone())),
                None => Some(StartTile::App(p.clone())),
            })
            .collect()
    }
    pub fn remap(&mut self, resolve: impl Fn(&[String]) -> Vec<String>) {
        for f in &mut self.folders {
            f.members = resolve(&f.members);
        }
        *self = Self::new(&resolve(&self.pins), &self.folders);
    }
    pub fn apply(&mut self, edit: Edit) -> bool {
        let mut draft = self.clone();
        if draft.change(edit).is_none() {
            return false;
        }
        draft = Self::new(&draft.pins, &draft.folders);
        if *self == draft {
            return false;
        }
        *self = draft;
        true
    }
    fn change(&mut self, edit: Edit) -> Option<()> {
        use Edit::*;
        use StartTile::*;
        match edit {
            Pin(id, true) => self.pins.push(id),
            Pin(id, false) => self.pins.retain(|p| *p != id),
            Create(src, dest, label) => {
                let top = self.top();
                let label = name(&label);
                if label.is_empty() || src == dest || !top.contains(&App(src.clone())) || !top.contains(&App(dest.clone())) {
                    return None;
                }
                let id = (1..).map(|i| format!("folder-{i}")).find(|id| !self.folders.iter().any(|f| f.id == *id))?;
                self.folders.push(StartFolder { id, name: label, members: vec![dest, src] });
            }
            Add(src, dest) => {
                if !self.pins.contains(&src) {
                    return None;
                }
                for f in &mut self.folders {
                    f.members.retain(|p| *p != src);
                }
                self.folders.iter_mut().find(|f| f.id == dest)?.members.push(src);
            }
            Rename(id, label) => {
                let label = name(&label);
                if label.is_empty() {
                    return None;
                }
                self.folders.iter_mut().find(|f| f.id == id)?.name = label;
            }
            Out(id) => {
                let f = self.folders.iter_mut().find(|f| f.members.contains(&id))?;
                f.members.retain(|p| *p != id);
                self.pins.retain(|p| *p != id);
                let last = f.members.last()?;
                let i = self.pins.iter().position(|p| p == last)?;
                self.pins.insert(i + 1, id);
            }
            Ungroup(id) => self.folders.retain(|f| f.id != id),
            Step(src, by) => {
                let list =
                    if let App(id) = &src { self.folders.iter().find(|f| f.members.contains(id)).map(|f| f.members.iter().cloned().map(App).collect()) } else { None }.unwrap_or_else(|| self.top());
                let index = list.iter().position(|x| *x == src)?.checked_add_signed(by)?;
                return self.change(Place(src, list.get(index)?.clone(), by > 0));
            }
            Place(src, dest, after) => {
                if let (App(a), App(b)) = (&src, &dest) {
                    if let Some(f) = self.folders.iter_mut().find(|f| f.members.contains(a)) {
                        f.members.retain(|x| x != a);
                        let at = f.members.iter().position(|x| x == b)? + usize::from(after);
                        f.members.insert(at, a.clone());
                        return Some(());
                    }
                }
                let mut top = self.top();
                let i = top.iter().position(|x| *x == src)?;
                top.remove(i);
                let at = top.iter().position(|x| *x == dest)? + usize::from(after);
                top.insert(at, src);
                self.pins.clear();
                for tile in top {
                    match tile {
                        App(id) => self.pins.push(id),
                        Folder(id) => self.pins.extend(self.folders.iter().find(|f| f.id == id)?.members.iter().cloned()),
                    }
                }
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_folder_edit_and_ungroup() {
        use Edit::*;
        let mut b = Board::new(&["A", "B", "C", "D"].map(String::from), &[]);
        let initial = b.clone();
        let create = |name: &str| Create("C".into(), "A".into(), name.into());
        assert!(!b.apply(create("   ")));
        assert_eq!(b, initial);
        assert!(b.apply(create(" Работа ")));
        let id = b.folders[0].id.clone();
        assert_eq!(b.pins, ["A", "C", "B", "D"]);
        assert_eq!(tiles(&b.pins, &b.folders), [StartTile::Folder(id.clone()), StartTile::App("B".into()), StartTile::App("D".into())]);
        let mut other = b.clone();
        assert!(other.apply(Out("C".into())));
        assert!(other.folders.is_empty());
        assert_eq!(other.pins, ["A", "C", "B", "D"]);
        assert!(b.apply(Add("D".into(), id.clone())));
        assert!(b.apply(Step(StartTile::App("D".into()), -1)));
        assert!(b.apply(Ungroup(id)));
        assert_eq!(b.pins, ["A", "D", "C", "B"]);
    }
    #[test]
    fn start_folder_missing_links_unpin_and_mend() {
        use Edit::*;
        let mut b = Board::new(&["A", "B", "C"].map(String::from), &[]);
        assert!(b.apply(Create("C".into(), "A".into(), "Work".into())));
        let mut old = b.clone();
        old.remap(|v| v.iter().map(|p| if p == "C" { "new".into() } else { p.clone() }).collect());
        assert_eq!(old.folders[0].members, ["A", "new"]);
        assert!(b.apply(Pin("A".into(), false)));
        assert!(b.apply(Pin("A".into(), true)));
        assert_eq!(b.pins, ["C", "B", "A"]);
        assert!(b.folders.is_empty());
    }
}
