//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod effect;
pub mod gfx;
pub mod glass;
pub mod liquid;
pub mod painter;
pub mod parts;
pub mod play;
pub mod thumbs;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Shape};
pub use painter::{Align, Bitmap, Painter, TextStyle};
pub use thumbs::Thumbs;

thread_local! {
    static SUBMISSIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Count completed surface writes on the UI thread. The shell coalesces all
/// writes in one update into one frame. Cached surfaces and timer wakes don't count.
pub fn submissions() -> u64 {
    SUBMISSIONS.get()
}

fn submitted() {
    SUBMISSIONS.set(submissions().wrapping_add(1));
}
