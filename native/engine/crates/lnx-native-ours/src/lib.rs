//! LNX-xsp: the panels of its own engine over this one's picture. The drawing is that engine's own source ([`overlay`]); what is said on a panel is
//! this engine's. Nothing here has a thread or a window: `lnx-native-pc` asks for a picture when something has changed.
pub mod overlay;

pub use larp_game::settings as named;
pub use overlay::{drawn, drawn_clear};
pub use overlay::sheet::{Figures, GRAPH, local_hitches};

/// `LNX_NATIVE_<name>=0`: one of our panels is not there, and this engine's own is, as it was.
pub fn on(name: &str) -> bool {
    !std::env::var(format!("LNX_NATIVE_{name}")).is_ok_and(|v| v.trim() == "0")
}

/// A panel drawn.
pub struct Drawn {
    pub size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub texels: Vec<u32>,
}

/// What F9 shows: the whole panel,
pub fn figures(of: &Figures) -> overlay::Panel {
    overlay::sheet::whole(of)
}

/// or the rates alone, the game's and with the generated pictures.
pub fn rates(rate: Option<f32>, shown: Option<Option<f64>>) -> overlay::Panel {
    overlay::sheet::compact(rate, shown)
}
