//! The launcher's logic, apart from its window (`main.rs`).

pub mod blood;
pub mod disk;
pub mod cache;
pub mod card;
pub mod check;
pub mod crash;
pub mod docs;
pub mod install;
pub mod keys;
pub mod log;
pub mod model;
pub mod mods;
pub mod nvidia;
pub mod pads;
pub mod pcinfo;
pub mod photos;
pub mod play;
pub mod presets;
pub mod report;
pub mod saves;
pub mod share;
// The same parser the game's log uses (it has its own tests there too).
#[path = "../../../crates/larp-core/src/sticks.rs"]
pub mod sticks;
pub mod store;
pub mod ultrawide;
pub mod update;
pub mod warn;
pub mod win;
