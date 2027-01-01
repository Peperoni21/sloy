//! Appearance changes are independent of display layout, capture and accessibility preferences.
use crate::config::{Glass, LiquidPreset, Look, MotionSpeed, MotionStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearancePreset {
    Original,
    Crystal,
    Frost,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    glass: Glass,
    optics: LiquidPreset,
    levels: [f32; 5],
    style: MotionStyle,
    speed: MotionSpeed,
}

impl From<&Look> for Appearance {
    fn from(l: &Look) -> Self {
        Self { glass: l.glass, optics: l.liquid_preset, levels: [l.tint, l.refraction, l.blur, l.fringe, l.stretch], style: l.style, speed: l.speed }
    }
}
impl Appearance {
    pub fn restore(self, l: &mut Look) {
        l.glass = self.glass;
        l.liquid_preset = self.optics;
        [l.tint, l.refraction, l.blur, l.fringe, l.stretch] = self.levels;
        l.style = self.style;
        l.speed = self.speed;
    }
}

impl Look {
    pub fn tint_fraction(&self) -> f32 {
        ((self.tint - 0.30) / 0.65).clamp(0., 1.)
    }
}

impl AppearancePreset {
    pub const ALL: [Self; 4] = [Self::Original, Self::Crystal, Self::Frost, Self::Focus];
    fn fields(self) -> Appearance {
        use LiquidPreset::{Layers, Smooth};
        use MotionSpeed::{Normal, Relaxed, Snappy};
        use MotionStyle::{Calm, Springy};
        let (optics, levels, style, speed) = match self {
            Self::Original => (Layers, [0.62, 0.65, 1., 1., 1.], Springy, Normal),
            Self::Crystal => (Smooth, [0.43, 0.82, 0.80, 0.75, 1.15], Springy, Snappy),
            Self::Frost => (Smooth, [0.76, 0.34, 1.65, 0.25, 0.65], Calm, Relaxed),
            Self::Focus => (Layers, [0.85, 0.15, 1.20, 0., 0.], Calm, Normal),
        };
        Appearance { glass: Glass::Liquid, optics, levels, style, speed }
    }

    pub fn apply_to(self, l: &mut Look) {
        self.fields().restore(l)
    }

    pub fn active(l: &Look) -> Option<Self> {
        let a = Appearance::from(l);
        Self::ALL.into_iter().find(|p| {
            let b = p.fields();
            a.glass == b.glass && a.optics == b.optics && a.style == b.style && a.speed == b.speed && a.levels.into_iter().zip(b.levels).all(|(x, y)| (x - y).abs() < 0.0001)
        })
    }
}

#[derive(Default)]
pub struct AppearanceEdit {
    pub draft: Option<AppearancePreset>,
    pub undo: Option<Appearance>,
}
impl AppearanceEdit {
    pub fn preview(&self, l: &Look) -> Look {
        let mut shown = l.clone();
        if let Some(p) = self.draft {
            p.apply_to(&mut shown);
        }
        shown
    }
    pub fn cancel(&mut self) {
        self.draft = None;
    }
    pub fn apply(&mut self, l: &Look) -> Option<Appearance> {
        let next = self.draft.take()?.fields();
        let was = Appearance::from(l);
        if next == was {
            return None;
        }
        self.undo = Some(was);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::*;
    #[test]
    fn v13_preset_fields() {
        let mut cfg = Config::default();
        cfg.look.refract_windows = true;
        cfg.look.ultra_glass = true;
        cfg.look.rtx_glass = true;
        cfg.look.animations = false;
        cfg.look.font = "Example".into();
        cfg.general.resource_mode = ResourceMode::SuperPerformance;
        let mut expected = cfg.clone();
        let table = [
            (LiquidPreset::Layers, [0.62, 0.65, 1., 1., 1.], MotionStyle::Springy, MotionSpeed::Normal),
            (LiquidPreset::Smooth, [0.43, 0.82, 0.80, 0.75, 1.15], MotionStyle::Springy, MotionSpeed::Snappy),
            (LiquidPreset::Smooth, [0.76, 0.34, 1.65, 0.25, 0.65], MotionStyle::Calm, MotionSpeed::Relaxed),
            (LiquidPreset::Layers, [0.85, 0.15, 1.20, 0., 0.], MotionStyle::Calm, MotionSpeed::Normal),
        ];
        for (preset, (optics, [tint, refraction, blur, fringe, stretch], style, speed)) in AppearancePreset::ALL.into_iter().zip(table) {
            expected.look = Look { glass: Glass::Liquid, liquid_preset: optics, tint, refraction, blur, fringe, stretch, style, speed, ..expected.look };
            preset.apply_to(&mut cfg.look);
            assert_eq!(cfg, expected);
            preset.apply_to(&mut cfg.look);
            cfg.repair();
            assert_eq!(cfg, expected);
            assert_eq!(AppearancePreset::active(&cfg.look), Some(preset));
            assert!((0.3 + 0.65 * cfg.look.tint_fraction() - tint).abs() < 0.0001);
            cfg.look.tint += 0.01;
            assert_eq!(AppearancePreset::active(&cfg.look), None);
        }
    }
}
