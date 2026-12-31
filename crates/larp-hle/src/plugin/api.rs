//! The layer's plugin interface, version 1: this whole file, which a plugin
//! takes as it is. Plain C data and functions only, so that the two need
//! neither the same compiler nor the same allocator.
//!
//! A plugin is a DLL with two exports:
//! - `lnx_plugin_version` ([`Version`]): the [`VERSION`] it was made for. The
//!   layer asks nothing else of a plugin made for another.
//! - `lnx_plugin_start` ([`Start`]): called once, before the title runs. It
//!   keeps the [`Host`] (which lives as long as the process), fills in the
//!   [`Plugin`] and returns [`STARTED`]; anything else and it is left alone.
//!
//! No panic or exception may leave a function of either side.
//! A change to anything here is another version, with one exception: functions
//! added at the end of [`Host`]. [`Host::size`] tells whether they are there, and
//! a plugin made before them works as it did ([`Host::has_previews`]).

#![allow(dead_code)] // each side uses its own part

pub const VERSION: u32 = 1;
pub const VERSION_EXPORT: &std::ffi::CStr = c"lnx_plugin_version";
pub const START_EXPORT: &std::ffi::CStr = c"lnx_plugin_start";
pub const STARTED: i32 = 0;

pub type Version = unsafe extern "C" fn() -> u32;
pub type Start = unsafe extern "C" fn(host: *const Host, plugin: *mut Plugin) -> i32;

/// UTF-8, not ended by a zero; read during the call only, except in [`Host`].
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Text {
    pub at: *const u8,
    pub len: usize,
}

impl Text {
    pub fn new(text: &str) -> Text {
        Text {
            at: text.as_ptr(),
            len: text.len(),
        }
    }

    /// # Safety
    /// `at` is readable for `len` bytes, or null, for as long as `'a`.
    pub unsafe fn get<'a>(self) -> std::borrow::Cow<'a, str> {
        if self.at.is_null() {
            return "".into();
        }
        // SAFETY: the caller's.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(self.at, self.len) })
    }
}

/// What the layer gives a plugin. Every function can be called on any thread.
#[repr(C)]
pub struct Host {
    /// Of this structure, in bytes.
    pub size: u32,
    /// 1 if [`Plugin::step`] will be called: the layer knows this title's script interpreter.
    pub steps: u32,
    /// The title's mapped image, and its file's BLAKE3 hash in hex.
    pub image: usize,
    pub image_size: usize,
    pub image_hash: Text,
    /// The folder the plugin is in.
    pub folder: Text,
    /// A line in the layer's log: `level` 0 for detail, 1 usual, 2 a warning, 3 an error.
    pub log: extern "C" fn(level: u32, line: Text),
    /// 1: call [`Plugin::step`] from now on. 0, as at the start: do not.
    pub set_active: extern "C" fn(on: u32),
    /// 1: the plugin holds the weather, and the layer's own weather fix lets it.
    pub hold_weather: extern "C" fn(on: u32),
    /// Shows a panel in the middle of the picture, or in place of the one there.
    pub show: extern "C" fn(panel: *const Panel),
    pub hide: extern "C" fn(),
    /// How wide a text is, before scaling.
    pub measure: extern "C" fn(text: Text, face: u32, size: f32, track: f32) -> f32,
    /// Reads the launcher's own picture, if the user has one: its number for
    /// [`Item::picture`], or 0. It can take a moment.
    pub picture: extern "C" fn() -> u32,
    /// Copies the picture's artist's line into `to`; returns its whole length.
    pub picture_credit: extern "C" fn(to: *mut u8, room: usize) -> usize,

    // From here on: only if `size` says so.
    /// Reads a texture out of one of the title's own texture stores: `store`
    /// is the file within the title's folder, `key` the hash its name has
    /// there. Its number for [`Item::picture`], or 0. It can take a moment.
    pub title_picture: extern "C" fn(store: Text, key: u64) -> u32,
    /// Reads the picture file at `path`, the same way.
    pub file_picture: extern "C" fn(path: Text) -> u32,
    /// The picture of this number is not needed again. No more than
    /// [`MOST_PICTURES`] are kept: with that many, no other is read.
    pub drop_picture: extern "C" fn(number: u32),
    /// Shows a panel left of the plugin's panel in the middle, their tops
    /// level, where the picture has room for it. [`Host::hide`] hides both.
    /// It has nothing to click on.
    pub show_beside: extern "C" fn(panel: *const Panel),
    pub hide_beside: extern "C" fn(),

    // Later still ([`Host::has_replace`]).
    /// From now on, whenever the title reads the texture `key` out of `store`
    /// (as for [`Host::title_picture`]), it gets the picture file at `path`
    /// instead, made to fill it. Nothing on the disk is changed. 1 if it will;
    /// 0 for a file that is no picture, or a texture this cannot be done with. What the
    /// title has read already stays as it is: [`Start`] is the time to call it.
    pub replace_picture: extern "C" fn(store: Text, key: u64, path: Text) -> u32,

    // And later ([`Host::has_low`]).
    /// Shows a third panel on the left of the picture, or in place of the one
    /// there: its bottom left corner is `left` and `bottom` away from the
    /// picture's. It is of its own: [`Host::hide`] leaves it, and it is not
    /// seen while a menu is in the middle, the layer's or the plugin's. It has
    /// nothing to click on.
    pub show_low: extern "C" fn(panel: *const Panel, left: f32, bottom: f32),
    pub hide_low: extern "C" fn(),

    // And later ([`Host::draws`]).
    /// The highest [`Item::kind`] this layer draws.
    pub kinds: u32,
    pub reserved: u32,

    // And later ([`Host::has_low_right`]).
    /// Shows a panel on the right of the picture, or in place of the one
    /// there: its bottom right corner is `right` and `bottom` away from the
    /// picture's. It is see-through: the title's picture is as it was
    /// wherever nothing is on it, and [`Item::much`] counts against it. For
    /// the rest it is as [`Host::show_low`]'s, and both can show at once.
    pub show_low_right: extern "C" fn(panel: *const Panel, right: f32, bottom: f32),
    pub hide_low_right: extern "C" fn(),
}

pub const MOST_PICTURES: usize = 64;

impl Host {
    /// Whether [`Host::title_picture`] and what follows it are there. Look
    /// through a pointer: a reference to a shorter one is not allowed.
    ///
    /// # Safety
    /// `host` is what [`Start`] was given.
    pub unsafe fn has_previews(host: *const Host) -> bool {
        // SAFETY: the caller's.
        unsafe { Host::reaches(host, std::mem::offset_of!(Host, replace_picture)) }
    }

    /// Whether [`Host::replace_picture`] is there.
    ///
    /// # Safety
    /// As [`Host::has_previews`].
    pub unsafe fn has_replace(host: *const Host) -> bool {
        // SAFETY: the caller's.
        unsafe { Host::reaches(host, std::mem::offset_of!(Host, show_low)) }
    }

    /// Whether [`Host::show_low`] and [`Host::hide_low`] are there.
    ///
    /// # Safety
    /// As [`Host::has_previews`].
    pub unsafe fn has_low(host: *const Host) -> bool {
        // SAFETY: the caller's.
        unsafe { Host::reaches(host, std::mem::offset_of!(Host, kinds)) }
    }

    /// Whether items of this kind are drawn. A layer from before
    /// [`Host::kinds`] is not asked about more than [`TEXT`].
    ///
    /// # Safety
    /// As [`Host::has_previews`].
    pub unsafe fn draws(host: *const Host, kind: u32) -> bool {
        // SAFETY: the caller's; the field is only read where it is.
        unsafe {
            kind <= TEXT
                || Host::reaches(host, std::mem::offset_of!(Host, show_low_right))
                    && kind <= (*host).kinds
        }
    }

    /// Whether [`Host::show_low_right`] and [`Host::hide_low_right`] are there,
    /// and with them [`SHAPE`], [`SOFT`], [`SHADOW`] and [`DIAL`].
    ///
    /// # Safety
    /// As [`Host::has_previews`].
    pub unsafe fn has_low_right(host: *const Host) -> bool {
        // SAFETY: the caller's.
        unsafe { Host::reaches(host, std::mem::size_of::<Host>()) }
    }

    /// # Safety
    /// As [`Host::has_previews`].
    unsafe fn reaches(host: *const Host, size: usize) -> bool {
        // SAFETY: the first field, which is always there.
        unsafe { (*host.cast::<u32>()) as usize >= size }
    }
}

/// What a plugin gives the layer.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Plugin {
    /// The virtual key that opens its menu, F1 to F24, which the title is
    /// then not given; 0 for none.
    pub key: u32,
    pub reserved: u32,
    /// On a thread of the title's, right before it runs one of its scripts:
    /// where its script functions may be called. Very often: it must look at
    /// the time itself. It can be entered again from within a title call.
    pub step: Option<extern "C" fn()>,
    /// At each poll of the input, about 120 times a second, on one thread.
    /// Returns 1 to keep the input from the title.
    pub input: Option<extern "C" fn(input: *const Input) -> u32>,
}

/// A poll of the input.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Input {
    /// The menu actions held, on the keyboard or a pad ([`UP`] and the others).
    pub held: u32,
    /// [`KEY`], [`ANYTHING`], [`OTHER_MENU`], [`GIVE_WAY`].
    pub flags: u32,
    /// The number ([`Hot::number`]) of what was just clicked on in the plugin's panel, or 0.
    pub clicked: u32,
}

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;

/// The plugin's key is held.
pub const KEY: u32 = 1;
/// A key or button of any kind is held.
pub const ANYTHING: u32 = 2;
/// The layer's own menu shows: the plugin's must not open.
pub const OTHER_MENU: u32 = 4;
/// The layer's own menu opens now: the plugin's closes, without [`Host::hide`].
pub const GIVE_WAY: u32 = 8;

/// A panel: lengths are before scaling; there are 1080 to the picture's height.
#[repr(C)]
pub struct Panel {
    pub width: f32,
    pub height: f32,
    pub items: *const Item,
    pub items_len: usize,
    /// The first so many items seldom change, and are kept drawn.
    pub ground: usize,
    pub hot: *const Hot,
    pub hot_len: usize,
}

/// A part of a panel that can be clicked: left, top, right, bottom, and its number, not 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hot {
    pub at: [f32; 4],
    pub number: u32,
}

/// Something on a panel, later over earlier; `kind` says which fields count.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Item {
    /// [`SLAB`] and the others; one the layer does not know is left out.
    pub kind: u32,
    /// Slab, picture, round, lens, soft: left, top, right, bottom. Cut: from
    /// x, y to x, y. Text: x, and y the middle of its capitals. Shadow: how far
    /// right and down it falls.
    pub at: [f32; 4],
    /// Slab: how far right of `at` its top's left and right ends are.
    pub lean: [f32; 2],
    /// Slab: the colours at its left and right. The others: the first. A
    /// colour of the layer's set ([`WHITE`] and the others), or 0x01RRGGBB.
    pub ink: [u32; 2],
    /// Slab: how much of each is laid on, 0 to 1. Round, lens, shape, soft,
    /// shadow: the first.
    pub much: [f32; 2],
    /// Cut: its thickness. Text: its size. Picture: what part of its height,
    /// from the top, is in the middle where not all fits. Round: the radius of
    /// its corners. Soft, shadow: how soft, a Gaussian's deviation.
    pub size: f32,
    /// Text: more room between the letters. A picture that fills its box: the
    /// radius of its corners (a layer without [`ROUND`] leaves them square).
    pub track: f32,
    /// Text: what it says. Shape: not a text but its corners, an x and a y in
    /// `f32` for each, [`MOST_CORNERS`] at the most; `len` is in bytes too.
    pub text: Text,
    /// Text: [`NAME`] and the others.
    pub face: u32,
    /// Text: 0 begins at x, 1 ends there, 2 has its middle there. Round: 0 is
    /// a box, 1 a triangle that points right, 2 one that points left.
    pub align: u32,
    pub picture: u32,
    /// Picture: [`FILL`] or [`WHOLE`].
    pub fit: u32,
}

/// A shape with a level top and bottom.
pub const SLAB: u32 = 1;
/// A line thickest in its middle, its ends points.
pub const CUT: u32 = 2;
/// A picture in a box, its shape kept.
pub const PICTURE: u32 = 3;
pub const TEXT: u32 = 4;
/// Nothing to draw: asks that the title's picture shows through the panel as
/// through glass with round corners. Only for [`Host::show_low`]'s. A layer from
/// before it leaves it out and draws the panel plain.
pub const GLASS: u32 = 5;
/// A box or a triangle with round corners, of one colour.
pub const ROUND: u32 = 6;
/// A round piece of thicker glass on a panel of [`GLASS`], two at the most: it
/// fills the box as far as a circle does. On a plain panel it is a disc of its colour.
pub const LENS: u32 = 7;
/// What is inside its corners, the last joined to the first. Its sides do not cross.
pub const SHAPE: u32 = 8;
/// The circle in the middle of a box, blurred.
pub const SOFT: u32 = 9;
/// All that comes after it throws a soft shadow on what came before. Only on
/// [`Host::show_low_right`]'s, and once.
pub const SHADOW: u32 = 10;

pub const MOST_CORNERS: usize = 512;

/// It fills the box, and what does not fit is cut.
pub const FILL: u32 = 0;
/// All of it is in the box, in the middle.
pub const WHOLE: u32 = 1;

pub const NAME: u32 = 0;
pub const STRONG: u32 = 1;
pub const BODY: u32 = 2;
pub const KANJI: u32 = 3;
/// Plain and even, as on road signs and dials. An older layer takes [`BODY`].
pub const DIAL: u32 = 4;

/// The background so many steps lighter: `SHADE + n`, n up to 255.
pub const SHADE: u32 = 0;
pub const ACCENT: u32 = 0x100;
/// Text on [`ACCENT`].
pub const ON_ACCENT: u32 = 0x101;
pub const WHITE: u32 = 0x102;
pub const SILVER: u32 = 0x103;
pub const DIM: u32 = 0x104;
pub const MUTED: u32 = 0x105;
pub const GOOD: u32 = 0x106;
pub const WAIT: u32 = 0x107;
pub const BAD: u32 = 0x108;
pub const RGB: u32 = 0x0100_0000;

// The layout both sides rely on.
const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<Text>() == 16 && size_of::<Hot>() == 20 && size_of::<Input>() == 12);
    assert!(size_of::<Plugin>() == 24 && offset_of!(Plugin, step) == 8);
    assert!(size_of::<Host>() == 208 && offset_of!(Host, log) == 56);
    assert!(offset_of!(Host, title_picture) == 120 && offset_of!(Host, kinds) == 184);
    assert!(offset_of!(Host, show_low_right) == 192);
    assert!(offset_of!(Host, replace_picture) == 160 && offset_of!(Host, show_low) == 168);
    assert!(size_of::<Panel>() == 48 && offset_of!(Panel, items) == 8);
    assert!(
        size_of::<Item>() == 88 && offset_of!(Item, text) == 56 && offset_of!(Item, picture) == 80
    );
};
