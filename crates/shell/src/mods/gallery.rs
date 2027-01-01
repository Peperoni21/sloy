//! Offline catalogue. No profile, filesystem reads, WebView or guest runtime.
use smooth_core::i18n::tr;
use smooth_core::mods::Manifest;
use std::sync::OnceLock;
pub struct Offer {
    pub spec: Manifest,
    pub digest: String,
    pub files: &'static [(&'static str, &'static str)],
}
impl Offer {
    fn new(id: &str, files: &'static [(&'static str, &'static str)]) -> Self {
        let spec = Manifest::parse(files[0].1, id).expect("embedded API 1 manifest");
        let digest = super::package::fingerprint(files[0].1, files[1].1, files.get(2).map_or("", |x| x.1), &[]);
        Self { spec, digest, files }
    }
    pub fn name(&self) -> &'static str {
        match self.spec.id.as_str() {
            "window-tools" => tr("Window tools"),
            "counter" => tr("Counter"),
            _ => tr("Stopwatch"),
        }
    }
    pub fn description(&self) -> &'static str {
        match self.spec.id.as_str() {
            "window-tools" => tr("Place the active window on the left, right or in the centre."),
            "counter" => tr("Count in steps of one or two."),
            _ => tr("Time laps on the bar. Disabling the mod or exiting Layers resets it."),
        }
    }
}
pub fn offers() -> &'static [Offer] {
    static OFFERS: OnceLock<[Offer; 3]> = OnceLock::new();
    macro_rules! offer { ($id:literal,$($file:literal),*)=>{Offer::new($id,&[$(($file,include_str!(concat!("../../../../examples/mods/",$id,"/",$file)))),*])}; }
    OFFERS.get_or_init(|| [offer!("window-tools", "mod.toml", "main.js"), offer!("stopwatch", "mod.toml", "main.js"), offer!("counter", "mod.toml", "main.js", "index.html")])
}
pub fn find(id: &str) -> Option<&'static Offer> {
    offers().iter().find(|o| o.spec.id == id)
}
