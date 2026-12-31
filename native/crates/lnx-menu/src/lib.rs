//! Mandy: what the settings menu (F1), the panel with the figures (F3) and the words over the picture are painted with,
//! on the CPU, and the texts of their own.
//!
//! - [`settings`]: the settings menu; [`hud`]: what F3 shows; [`style`]: what both are painted with; [`mark`]: the logo.
//! - [`font`], `gdi`, [`embedded`], [`woff2`]: glyphs from the system's fonts, or from a face that comes with the program.
//! - [`i18n`]: the language, and the texts that are in no catalogue of the host's.
//! - [`input`], `poll`: the names of the function keys, and which keys are held.
//! - [`shown`]: how large the picture is on the screen.
//! - [`png`]: an encoder for the previews.
//!
//! Nothing here reaches other players or anything online.

// Built from another checkout into the same target folder, it is built again (`.cargo/config.toml`).
const _: Option<&str> = option_env!("MANDY_SOURCE_TREE");

pub mod embedded;
pub mod font;
#[cfg(windows)]
pub mod gdi;
pub mod hud;
pub mod i18n;
mod i18n_table;
mod mark;
pub mod input;
pub mod png;
#[cfg(windows)]
pub mod poll;
pub mod settings;
pub mod shown;
pub mod style;
mod woff2;
