// GIMZZY - modified build, 2026-12-05
//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

pub mod file;
pub mod groups;

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field { at: usize, kind: Kind },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex`): 0 off, 1 on,
    /// 2 on with boost.
    Reflex,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR.
    Upscaler,
    /// The upscaled picture's sharpening (`larp_gpu::sharpen`): 0 off
    /// to 1.
    Sharpening,
    /// The title's first-person view.
    FirstPerson,
    /// The camera's vertical field of view, times this (`larp_hle::fov`): 0.1 to 3.
    Fov,
    /// Live exposure brightness offset in EV (`larp_gpu::planes`): -2.0 to +2.0.
    Exposure,
    HdrPaperWhite,
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 3.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// GIMZZY: the title's ray-traced shadows and lighting: 0 off, 1 reduced (shadows off), 2 full.
    RayTracing,
    /// GIMZZY: every quality setting of the title at its highest: 0 default, 1 ultra.
    Graphics,
    /// GIMZZY: borderless fullscreen window.
    Fullscreen,
    /// GIMZZY: DLSS multi frame generation unlock on RTX 40.
    MfgUnlock,
    /// GIMZZY: load bin/mfg/MFGUnlocker.dll.
    MfgUnlocker,
    /// GIMZZY: lone bright or dark pixels cleaned from the picture (`larp_gpu::planes`): 0 off, 1 on.
    Speckle,
    /// The panels' background (0) or language (1).
    Theme(u8),
    /// Most megabytes of old textures kept on the card (0: no cap).
    TextureCache,
    /// GIMZZY: release unused system memory sooner: 0 auto, 1 off, 2 on.
    MemorySaver,
    /// GIMZZY: keyboard key caps in place of the gamepad button pictures (0 off, 1 on).
    KeyIcons,
    /// GIMZZY: the driving camera's re-centring: 0 title's own, 1 auto, 2 off.
    VehicleCamera,
    /// GIMZZY: a `LARP_*` switch set for this run from the file (read at start): the variable, and
    /// what each choice (by its number) sets it to.
    Switch(&'static str, &'static [&'static str], &'static str),
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize { width_at: usize, height_at: usize },
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("DLSS where the card has it, else FSR"),
            Target::UpscalerScale => Some("performance"),
            Target::Sharpening => Some("off"),
            Target::Exposure => Some("0.0 EV"),
            Target::HdrPaperWhite => Some("Windows SDR white"),
            Target::Reflex => Some("off; on with frame generation"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("DLSS where the card has it, else FSR"),
            Target::RayTracing => Some("full"),
            Target::Graphics => Some("default"),
            Target::Fullscreen => Some("off"),
            Target::MfgUnlock => Some("off"),
            Target::MfgUnlocker => Some("on where bin/mfg/MFGUnlocker.dll is there"),
            Target::MemorySaver => Some("on"),
            Target::Speckle => Some("on"),
            Target::TextureCache => Some("no cap"),
            Target::Theme(0) => Some("dark"),
            Target::Theme(_) => Some("english"),
            Target::FirstPerson => Some("off"),
            Target::Fov => Some("100%"),
            Target::KeyIcons => Some("keyboard"),
            Target::Switch(_, _, shown) => Some(shown),
            Target::VehicleCamera => Some("auto"),
            Target::TextureDetail => Some("full"),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => true,
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::Exposure
            | Target::HdrPaperWhite
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::RayTracing
            | Target::Graphics
            | Target::Fullscreen
            | Target::MfgUnlock
            | Target::MfgUnlocker
            | Target::MemorySaver
            | Target::Speckle
            | Target::Theme(_)
            | Target::TextureCache
            | Target::FirstPerson
            | Target::Fov
            | Target::KeyIcons
            | Target::VehicleCamera
            | Target::Switch(..)
            | Target::TextureDetail => false,
        }
    }
}

/// Every whole percent from 10 to 300 ([`Target::Fov`]).
/// 10 % to 100 %, for FPS mode's own amounts: over 40 choices, so a slider.
const PERCENT_VALUES: &[&str] = &[
    "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "70", "71", "72", "73", "74", "75", "76", "77", "78", "79", "80", "81", "82", "83", "84", "85", "86", "87", "88", "89", "90", "91", "92", "93", "94", "95", "96", "97", "98", "99", "100",
];
const PERCENT_NAMES: [&str; 91] = [
    "10%", "11%", "12%", "13%", "14%", "15%", "16%", "17%", "18%", "19%", "20%", "21%", "22%", "23%", "24%", "25%", "26%", "27%", "28%", "29%", "30%", "31%", "32%", "33%", "34%", "35%", "36%", "37%", "38%", "39%", "40%", "41%", "42%", "43%", "44%", "45%", "46%", "47%", "48%", "49%", "50%", "51%", "52%", "53%", "54%", "55%", "56%", "57%", "58%", "59%", "60%", "61%", "62%", "63%", "64%", "65%", "66%", "67%", "68%", "69%", "70%", "71%", "72%", "73%", "74%", "75%", "76%", "77%", "78%", "79%", "80%", "81%", "82%", "83%", "84%", "85%", "86%", "87%", "88%", "89%", "90%", "91%", "92%", "93%", "94%", "95%", "96%", "97%", "98%", "99%", "100%",
];
/// The choices from `10 + from` %, each worth its place in [`PERCENT_VALUES`] from there.
const fn percents<const N: usize>(from: usize) -> [Choice; N] {
    let mut all = [c("", 0.0); N];
    let mut i = 0;
    while i < N {
        all[i] = c(PERCENT_NAMES[from + i], i as f64);
        i += 1;
    }
    all
}
const PERCENT_CHOICES: &[Choice] = &percents::<91>(0);
/// From 50 %: nearer than that, the title's objects appear in front of the player.
const DISTANCE_CHOICES: &[Choice] = &percents::<51>(40);

const FOV_CHOICES: &[Choice] = &[
    c("10%", 10.0 / 100.0), c("11%", 11.0 / 100.0), c("12%", 12.0 / 100.0), c("13%", 13.0 / 100.0), c("14%", 14.0 / 100.0), c("15%", 15.0 / 100.0),
    c("16%", 16.0 / 100.0), c("17%", 17.0 / 100.0), c("18%", 18.0 / 100.0), c("19%", 19.0 / 100.0), c("20%", 20.0 / 100.0), c("21%", 21.0 / 100.0),
    c("22%", 22.0 / 100.0), c("23%", 23.0 / 100.0), c("24%", 24.0 / 100.0), c("25%", 25.0 / 100.0), c("26%", 26.0 / 100.0), c("27%", 27.0 / 100.0),
    c("28%", 28.0 / 100.0), c("29%", 29.0 / 100.0), c("30%", 30.0 / 100.0), c("31%", 31.0 / 100.0), c("32%", 32.0 / 100.0), c("33%", 33.0 / 100.0),
    c("34%", 34.0 / 100.0), c("35%", 35.0 / 100.0), c("36%", 36.0 / 100.0), c("37%", 37.0 / 100.0), c("38%", 38.0 / 100.0), c("39%", 39.0 / 100.0),
    c("40%", 40.0 / 100.0), c("41%", 41.0 / 100.0), c("42%", 42.0 / 100.0), c("43%", 43.0 / 100.0), c("44%", 44.0 / 100.0), c("45%", 45.0 / 100.0),
    c("46%", 46.0 / 100.0), c("47%", 47.0 / 100.0), c("48%", 48.0 / 100.0), c("49%", 49.0 / 100.0), c("50%", 50.0 / 100.0), c("51%", 51.0 / 100.0),
    c("52%", 52.0 / 100.0), c("53%", 53.0 / 100.0), c("54%", 54.0 / 100.0), c("55%", 55.0 / 100.0), c("56%", 56.0 / 100.0), c("57%", 57.0 / 100.0),
    c("58%", 58.0 / 100.0), c("59%", 59.0 / 100.0), c("60%", 60.0 / 100.0), c("61%", 61.0 / 100.0), c("62%", 62.0 / 100.0), c("63%", 63.0 / 100.0),
    c("64%", 64.0 / 100.0), c("65%", 65.0 / 100.0), c("66%", 66.0 / 100.0), c("67%", 67.0 / 100.0), c("68%", 68.0 / 100.0), c("69%", 69.0 / 100.0),
    c("70%", 70.0 / 100.0), c("71%", 71.0 / 100.0), c("72%", 72.0 / 100.0), c("73%", 73.0 / 100.0), c("74%", 74.0 / 100.0), c("75%", 75.0 / 100.0),
    c("76%", 76.0 / 100.0), c("77%", 77.0 / 100.0), c("78%", 78.0 / 100.0), c("79%", 79.0 / 100.0), c("80%", 80.0 / 100.0), c("81%", 81.0 / 100.0),
    c("82%", 82.0 / 100.0), c("83%", 83.0 / 100.0), c("84%", 84.0 / 100.0), c("85%", 85.0 / 100.0), c("86%", 86.0 / 100.0), c("87%", 87.0 / 100.0),
    c("88%", 88.0 / 100.0), c("89%", 89.0 / 100.0), c("90%", 90.0 / 100.0), c("91%", 91.0 / 100.0), c("92%", 92.0 / 100.0), c("93%", 93.0 / 100.0),
    c("94%", 94.0 / 100.0), c("95%", 95.0 / 100.0), c("96%", 96.0 / 100.0), c("97%", 97.0 / 100.0), c("98%", 98.0 / 100.0), c("99%", 99.0 / 100.0),
    c("100%", 100.0 / 100.0), c("101%", 101.0 / 100.0), c("102%", 102.0 / 100.0), c("103%", 103.0 / 100.0), c("104%", 104.0 / 100.0), c("105%", 105.0 / 100.0),
    c("106%", 106.0 / 100.0), c("107%", 107.0 / 100.0), c("108%", 108.0 / 100.0), c("109%", 109.0 / 100.0), c("110%", 110.0 / 100.0), c("111%", 111.0 / 100.0),
    c("112%", 112.0 / 100.0), c("113%", 113.0 / 100.0), c("114%", 114.0 / 100.0), c("115%", 115.0 / 100.0), c("116%", 116.0 / 100.0), c("117%", 117.0 / 100.0),
    c("118%", 118.0 / 100.0), c("119%", 119.0 / 100.0), c("120%", 120.0 / 100.0), c("121%", 121.0 / 100.0), c("122%", 122.0 / 100.0), c("123%", 123.0 / 100.0),
    c("124%", 124.0 / 100.0), c("125%", 125.0 / 100.0), c("126%", 126.0 / 100.0), c("127%", 127.0 / 100.0), c("128%", 128.0 / 100.0), c("129%", 129.0 / 100.0),
    c("130%", 130.0 / 100.0), c("131%", 131.0 / 100.0), c("132%", 132.0 / 100.0), c("133%", 133.0 / 100.0), c("134%", 134.0 / 100.0), c("135%", 135.0 / 100.0),
    c("136%", 136.0 / 100.0), c("137%", 137.0 / 100.0), c("138%", 138.0 / 100.0), c("139%", 139.0 / 100.0), c("140%", 140.0 / 100.0), c("141%", 141.0 / 100.0),
    c("142%", 142.0 / 100.0), c("143%", 143.0 / 100.0), c("144%", 144.0 / 100.0), c("145%", 145.0 / 100.0), c("146%", 146.0 / 100.0), c("147%", 147.0 / 100.0),
    c("148%", 148.0 / 100.0), c("149%", 149.0 / 100.0), c("150%", 150.0 / 100.0), c("151%", 151.0 / 100.0), c("152%", 152.0 / 100.0), c("153%", 153.0 / 100.0),
    c("154%", 154.0 / 100.0), c("155%", 155.0 / 100.0), c("156%", 156.0 / 100.0), c("157%", 157.0 / 100.0), c("158%", 158.0 / 100.0), c("159%", 159.0 / 100.0),
    c("160%", 160.0 / 100.0), c("161%", 161.0 / 100.0), c("162%", 162.0 / 100.0), c("163%", 163.0 / 100.0), c("164%", 164.0 / 100.0), c("165%", 165.0 / 100.0),
    c("166%", 166.0 / 100.0), c("167%", 167.0 / 100.0), c("168%", 168.0 / 100.0), c("169%", 169.0 / 100.0), c("170%", 170.0 / 100.0), c("171%", 171.0 / 100.0),
    c("172%", 172.0 / 100.0), c("173%", 173.0 / 100.0), c("174%", 174.0 / 100.0), c("175%", 175.0 / 100.0), c("176%", 176.0 / 100.0), c("177%", 177.0 / 100.0),
    c("178%", 178.0 / 100.0), c("179%", 179.0 / 100.0), c("180%", 180.0 / 100.0), c("181%", 181.0 / 100.0), c("182%", 182.0 / 100.0), c("183%", 183.0 / 100.0),
    c("184%", 184.0 / 100.0), c("185%", 185.0 / 100.0), c("186%", 186.0 / 100.0), c("187%", 187.0 / 100.0), c("188%", 188.0 / 100.0), c("189%", 189.0 / 100.0),
    c("190%", 190.0 / 100.0), c("191%", 191.0 / 100.0), c("192%", 192.0 / 100.0), c("193%", 193.0 / 100.0), c("194%", 194.0 / 100.0), c("195%", 195.0 / 100.0),
    c("196%", 196.0 / 100.0), c("197%", 197.0 / 100.0), c("198%", 198.0 / 100.0), c("199%", 199.0 / 100.0), c("200%", 200.0 / 100.0), c("201%", 201.0 / 100.0),
    c("202%", 202.0 / 100.0), c("203%", 203.0 / 100.0), c("204%", 204.0 / 100.0), c("205%", 205.0 / 100.0), c("206%", 206.0 / 100.0), c("207%", 207.0 / 100.0),
    c("208%", 208.0 / 100.0), c("209%", 209.0 / 100.0), c("210%", 210.0 / 100.0), c("211%", 211.0 / 100.0), c("212%", 212.0 / 100.0), c("213%", 213.0 / 100.0),
    c("214%", 214.0 / 100.0), c("215%", 215.0 / 100.0), c("216%", 216.0 / 100.0), c("217%", 217.0 / 100.0), c("218%", 218.0 / 100.0), c("219%", 219.0 / 100.0),
    c("220%", 220.0 / 100.0), c("221%", 221.0 / 100.0), c("222%", 222.0 / 100.0), c("223%", 223.0 / 100.0), c("224%", 224.0 / 100.0), c("225%", 225.0 / 100.0),
    c("226%", 226.0 / 100.0), c("227%", 227.0 / 100.0), c("228%", 228.0 / 100.0), c("229%", 229.0 / 100.0), c("230%", 230.0 / 100.0), c("231%", 231.0 / 100.0),
    c("232%", 232.0 / 100.0), c("233%", 233.0 / 100.0), c("234%", 234.0 / 100.0), c("235%", 235.0 / 100.0), c("236%", 236.0 / 100.0), c("237%", 237.0 / 100.0),
    c("238%", 238.0 / 100.0), c("239%", 239.0 / 100.0), c("240%", 240.0 / 100.0), c("241%", 241.0 / 100.0), c("242%", 242.0 / 100.0), c("243%", 243.0 / 100.0),
    c("244%", 244.0 / 100.0), c("245%", 245.0 / 100.0), c("246%", 246.0 / 100.0), c("247%", 247.0 / 100.0), c("248%", 248.0 / 100.0), c("249%", 249.0 / 100.0),
    c("250%", 250.0 / 100.0), c("251%", 251.0 / 100.0), c("252%", 252.0 / 100.0), c("253%", 253.0 / 100.0), c("254%", 254.0 / 100.0), c("255%", 255.0 / 100.0),
    c("256%", 256.0 / 100.0), c("257%", 257.0 / 100.0), c("258%", 258.0 / 100.0), c("259%", 259.0 / 100.0), c("260%", 260.0 / 100.0), c("261%", 261.0 / 100.0),
    c("262%", 262.0 / 100.0), c("263%", 263.0 / 100.0), c("264%", 264.0 / 100.0), c("265%", 265.0 / 100.0), c("266%", 266.0 / 100.0), c("267%", 267.0 / 100.0),
    c("268%", 268.0 / 100.0), c("269%", 269.0 / 100.0), c("270%", 270.0 / 100.0), c("271%", 271.0 / 100.0), c("272%", 272.0 / 100.0), c("273%", 273.0 / 100.0),
    c("274%", 274.0 / 100.0), c("275%", 275.0 / 100.0), c("276%", 276.0 / 100.0), c("277%", 277.0 / 100.0), c("278%", 278.0 / 100.0), c("279%", 279.0 / 100.0),
    c("280%", 280.0 / 100.0), c("281%", 281.0 / 100.0), c("282%", 282.0 / 100.0), c("283%", 283.0 / 100.0), c("284%", 284.0 / 100.0), c("285%", 285.0 / 100.0),
    c("286%", 286.0 / 100.0), c("287%", 287.0 / 100.0), c("288%", 288.0 / 100.0), c("289%", 289.0 / 100.0), c("290%", 290.0 / 100.0), c("291%", 291.0 / 100.0),
    c("292%", 292.0 / 100.0), c("293%", 293.0 / 100.0), c("294%", 294.0 / 100.0), c("295%", 295.0 / 100.0), c("296%", 296.0 / 100.0), c("297%", 297.0 / 100.0),
    c("298%", 298.0 / 100.0), c("299%", 299.0 / 100.0), c("300%", 300.0 / 100.0),
];

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given: the field's only reader
    /// runs once. An option declared so is given at the launch alone
    /// ([`Setting::at_launch`]).
    Start(&'static str),
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// GIMZZY: keyboard, controller and driving options.
    Controls,
    /// GIMZZY: switches that are off unless turned on here; read at the next start.
    Extras,
    /// GIMZZY: odds and ends.
    Misc,
    /// GIMZZY: the keys of bindings.ini; no settings of its own.
    Keybinds,
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// LNX-xsp: the upscaler, frame generation and DLSS 5, apart from Picture.
    Upscaling,
    /// The layer's own looks.
    Settings,
    /// LNX-xsp: this fork's fixes, the switches of `bin\extra-env.txt`.
    Fixes,
    // The title's own quality settings, by what they change (once one page,
    // "Untested"). Read by the title; their effect on this host is not
    // confirmed for every one.
    Shadows,
    Lighting,
    Textures,
    Detail,
    Water,
    RayTracing,
    Engine,
}

impl Page {
    /// One of the title's own quality settings' pages: what `graphics =
    /// ultra`, `performance` and `low` set.
    pub const fn is_title_quality(self) -> bool {
        matches!(
            self,
            Page::Shadows | Page::Lighting | Page::Textures | Page::Detail | Page::Water | Page::RayTracing | Page::Engine
        )
    }
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option: of the file and the menu, or given at the launch alone
/// ([`Setting::at_launch`]).
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's); the option's name in the log.
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

impl Setting {
    /// Whether the option is given at the launch alone, by its environment
    /// variable: one the title takes only at its start ([`When::Start`]).
    /// It is in neither the file nor the menu, where a choice would do
    /// nothing until the game is started again; what starts the game names
    /// it.
    pub const fn at_launch(&self) -> bool {
        matches!(self.when, When::Start(_))
    }
}

/// An option given at the launch alone has a variable to be given by.
const _: () = {
    let mut i = 0;
    while i < SETTINGS.len() {
        assert!(!SETTINGS[i].at_launch() || SETTINGS[i].env.is_some());
        i += 1;
    }
};

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

const fn untested(
    page: Page,
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting { key, page, label, about, target: field(at, kind), choices, when, env: None }
}

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
pub type Pick = Option<usize>;

/// `def`, with every step of an HDR level among its choices; any other option as it is. The copy is
/// kept for the life of the program: call it once an option.
pub fn setting_with_hdr_steps(def: &'static Setting) -> &'static Setting {
    let (start, end) = match def.key {
        "hdr_paper_white" => (80, 2000),
        "hdr_peak" => (200, 2000),
        "hdr_full_frame" => (100, 2000),
        "hdr_black_floor" => (0, 1000),
        _ => return def,
    };
    let black_floor = def.key == "hdr_black_floor";
    let is_switch = matches!(def.target, Target::Switch(..));
    let choices: Vec<Choice> = (start..=end).enumerate().map(|(index, nits)| {
        let text = if black_floor { format!("{:.4}", f64::from(nits) / 10_000.0) } else { nits.to_string() };
        Choice {
            text: Box::leak(text.into_boxed_str()),
            value: if is_switch { index as f64 } else { f64::from(nits) },
        }
    }).collect();
    let mut def = *def;
    if let Target::Switch(var, _, default) = def.target {
        let values: Vec<&'static str> = choices.iter().map(|choice| choice.text).collect();
        def.target = Target::Switch(var, Box::leak(values.into_boxed_slice()), default);
    }
    def.choices = Box::leak(choices.into_boxed_slice());
    Box::leak(Box::new(def))
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
pub fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    // GIMZZY: the Xbox icons were called `off` before V4.5.
    let value = if s.key == "key_icons" && value.eq_ignore_ascii_case("off") { "xbox" } else { value };
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(value))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// The frame-rate cap's `no cap` ([`SETTINGS`], `frame_rate`): 1000 frames a
/// second. The title makes two things of the cap. Its frame interval is a
/// million microseconds by the cap, which it holds to 1000 itself (and takes 0
/// as 1000); and its game clock steps by 1 / cap seconds a frame at least. With
/// 0 that least step comes from the display's refresh and sync interval, so
/// frames faster than those would run the game too fast. At 1000 both are a
/// millisecond, which no frame gets under.
pub const NO_CAP: f64 = 1000.0;

/// Every option: those of the file and the menu in their order there, and
/// the one given at the launch alone. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering) and the HDR
/// fields (the layer's swap chain is not an HDR one).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list (these five sizes; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size.
        target: Target::OutputSize { width_at: 0x654, height_at: 0x658 },
        choices: &[
            c("3840x2160", size(3840, 2160)),
            c("2560x1440", size(2560, 1440)),
            c("1920x1080", size(1920, 1080)),
            c("1664x936", size(1664, 936)),
            c("1280x720", size(1280, 720)),
        ],
        when: When::Start("the title makes its window and back buffers at this size once, at start"),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "Frame-rate cap",
        about: "Frames a second the title aims for: the frame interval it asks for and the least step of its game clock.",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply.
        target: field(0x660, Kind::U32),
        choices: &[c("30", 30.0), c("40", 40.0), c("60", 60.0), c("90", 90.0), c("120", 120.0), c("144", 144.0), c("no cap", NO_CAP)],
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Upscaling,
        label: "Upscaler",
        about: "What upscales the picture: NVIDIA DLSS, or AMD FSR (FSR 4 on the AMD cards that have it, else FSR 3.1), in place of the title's own, which renders at two thirds of the output size (off). dlss-rr: DLSS Ray Reconstruction (denoises and upscales from the G-buffer's guides; Super Resolution stands in where they or the camera are missing). xess: Intel XeSS, on any card, untested; needs libxess.dll of Intel's XeSS SDK in a folder xess beside this program.",
        target: Target::Upscaler,
        choices: &[c("off", 0.0), c("dlss", 1.0), c("fsr", 2.0), c("dlss-rr", 3.0), c("xess", 4.0)],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Upscaling,
        label: "Upscaler mode",
        about: "Render size while DLSS or FSR upscales, each side as a part of the output's: native (DLAA with DLSS, native AA with FSR) 1, quality 0.667, balanced 0.58, performance 0.5, ultra performance 0.333, to the nearest multiple of 16 pixels. Native looks best and costs the most.",
        target: Target::UpscalerScale,
        choices: &[
            // LNX-xsp: native size. `dlss::perf_quality` takes a ratio of 0.98 or more as DLAA
            // (1080 lines are 1072 on the title's 16-pixel grid: 0.993).
            c("native (DLAA)", 1.0),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Upscaling,
        label: "Upscaler sharpening",
        about: "Sharpening of the upscaled picture: FSR's own under FSR, NVIDIA Image Scaling's under DLSS, none with the title's own upscaler. The title's own sharpening never runs with an upscaler.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "dlss_neural_rendering",
        page: Page::Upscaling,
        label: "DLSS 5 Neural Rendering",
        about: "Experimental: NVIDIA's AI lighting and material detail over the finished picture. Needs an RTX 50 card, the upscaler on DLSS and frame generation off; elsewhere it turns itself off (the log says why). Costs a lot of FPS and some VRAM. Takes effect at the next start.",
        target: Target::Switch("LNX_DLSS_NR", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "dlss_neural_quality",
        page: Page::Upscaling,
        label: "DLSS 5 quality",
        about: "Full runs neural lighting at display resolution. Balanced and fast use a smaller picture for lighting while keeping the original fine detail. Takes effect at the next start.",
        target: Target::Switch("LNX_DLSS_NR_SCALE", &["1", "0.75", "0.5"], "extra-env.txt"),
        choices: &[c("full", 0.0), c("balanced", 1.0), c("fast", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "dlss_neural_strength",
        page: Page::Upscaling,
        label: "DLSS 5 strength",
        about: "How strongly DLSS 5 Neural Rendering changes the picture. Lower keeps the game's own colors and brightness and still adds skin and material detail; full can tint and darken the scene. Takes effect at the next start.",
        target: Target::Switch("LNX_DLSS_NR_INTENSITY", &["0.25", "0.5", "0.75", "1"], "extra-env.txt"),
        choices: &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("full", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "dlss_neural_layers",
        page: Page::Upscaling,
        label: "DLSS 5 layers",
        about: "Experimental. 2 runs DLSS 5 again over its own result, 3 once more: a stronger change for much less FPS and about 400 MB more VRAM each at 1440p. Meant for 12 GB or more; on 8 GB expect stutter or a crash. Takes effect at the next start.",
        target: Target::Switch("LNX_DLSS_NR_LAYERS", &["1", "2", "3"], "extra-env.txt"),
        choices: &[c("1", 0.0), c("2", 1.0), c("3", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "exposure",
        page: Page::Picture,
        label: "Exposure (EV)",
        about: "Live brightness offset in EV for the finished picture (-2.0 to +2.0 EV). Works immediately without restarting.",
        target: Target::Exposure,
        choices: &[
            c("-2.0", -2.0),
            c("-1.5", -1.5),
            c("-1.0", -1.0),
            c("-0.75", -0.75),
            c("-0.5", -0.5),
            c("-0.25", -0.25),
            c("0.0", 0.0),
            c("+0.25", 0.25),
            c("+0.5", 0.5),
            c("+0.75", 0.75),
            c("+1.0", 1.0),
            c("+1.5", 1.5),
            c("+2.0", 2.0),
        ],
        when: When::Now,
        env: Some("LARP_EXPOSURE"),
    },
    Setting {
        key: "frame_generation",
        page: Page::Upscaling,
        label: "Frame generation",
        about: "Pictures generated between the title's frames: one to five to each (2x to 6x; FSR makes one, DLSS past 2x needs an RTX 50 card and is held to what the driver gives). Needs DLSS or FSR upscaling.",
        target: Target::FrameGeneration,
        choices: &[c("off", 0.0), c("2x", 1.0), c("3x", 2.0), c("4x", 3.0), c("5x", 4.0), c("6x", 5.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Upscaling,
        label: "Frame generator",
        about: "What generates the pictures between the title's frames: NVIDIA DLSS frame generation (through NVIDIA Streamline, which shows and paces them; RTX 40 and 50 cards) or AMD FSR's (any card; shown by the layer); or Skodar: DLSS frame generation as the larp-framegen build drives Streamline (RTX 40 and 50; try it if DLSS misbehaves; taken at the next start). Or MVFG: the layer's own, from the title's motion vectors, any card (GTX, RTX 20/30, AMD, Intel), up to 4x (from LarpCity). Each works with either upscaler.",
        target: Target::FrameGenerator,
        choices: &[c("dlss", 1.0), c("fsr", 2.0), c("skodar", 3.0), c("mvfg", 4.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "ray_tracing",
        page: Page::Picture,
        label: "Ray tracing",
        about: "The title's ray-traced shadows and lighting: full as the console preset has it; reduced turns its ray-traced shadows off; off turns every ray-traced switch off (faster, flatter lighting).",
        target: Target::RayTracing,
        choices: &[c("off", 0.0), c("reduced", 1.0), c("full", 2.0)],
        when: When::Reset,
        env: Some("LARP_RAY_TRACING"),
    },
    Setting {
        key: "graphics",
        page: Page::Picture,
        label: "Graphics",
        about: "Ultra holds every quality setting of the title that has an ultra level at ultra, and its ray-traced switches on, whatever the Untested page says. Costs frame rate. Performance puts the title's heavy quality settings one level under its own and detail distances at 0.75; low puts them at their lowest and distances at 0.5: for slower cards. A value set on the Untested page wins over these two.",
        target: Target::Graphics,
        choices: &[c("default", 0.0), c("ultra", 1.0), c("performance", 2.0), c("low", 3.0)],
        when: When::Reset,
        env: Some("LARP_GRAPHICS"),
    },
    Setting {
        key: "fullscreen",
        page: Page::Picture,
        label: "Fullscreen",
        about: "A borderless window over the whole monitor. Alt+Enter also switches the window, without changing this setting.",
        target: Target::Fullscreen,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_FULLSCREEN"),
    },
    Setting {
        key: "mfg_unlocker",
        page: Page::Upscaling,
        label: "MFG Unlocker",
        about: "Someone else's mod (github.com/dashdogy/MFG-Unlocker, MIT), not included: put its release's MFGUnlocker.dll in bin/mfg. It brings DLSS multi frame generation to RTX 40, DLSS frame generation to RTX 30 and 20, and XeSS multi frame generation to other cards, through Streamline (Frame generator: dlss). Loaded at the start, before the game's device, so a change here takes effect at the next start; its own menu opens with F7. Loaded, the layer's own RTX 40 unlock stands aside. NVIDIA does not support what it does.",
        target: Target::MfgUnlocker,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_MFG_UNLOCKER"),
    },
    Setting {
        key: "dlss_mfg_unlock",
        page: Page::Upscaling,
        label: "DLSS multi frame generation",
        about: "On an RTX 40 card: lets DLSS frame generation make 3x to 6x, as the MFG Unlocker does (Streamline's maximum and one check of NVIDIA's model changed in memory; nothing changes if their versions do not match). Turning it on takes effect at the next start, as Streamline reads its maximum when it starts; turned off, frame generation stays at 2x for the rest of the run. RTX 40 has no hardware pacing for more than 2x: pacing and latency may be worse. RTX 50 cards have it already.",
        target: Target::MfgUnlock,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_DLSSG_UNLOCK"),
    },
    Setting {
        key: "memory_saver",
        page: Page::Picture,
        label: "Memory Saver",
        about: "Releases unused system memory sooner. Auto turns it on with 32 GB of installed RAM or less.",
        target: Target::MemorySaver,
        choices: &[c("auto", 0.0), c("off", 1.0), c("on", 2.0)],
        when: When::Now,
        env: Some("LARP_MEMORY_SAVER"),
    },
    Setting {
        key: "speckle_filter",
        page: Page::Picture,
        label: "Speckle filter",
        about: "Cleans lone white or black dots (in dark rooms, reflections, glass) by comparing each pixel with those around it. Costs a little GPU and can remove or soften fine bright detail.",
        target: Target::Speckle,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_SPECKLE_FILTER"),
    },
    Setting {
        key: "vehicle_camera",
        page: Page::Controls,
        label: "Driving camera",
        about: "The camera in a vehicle: auto stays where you put it for 1.5 s after you move the mouse, then centres smoothly; off never re-centres; on is the title's own. Build 1.0.2.1 only.",
        target: Target::VehicleCamera,
        choices: &[c("on", 0.0), c("auto", 1.0), c("off", 2.0)],
        when: When::Now,
        env: Some("LARP_VEHICLE_AUTO_CENTER"),
    },
    Setting {
        key: "key_icons",
        page: Page::Controls,
        label: "Button icons",
        about: "Which button pictures the game shows: your keys (bindings.ini), PlayStation symbols, or xbox for the game's own Xbox ones. Switching between keyboard and PlayStation takes effect at the next start.",
        target: Target::KeyIcons,
        choices: &[c("keyboard", 1.0), c("playstation", 2.0), c("xbox", 0.0)],
        when: When::Now,
        env: Some("LARP_KEY_ICONS"),
    },
    Setting {
        key: "anisotropic_filtering",
        page: Page::Picture,
        label: "Anisotropic filtering",
        about: "16x keeps signs, roads, floors and walls sharp when seen at a low angle, for a little GPU time (LNX_ANISO). Off: the game's own, lower levels. Takes effect at the next start.",
        target: Target::Switch("LNX_ANISO", &["0", "8", "16"], "off"),
        choices: &[c("off", 0.0), c("8x", 1.0), c("16x", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "save_vram",
        page: Page::Extras,
        label: "Save video memory",
        about: "For cards short of video memory: small buffers and geometry are packed tighter (LNX_SAVE_VRAM). Loading is slower for it, so a fast drive may stop to wait. Takes effect at the next start.",
        target: Target::Switch("LNX_SAVE_VRAM", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "vram_fit",
        page: Page::Fixes,
        label: "Fit video memory",
        about: "Keeps the game closer to what Windows gives it of the card's memory (LNX_VRAM_FIT): empty space first, then distant textures get a little softer, never the nearest. Auto: on for cards under 10 GB. Takes effect at the next start.",
        target: Target::Switch("LNX_VRAM_FIT", &["", "0", "1"], "auto"),
        choices: &[c("auto", 0.0), c("off", 1.0), c("on", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "full_sun_shadows",
        page: Page::Extras,
        label: "Full-size sun shadows",
        about: "Computes every pixel of the sun's shadows (LNX_FULL_SHADOWS); the game does one in two and copies it to its neighbour, so edges go in steps. Costs an estimated 1 to 2 ms a frame at 1280x720 on an RTX 5060 Ti, which is 1 to 2 FPS at 30, and no video memory. It ran in the game once; neither cost nor picture was compared. Takes effect at the next start.",
        target: Target::Switch("LNX_FULL_SHADOWS", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "steady_light",
        page: Page::Extras,
        label: "Steadier soft light",
        about: "Less stirring in soft, indirect light while you stand still (LNX_STEADY_LIGHT). Light that changes settles more slowly, about a second at 30 FPS. Meant to cost no FPS or video memory. The picture has not been checked in the game. Takes effect at the next start.",
        target: Target::Switch("LNX_STEADY_LIGHT", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "steady_glass",
        page: Page::Extras,
        label: "Steadier glass reflections",
        about: "Less stirring in the reflections of dark glass (LNX_STEADY_GLASS). It does not make them sharper. Meant to cost no FPS or video memory; a change builds the few shaders it concerns again. The picture has not been checked in the game. Takes effect at the next start.",
        target: Target::Switch("LNX_STEADY_GLASS", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "speed_textures",
        page: Page::Extras,
        label: "Texture detail at high speed",
        about: "From 100 km/h the game drops signs and props to their coarsest textures; with this they keep up to half their full size, or all of it where the card has room (LNX_SPEED_TEXTURES). Costs some video memory while driving fast; off is the game's own rule. Not compared in the game. Takes effect at the next start.",
        target: Target::Switch("LNX_SPEED_TEXTURES", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "stream_back",
        page: Page::Extras,
        label: "Texture budget returns sooner",
        about: "For Dynamic texture budget: once it has shrunk, it grows back with less memory free (512 MB to 2 GB), and after 15 seconds in place of 45 on cards of 12 GB or more (LNX_STREAM_BACK). Off waits for 2 GB free. An 8 GB card that stays full gains nothing. Not compared in the game. Takes effect at the next start.",
        target: Target::Switch("LNX_STREAM_BACK", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "frame_warp",
        page: Page::Extras,
        label: "Frame warp (Reflex 2)",
        about: "Experimental (LNX_FRAME_WARP): turns each shown frame by the newest mouse or stick input, for less delay. Needs NVIDIA's nvngx_latewarp.dll in the dlss folder and a GeForce RTX card; not with frame generation. Takes effect at the next start.",
        target: Target::Switch("LNX_FRAME_WARP", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "compile_threads",
        page: Page::Extras,
        label: "Shader compile threads",
        about: "How many processor threads build shaders (LARP_PIPELINE_THREADS), like make -j. Default: all of them, the fastest; the PC is slow meanwhile, a lower number leaves room. A number above your processor's count means all. Every shader is still built. Takes effect at the next start.",
        target: Target::Switch("LARP_PIPELINE_THREADS", &["all", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32"], "all"),
        choices: &[c("all", 0.0), c("2", 1.0), c("3", 2.0), c("4", 3.0), c("5", 4.0), c("6", 5.0), c("7", 6.0), c("8", 7.0), c("9", 8.0), c("10", 9.0), c("11", 10.0), c("12", 11.0), c("13", 12.0), c("14", 13.0), c("15", 14.0), c("16", 15.0), c("17", 16.0), c("18", 17.0), c("19", 18.0), c("20", 19.0), c("21", 20.0), c("22", 21.0), c("23", 22.0), c("24", 23.0), c("25", 24.0), c("26", 25.0), c("27", 26.0), c("28", 27.0), c("29", 28.0), c("30", 29.0), c("31", 30.0), c("32", 31.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fps_mode",
        page: Page::Extras,
        label: "FPS mode",
        about: "For more frames a second (LNX_FPS_MODE), on unless you turn it off: fewer people and cars, shorter draw distance, local shadows, reflections and mirrors at their lowest, small objects not drawn. On: 80 % draw distance, 60 % of people, 55 % of traffic, 40 % of parked cars. Max: 65 % draw distance, 35 % of people and traffic, 20 % of parked cars, and simpler fog, light shafts and tessellation. Draw distance is that share of your own setting; other options you set yourself stay. Takes effect at the next start. custom: as on, with your own amounts from the four FPS custom sliders below.",
        target: Target::Switch("LNX_FPS_MODE", &["0", "1", "2", "3"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0), c("max", 2.0), c("custom", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fps_distance",
        page: Page::Extras,
        label: "FPS custom: draw distance",
        about: "With FPS mode on custom: how far objects and grass are drawn, as a part of your own setting. On uses 80%, max 65%.",
        target: Target::Switch("LNX_FPS_DISTANCE", PERCENT_VALUES.split_at(40).1, "80%"),
        choices: DISTANCE_CHOICES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fps_traffic",
        page: Page::Extras,
        label: "FPS custom: traffic",
        about: "With FPS mode on custom: how many cars drive around, as a part of the game's own. On uses 55%, max 35%.",
        target: Target::Switch("LNX_FPS_TRAFFIC", PERCENT_VALUES, "55%"),
        choices: PERCENT_CHOICES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fps_parked",
        page: Page::Extras,
        label: "FPS custom: parked cars",
        about: "With FPS mode on custom: how many cars stand parked, as a part of the game's own. On uses 40%, max 20%.",
        target: Target::Switch("LNX_FPS_PARKED", PERCENT_VALUES, "40%"),
        choices: PERCENT_CHOICES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fps_people",
        page: Page::Extras,
        label: "FPS custom: people",
        about: "With FPS mode on custom: how many people are about, as a part of the game's own. On uses 60%, max 35%.",
        target: Target::Switch("LNX_FPS_PEOPLE", PERCENT_VALUES, "60%"),
        choices: PERCENT_CHOICES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "ds_triggers",
        page: Page::Controls,
        label: "DualSense triggers",
        about: "The PlayStation version's trigger effects, vehicle notch, light bar and rumble on a DualSense. Takes effect at the next start.",
        target: Target::Switch("LARP_DS_TRIGGERS", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "ds_lightbar",
        page: Page::Controls,
        label: "DualSense light bar",
        about: "The colour of a DualSense light bar. Takes effect at the next start.",
        target: Target::Switch("LARP_DS_LIGHTBAR", &["ff0090", "0040ff", "ff0000", "00ff40", "ffffff", "off"], "magenta"),
        choices: &[c("magenta", 0.0), c("blue", 1.0), c("red", 2.0), c("green", 3.0), c("white", 4.0), c("off", 5.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "mouse_capture",
        page: Page::Controls,
        label: "Mouse capture",
        about: "Holds the cursor inside the game while you play (F2 also frees it). Takes effect at the next start.",
        target: Target::Switch("LARP_MOUSE_CAPTURE", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fov",
        page: Page::Misc,
        label: "Field of view",
        about: "How wide the camera sees, as a part of the game's own: any whole number from 10% to 300%. Press Enter, then type it or use Left/Right. Aiming and scopes still zoom. Wider costs speed.",
        target: Target::Fov,
        choices: FOV_CHOICES,
        when: When::Now,
        env: Some("LARP_FOV"),
    },
    Setting {
        key: "compile_async",
        page: Page::Extras,
        label: "Draw while shaders build",
        about: "Skips a thing until its shader is built instead of waiting for it: fewer stalls, brief pop-in. Takes effect at the next start.",
        target: Target::Switch("LARP_COMPILE_ASYNC", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "heap_ahead",
        page: Page::Extras,
        label: "Make GPU heaps ahead",
        about: "Fewer hitches, but memory use grows over a long session. Takes effect at the next start.",
        target: Target::Switch("LARP_HEAP_AHEAD", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "bulk_cores",
        page: Page::Extras,
        label: "Background work on spare cores",
        about: "Moves shader and storage work to other cores after warm-up. Tuned on one CPU. Takes effect at the next start.",
        target: Target::Switch("LARP_BULK_CORES", &["off", "after_warm"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "core_reserve",
        page: Page::Extras,
        label: "Reserve cores for rendering",
        about: "Keeps cores for the render threads. Made stutter worse on some CPUs. Takes effect at the next start.",
        target: Target::Switch("LARP_RECORD_SIDE_PARTS", &["priority", "priority,reserve"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "kept_mips",
        page: Page::Extras,
        label: "Kept texture limit",
        about: "Caps the textures kept after use. A low cap can flicker ground black. Takes effect at the next start.",
        target: Target::Switch("LARP_KEPT_MIPS_MB", &["0", "1024", "2048", "4096"], "none"),
        choices: &[c("none", 0.0), c("1 GB", 1.0), c("2 GB", 2.0), c("4 GB", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fg_dilated",
        page: Page::Extras,
        label: "Frame gen: dilated motion",
        about: "A motion flag to try against frame generation ghosting. Takes effect at the next start.",
        target: Target::Switch("LARP_SLFG_DILATED", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fg_jittered",
        page: Page::Extras,
        label: "Frame gen: jittered motion",
        about: "Another motion flag to try against ghosting. Takes effect at the next start.",
        target: Target::Switch("LARP_SLFG_JITTERED", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "hdr",
        page: Page::Extras,
        label: "HDR10",
        about: "HDR output on an HDR display with Windows HDR on. Takes effect at the next start.",
        target: Target::Switch("LARP_HDR", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "hdr_paper_white",
        page: Page::Extras,
        label: "HDR UI white (nits)",
        about: "Brightness of SDR menus and the interface in HDR. Updates while playing.",
        target: Target::HdrPaperWhite,
        choices: &[],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "hdr_peak",
        page: Page::Extras,
        label: "HDR peak (nits)",
        about: "Peak brightness reported to the game. Default uses Windows. Takes effect at the next start.",
        target: Target::Switch("LARP_HDR_MAX_NITS", &[], "display"),
        choices: &[],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "hdr_full_frame",
        page: Page::Extras,
        label: "HDR full frame (nits)",
        about: "Full-screen brightness reported to the game. Default uses Windows. Takes effect at the next start.",
        target: Target::Switch("LARP_HDR_FULL_FRAME_NITS", &[], "display"),
        choices: &[],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "hdr_black_floor",
        page: Page::Extras,
        label: "HDR black floor (nits)",
        about: "Minimum display luminance reported to the game. Default uses Windows. Takes effect at the next start.",
        target: Target::Switch("LARP_HDR_MIN_NITS", &[], "display"),
        choices: &[],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "intro_video",
        page: Page::Misc,
        label: "Intro video",
        about: "Plays the publisher's intro at the start instead of skipping it. Takes effect at the next start.",
        target: Target::Switch("LARP_INTRO", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "texture_cache",
        page: Page::Picture,
        label: "Texture cache cap",
        about: "Most video memory kept for textures not on screen any more. Lower frees memory; textures may load in again when you come back. no cap: the card's room decides.",
        target: Target::TextureCache,
        choices: &[c("no cap", 0.0), c("2gb", 2048.0), c("3gb", 3072.0), c("4gb", 4096.0), c("6gb", 6144.0)],
        when: When::Now,
        env: Some("LARP_KEPT_MIPS_MB"),
    },
    Setting {
        key: "game_language",
        page: Page::Settings,
        label: "Game language",
        about: "Language of the game's text and subtitles (and voices where the game has them). system: your Windows language. Takes effect at the next start.",
        target: Target::Switch(
            "LARP_GAME_LANGUAGE",
            &["system", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pl-PL", "ru-RU", "ja-JP", "ko-KR", "zh-CN", "zh-TW"],
            "system",
        ),
        choices: &[
            c("system", 0.0),
            c("English", 1.0),
            c("French", 2.0),
            c("German", 3.0),
            c("Italian", 4.0),
            c("Spanish", 5.0),
            c("Spanish (Mexico)", 6.0),
            c("Portuguese (Brazil)", 7.0),
            c("Polish", 8.0),
            c("Russian", 9.0),
            c("Japanese", 10.0),
            c("Korean", 11.0),
            c("Chinese (simplified)", 12.0),
            c("Chinese (traditional)", 13.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "menu_background",
        page: Page::Settings,
        label: "Menu background",
        about: "Background of the F10 menu, the compiling screen and the F9 panel. picture: opens a window to pick your own picture, any size.",
        target: Target::Theme(0),
        choices: &[c("dark", 0.0), c("black", 1.0), c("navy", 2.0), c("purple", 3.0), c("green", 4.0), c("red", 5.0), c("gray", 6.0), c("picture", 7.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "menu_language",
        page: Page::Settings,
        label: "Menu language",
        about: "Language of the F10 menu (not the game's: Game language).",
        target: Target::Theme(1),
        choices: &[c("english", 0.0), c("french", 1.0), c("romanian", 2.0), c("spanish", 3.0), c("portuguese", 4.0), c("german", 5.0), c("italian", 6.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "lens_flare",
        page: Page::Picture,
        label: "Lens flare",
        about: "Turns the lens flare off. Takes effect at the next start.",
        target: Target::Switch("LARP_NO_LENS_FLARE", &["0", "1"], "on"),
        choices: &[c("on", 0.0), c("off", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "less_bloom",
        page: Page::Picture,
        label: "Bloom",
        about: "How much of the glow around bright light is kept: lower takes away the white haze around the sun and glowing edges. Takes effect at the next start.",
        target: Target::Switch("LARP_LESS_BLOOM", &["0", "0.3", "0.6", "1"], "full"),
        choices: &[c("full", 0.0), c("less", 1.0), c("low", 2.0), c("off", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "aim_vignette",
        page: Page::Picture,
        label: "Aiming vignette",
        about: "Turns off the dark edges when aiming or moving fast. Takes effect at the next start.",
        target: Target::Switch("LARP_NO_AIM_VIGNETTE", &["0", "1"], "on"),
        choices: &[c("on", 0.0), c("off", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "depth_of_field",
        page: Page::Picture,
        label: "Depth of field",
        about: "Experimental (vodka). Off: no depth-of-field blur, everything stays in focus. Takes effect at the next start; the shaders it changes are translated again once.",
        target: Target::Switch("LARP_NO_DEPTH_OF_FIELD", &["0", "1"], "on"),
        choices: &[c("on", 0.0), c("off", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "dark_edges",
        page: Page::Picture,
        label: "Dark screen edges",
        about: "Experimental, partial (vodka): if square blocks show, turn it back on. Off: the top, bottom and sides are not darkened. Takes effect at the next start; the shaders it changes are translated again once.",
        target: Target::Switch("LARP_NO_DARK_EDGES", &["0", "1"], "on"),
        choices: &[c("on", 0.0), c("off", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "heat_haze",
        page: Page::Picture,
        label: "Heat haze",
        about: "Experimental (vodka). Off: skips heat shimmer distortion while keeping sky and atmosphere intact. Takes effect at the next start; the shaders it changes are translated again once.",
        target: Target::Switch("LARP_NO_HEAT_HAZE", &["0", "1"], "on"),
        choices: &[c("on", 0.0), c("off", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "frame_pacing",
        page: Page::Picture,
        label: "Smooth frame pacing",
        about: "When the PC does not reach the frame-rate cap, frames are shown at an even interval instead of each when it is ready: less stutter for a little of the frame rate, 8 % at the worst (LNX_FRAME_PACING). Rests while frame generation runs.",
        target: Target::Switch("LNX_FRAME_PACING", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "raw_reflections",
        page: Page::Lighting,
        label: "Raw reflections",
        about: "Untested. For strong cards, and only with the upscaler on dlss-rr: reflections are traced at the full render size and cleaned by DLSS Ray Reconstruction alone, not by the game's own filter, for sharper ones. Costs frame rate and video memory (LNX_RAW_REFLECTIONS). Takes effect at the next start.",
        target: Target::Switch("LNX_RAW_REFLECTIONS", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "even_pacing",
        page: Page::Picture,
        label: "Even frame pacing",
        about: "Never starts a frame early to catch up: less judder with frame generation. Takes effect at the next start.",
        target: Target::Switch("LARP_EVEN_PACING", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "reflex_limit",
        page: Page::Picture,
        label: "Reflex frame limit",
        about: "Reflex holds the frame-rate cap, as NVIDIA asks with frame generation. Takes effect at the next start.",
        target: Target::Switch("LARP_REFLEX_LIMIT", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "luma_sharpen",
        page: Page::Picture,
        label: "Extra sharpening",
        about: "Sharpens the finished picture, under the interface. Takes effect at the next start.",
        target: Target::Switch("LARP_LUMASHARPEN", &["0", "0.4", "0.8", "1.4"], "off"),
        choices: &[c("off", 0.0), c("low", 1.0), c("medium", 2.0), c("high", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "vibrance",
        page: Page::Picture,
        label: "Colour boost",
        about: "Vibrance: dull colours get stronger. Takes effect at the next start.",
        target: Target::Switch("LARP_VIBRANCE", &["0", "0.15", "0.3", "0.5"], "off"),
        choices: &[c("off", 0.0), c("low", 1.0), c("medium", 2.0), c("high", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "first_person",
        page: Page::Controls,
        label: "First-person view",
        about: "The view from the character's eyes. on: on foot and driving. vehicles: only while you sit in one, third person on foot (build 1.0.2.1 only). F6 switches it off and back.",
        target: Target::FirstPerson,
        choices: &[c("off", 0.0), c("on", 1.0), c("vehicles", 2.0)],
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "weather_fix",
        page: Page::Extras,
        label: "Weather fix",
        about: "Releases stuck weather and keeps seasons in step with the story. Takes effect at the next start.",
        target: Target::Switch("LARP_WEATHER_FIX", &["off", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "dlss_model",
        page: Page::Upscaling,
        label: "DLSS model",
        about: "Which DLSS model upscales. Auto picks by your card and mode: K on RTX 20 and 30; on newer cards K, M for Performance, L for Ultra Performance. Try another if thin wires glow or smear. Takes effect at the next start.",
        target: Target::Switch("LARP_DLSS_PRESET", &["M", "K", "J", "L", "auto"], "auto"),
        choices: &[c("auto", 4.0), c("M", 0.0), c("K", 1.0), c("J", 2.0), c("L", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "skip_game_taa",
        page: Page::Upscaling,
        label: "Skip the game's TAA",
        about: "Does nothing unless LNX_TAA_GUARD=0 is set: DLSS, FSR and XeSS need the game's anti-aliasing on, or sun shadows turn grainy. Takes effect at the next start.",
        target: Target::Switch("LARP_BYPASS_GAME_TAA", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "no_vignette",
        page: Page::Extras,
        label: "Remove vignette",
        about: "No darkened screen corners. Takes effect at the next start.",
        target: Target::Switch("LARP_NO_VIGNETTE", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "rt_fast_trace",
        page: Page::Extras,
        label: "RT structures built for tracing",
        about: "Slower to build, faster to trace. Takes effect at the next start.",
        target: Target::Switch("LARP_RT_FAST_TRACE", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "rt_struct_cache",
        page: Page::Extras,
        label: "Reuse ray-tracing structures",
        about: "Reuses structures the game loads again. Takes effect at the next start.",
        target: Target::Switch("LARP_RT_STRUCT_CACHE", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
        target: Target::Reflex,
        choices: &[c("off", 0.0), c("on", 1.0), c("boost", 2.0)],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "anti_lag",
        page: Page::Picture,
        label: "AMD Anti-Lag 2",
        about: "What Reflex is on NVIDIA cards, by AMD's driver: each frame's game tick starts as late as the card can take the frame (LNX_ANTILAG). AMD cards only, and off while frame generation is on. Not tried on an AMD card yet. Takes effect at the next start.",
        target: Target::Switch("LNX_ANTILAG", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F9).",
        target: Target::TextureDetail,
        choices: &[c("full", 0.0), c("1 level down", 1.0), c("2 levels down", 2.0)],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 is off, above 0 on. DLSS, FSR and XeSS need it: while one runs, 0 is ignored, as it made sun shadows grainy.",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0),
            c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0),
            c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0),
            c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0),
            c("29", 29.0), c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "fix_defer_lists",
        page: Page::Fixes,
        label: "Threaded list recording",
        about: "Records and translates the game's draw lists on worker threads: smoother play, better 1% lows (from Vodka). Takes effect at the next start.",
        target: Target::Switch("LARP_DEFER_LISTS", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_tiled_shadows",
        page: Page::Fixes,
        label: "Tiled shadow pairs",
        about: "No square or 16x16 stair-step shadows on NVIDIA (from LarpCity). Turn off if foliage or cloth shadows look dark and blocky. Takes effect at the next start.",
        target: Target::Switch("LARP_TILED_SHADOWS", &["0", "pairs"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_residency_tiers",
        page: Page::Fixes,
        label: "VRAM residency tiers",
        about: "Windows keeps frame targets in video memory and evicts cold memory first (from LarpCity). Takes effect at the next start.",
        target: Target::Switch("LARP_RESIDENCY_TIERS", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_queue_lock",
        page: Page::Fixes,
        label: "Frame gen queue lock",
        about: "One graphics-queue submit or present at a time with frame generation, against a driver crash (from LarpCity). It also cuts the card's idle time. Takes effect at the next start.",
        target: Target::Switch("LARP_GRAPHICS_QUEUE_LOCK", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "memory_preset",
        page: Page::Fixes,
        label: "Memory preset",
        about: "Sets the memory fixes for your graphics card's memory in one go. A fix you set yourself keeps your choice. Takes effect at the next start.",
        target: Target::Switch("LARP_MEMORY_PRESET", &["off", "8gb", "12gb", "16gb"], "off"),
        choices: &[c("off", 0.0), c("8 GB", 1.0), c("12 GB", 2.0), c("16 GB+", 3.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_dynamic_vram",
        page: Page::Fixes,
        label: "Dynamic VRAM",
        about: "Streamed texture detail steps down while video memory stays full, and back up when there is room (from MiniXS). Blurs cars and nearby textures for little memory: off looks better on most cards. Takes effect at the next start.",
        target: Target::Switch("LARP_DYNAMIC_VRAM", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_kept_tiers",
        page: Page::Fixes,
        label: "Drop finest textures first",
        about: "When memory is tight, kept textures leave their largest levels first. Takes effect at the next start.",
        target: Target::Switch("LARP_KEPT_TIERS", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_view_slack",
        page: Page::Fixes,
        label: "Sky square fix",
        about: "Fog and cloud tiles in open sky are rebuilt every frame, not left two frames old: no squares in the sky (from LarpCity). Takes effect at the next start.",
        target: Target::Switch("LARP_VIEW_SLACK", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_stream_follow",
        page: Page::Fixes,
        label: "Dynamic texture budget",
        about: "The game's budget for streamed textures and geometry follows the video memory free: it shrinks when the card is full (down to half) and grows back when there is room. Stops the slow-down when VRAM overflows in the city. Takes effect at the next start.",
        target: Target::Switch("LARP_STREAM_FOLLOW", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_alias_overlap",
        page: Page::Fixes,
        label: "Halo and outline fix",
        about: "Render targets that share memory no longer overwrite each other's kept parts: no white or coloured outlines around trees, objects and water edges (from Vodka and LarpCity). Uses 0.5-0.9 GB more video memory. Takes effect at the next start.",
        target: Target::Switch("LARP_ALIAS_OVERLAP_LIMIT", &["0", "1"], "off"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_tex_pack",
        page: Page::Fixes,
        label: "Texture memory packing",
        about: "Leaves less video memory reserved but empty (F9: reserved, empty). Blocks: smaller texture heaps. Tighter: each texture in the smallest gap. Not tested in game yet. Takes effect at the next start.",
        target: Target::Switch("LARP_TEX_PACK", &["off", "blocks", "tighter"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("blocks", 1.0), c("tighter", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_mip_bias",
        page: Page::Upscaling,
        label: "Sharper textures with upscaler",
        about: "Reads textures at the detail of the output size, not of the smaller size DLSS/FSR draws at. Soft matches the output; full is one step sharper and can shimmer. Far trees too (LNX_FAR_TREES). Uses a little more video memory. Only the far trees' two shaders are built again. Takes effect at the next start.",
        target: Target::Switch("LARP_MIP_BIAS", &["off", "auto-soft", "auto"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("soft", 1.0), c("full", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_compute_queue",
        page: Page::Fixes,
        label: "Async compute",
        about: "Runs the game's compute work on a compute queue beside rendering. Can add frame rate on a busy GPU, or do nothing. Takes effect at the next start.",
        target: Target::Switch("LARP_COMPUTE_QUEUE", &["direct", "compute"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_save_newest",
        page: Page::Fixes,
        label: "Safe saves",
        about: "Loads the newest complete save, and never takes a half-written one over the last good one. Takes effect at the next start.",
        target: Target::Switch("LARP_SAVE_NEWEST", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_busy_scenes",
        page: Page::Fixes,
        label: "Busy scenes",
        about: "Room for twice as many things to draw at once, and no crash (+0x4f3fc13) when even that is full. Uses 8 MB more memory. Takes effect at the next start.",
        target: Target::Switch("LNX_BUSY_SCENES", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_job_slots",
        page: Page::Fixes,
        label: "Overloaded processor",
        about: "No crash (+0x8f67e7) when the processor falls behind: the game gets more slots for its work, and waits when all are taken. Takes effect at the next start.",
        target: Target::Switch("LNX_JOB_SLOTS", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_object_list",
        page: Page::Fixes,
        label: "Too many objects",
        about: "Objects past what the game has room for are left out of that frame. Without this the game crashes. Takes effect at the next start.",
        target: Target::Switch("LNX_OBJECT_LIST", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_title_search",
        page: Page::Fixes,
        label: "Title screen crash",
        about: "A file the game does not find in its tables no longer crashes the title screen on some PCs. Takes effect at the next start.",
        target: Target::Switch("LNX_TITLE_SEARCH", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_vehicle_list",
        page: Page::Fixes,
        label: "Vehicle freeze",
        about: "A broken list of the vehicles' memory is no longer walked for ever. At worst part of a vehicle is missing for a moment. Takes effect at the next start.",
        target: Target::Switch("LNX_VEHICLE_LIST", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_interiors",
        page: Page::Fixes,
        label: "Unloaded interiors",
        about: "An interior that is not loaded yet is passed over. Without this the game can crash near buildings. Takes effect at the next start.",
        target: Target::Switch("LNX_INTERIOR_GUARD", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_body_parts",
        page: Page::Fixes,
        label: "Missing body parts",
        about: "A person or object with a part missing no longer crashes the game. Takes effect at the next start.",
        target: Target::Switch("LNX_PART_GUARD", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_mission_waits",
        page: Page::Fixes,
        label: "Mission waits",
        about: "Without a frame limit the game tells its missions it runs at 1,000 FPS, and some then wait far too long. They now hear 60. Takes effect at the next start.",
        target: Target::Switch("LNX_MISSION_WAITS", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_phone_photo",
        page: Page::Fixes,
        label: "Phone photos without white veil",
        about: "A phone photo is taken once the flash has faded. Above 30 FPS photos came out too white. Takes effect at the next start.",
        target: Target::Switch("LNX_PHONE_PHOTO", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_phone_light",
        page: Page::Fixes,
        label: "Steady brightness with the phone",
        about: "The picture no longer jumps brighter or darker as the phone comes up or goes away. Takes effect at the next start.",
        target: Target::Switch("LNX_PHONE_LIGHT", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_water_glass",
        page: Page::Fixes,
        label: "Clear glass under water",
        about: "Glass seen with the camera under water shows what is behind it, not black. Takes effect at the next start.",
        target: Target::Switch("LNX_WATER_GLASS", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_small_apart",
        page: Page::Fixes,
        label: "Small textures kept apart",
        about: "Small render textures no longer share their memory with larger ones, which could wipe them while the game still reads them (LNX_SMALL_APART). Costs about 7 MB of video memory; the log has the figure. Not compared in the game. Takes effect at the next start.",
        target: Target::Switch("LNX_SMALL_APART", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_slow_make",
        page: Page::Fixes,
        label: "Memory StopWatch",
        about: "Helps you find the cause of stutter after a memory block creation in logs.",
        target: Target::Switch("LNX_SLOW_MAKE", &["0", "1"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_crash_close",
        page: Page::Fixes,
        label: "Close after a crash",
        about: "A crashed game closes by itself after its report, at the latest 15 seconds later. Without this it can stay open, not responding. Takes effect at the next start.",
        target: Target::Switch("LNX_CRASH_CLOSE", &["0", "15"], "on"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_backbuffer_tag",
        page: Page::Fixes,
        label: "Frame gen screen area",
        about: "Tells DLSS frame generation which part of the screen the picture fills (from LarpCity). Takes effect at the next start.",
        target: Target::Switch("LARP_SLFG_BACKBUFFER_TAG", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "fix_streamline_quiet",
        page: Page::Fixes,
        label: "Quiet Streamline warnings",
        about: "Streamline's three harmless startup warnings go to the debug log. Takes effect at the next start.",
        target: Target::Switch("LARP_STREAMLINE_QUIET", &["0", "1"], "extra-env.txt"),
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    untested(Page::Shadows, "directional_shadow_quality", "Sun shadow quality", "Quality of the sun's shadows.", 0x4a0, Kind::I32, QUALITY, When::Reset),
    untested(Page::Shadows, "local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights.", 0x4b8, Kind::I32, QUALITY, When::Reset),
    untested(Page::Shadows, "directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", 0x50c, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested(Page::Shadows, "shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces.", 0x59c, Kind::I32, QUALITY, When::Now),
    untested(Page::Shadows, "shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.", 0x5a0, Kind::Bool, SWITCH, When::Now),
    untested(Page::Shadows, "shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.", 0x5a4, Kind::I32, QUALITY, When::Now),
    untested(Page::Shadows, "shadow_long_shadows", "Long shadows", "Long shadows.", 0x5a8, Kind::Bool, SWITCH, When::Now),
    untested(Page::Shadows, "shadow_particle_shadows", "Particle shadows", "Shadows of particles.", 0x5a9, Kind::Bool, SWITCH, When::Now),
    untested(Page::Shadows, "shadow_soft_shadows", "Soft shadows", "Soft shadows.", 0x5ac, Kind::I32, QUALITY, When::Reset),
    untested(Page::Shadows, "world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", 0x614, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested(Page::Lighting, "global_illumination_quality", "Global illumination quality", "Quality of the global illumination.", 0x4a8, Kind::I32, QUALITY, When::Reset),
    untested(Page::Lighting, "lighting_quality", "Lighting quality", "Quality of the lighting.", 0x4b4, Kind::I32, QUALITY, When::Now),
    untested(Page::Lighting, "volumetrics_quality", "Volumetrics quality", "Quality of volumetric effects (fog, light shafts).", 0x4d8, Kind::I32, QUALITY, When::Now),
    untested(Page::Lighting, "volumetrics_lighting_quality", "Volumetric lighting quality", "Quality of the lighting of volumetric effects.", 0x5e0, Kind::I32, QUALITY, When::Reset),
    untested(Page::Lighting, "volumetrics_raymarch_resolution_unclamped", "Volumetric full resolution", "Ray marching of volumetric effects at an unclamped resolution.", 0x5e8, Kind::Bool, SWITCH, When::Reset),
    untested(Page::Lighting, "subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and the like).", 0x4c8, Kind::I32, QUALITY, When::Reset),
    untested(Page::Lighting, "alpha_transmission", "Light through thin surfaces", "Quality of light through thin surfaces (leaves, cloth).", 0x4f4, Kind::I32, QUALITY, When::Now),
    untested(Page::Lighting, "timecycle_quality", "Time-of-day quality", "Quality of the time-of-day effects.", 0x61c, Kind::I32, QUALITY, When::Now),
    untested(Page::Lighting, "reflection_quality", "Reflection quality", "Quality of reflections.", 0x4c4, Kind::I32, QUALITY, When::Reset),
    untested(Page::Lighting, "mirror_quality", "Mirror quality", "Quality of mirror reflections.", 0x4bc, Kind::I32, QUALITY, When::Reset),
    untested(Page::Lighting, "ssro_sample_count", "Screen-space samples", "Samples of the screen-space reflection and occlusion.", 0x5b8, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested(Page::Lighting, "lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Resolution of lens flares, as a power-of-two division of the screen.", 0x568, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "texture_quality", "Texture quality", "Texture quality; no reader of it was found.", 0x4d4, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "texture_streaming_quality", "Texture streaming quality", "Quality of texture streaming.", 0x564, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "max_tex_upgrades_per_frame", "Texture upgrades a frame", "Texture detail upgrades the streamer makes a frame at most.", 0x560, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("5", 5.0), c("10", 10.0), c("20", 20.0), c("40", 40.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale, all textures.", 0x528, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale, high-detail materials.", 0x52c, Kind::F32, &[c("0.0625", 0.0625), c("0.125", 0.125), c("0.1875", 0.1875), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale, medium-detail materials.", 0x530, Kind::F32, &[c("0.125", 0.125), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("2", 2.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale, low-detail materials.", 0x534, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale, buildings.", 0x538, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale, objects.", 0x53c, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale, high-detail models.", 0x540, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale, high-detail models without a parent.", 0x544, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale, distant models.", 0x548, Kind::F32, &[c("0.5", 0.5), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale, far models, level 1.", 0x54c, Kind::F32, &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("16", 16.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale, far models, level 2.", 0x550, Kind::F32, &[c("2", 2.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("32", 32.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale, far models, level 3.", 0x554, Kind::F32, &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("64", 64.0)], When::Now),
    untested(Page::Textures, "tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale, far models, level 4.", 0x558, Kind::F32, &[c("8", 8.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("48", 48.0), c("64", 64.0), c("128", 128.0)], When::Now),
    untested(Page::Textures, "decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures, as a power-of-two shift down.", 0x504, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Reset),
    untested(Page::Textures, "ped_max_texture_quality", "People texture limit", "Highest texture quality of people.", 0x57c, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.", 0x580, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "vehicle_max_texture_quality", "Vehicle texture limit", "Highest texture quality of vehicles.", 0x5d8, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.", 0x610, Kind::I32, QUALITY, When::Now),
    untested(Page::Textures, "manual_mip_bias", "Texture level bias", "Texture level bias added by hand (below 0 sharper, above 0 blurrier).", 0x620, Kind::F32, &[c("-2", -2.0), c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested(Page::Textures, "pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.", 0x584, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "lod_scale", "Object detail distance", "Distance scale of object detail.", 0x524, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Detail, "grass_lod", "Grass detail distance", "Distance scale of grass detail.", 0x518, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Detail, "small_cull_threshold", "Small object cull size", "Size under which small objects are not drawn.", 0x55c, Kind::F32, &[c("0", 0.0), c("0.5", 0.5), c("1", 1.0), c("2", 2.0), c("4", 4.0)], When::Now),
    untested(Page::Detail, "tessellation", "Tessellation", "Tessellation level.", 0x4d0, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "tree_quality", "Tree quality", "Quality of trees.", 0x5c8, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "tree_tessellation_enabled", "Tree tessellation", "Tessellation of trees.", 0x5cc, Kind::Bool, SWITCH, When::Now),
    untested(Page::Detail, "imposter_quality", "Imposter quality", "Quality of imposters (flat stand-ins for distant objects).", 0x5d0, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "vehicle_lod_bias", "Vehicle detail bias", "Detail bias of vehicles.", 0x5d4, Kind::F32, &[c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested(Page::Detail, "vehicle_hd_count", "High-detail vehicles", "Vehicles in high detail at once.", 0x5dc, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0)], When::Now),
    untested(Page::Detail, "fur_display_quality", "Fur display quality", "Quality of fur.", 0x514, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "hair_gpu_memory_budget", "Hair memory budget", "Memory budget of hair on the card.", 0x51c, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "hair_simulation_quality", "Hair simulation quality", "Quality of the hair simulation.", 0x520, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "decal_quality", "Decal quality", "Quality of decals.", 0x500, Kind::I32, QUALITY, When::Now),
    untested(Page::Detail, "deepsurface_quality", "Deep surface quality", "Quality of deep surfaces (snow, mud, sand that deforms).", 0x508, Kind::I32, QUALITY, When::Reset),
    untested(Page::Detail, "damage_models_enabled", "Damage models", "Damage models of vehicles and objects.", 0x4fc, Kind::Bool, SWITCH, When::Now),
    untested(Page::Detail, "particle_quality", "Particle quality", "Quality of particles.", 0x4c0, Kind::I32, QUALITY, When::Now),
    untested(Page::Water, "water_quality", "Water quality", "Quality of water.", 0x4dc, Kind::I32, QUALITY, When::Now),
    untested(Page::Water, "water_lighting_quality", "Water lighting quality", "Quality of the lighting of water.", 0x5ec, Kind::I32, QUALITY, When::Reset),
    untested(Page::Water, "water_reflection_res_x", "Water reflection width", "Width of the water reflection.", 0x5f0, Kind::I32, &[c("256", 256.0), c("512", 512.0), c("1024", 1024.0), c("2048", 2048.0)], When::Now),
    untested(Page::Water, "water_reflection_res_y", "Water reflection height", "Height of the water reflection.", 0x5f4, Kind::I32, &[c("128", 128.0), c("256", 256.0), c("512", 512.0), c("1024", 1024.0)], When::Now),
    untested(Page::Water, "water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.", 0x5f8, Kind::Bool, SWITCH, When::Now),
    untested(Page::Water, "water_simulation_quality", "Water simulation quality", "Quality of the water simulation.", 0x604, Kind::I32, QUALITY, When::Reset),
    untested(Page::Water, "water_surface_wave_sim_quality", "Water wave simulation", "Quality of the water surface wave simulation.", 0x608, Kind::I32, QUALITY, When::Now),
    untested(Page::Water, "water_tessellation_quality", "Water tessellation", "Tessellation of water.", 0x60c, Kind::I32, QUALITY, When::Now),
    untested(Page::RayTracing, "bvh_quality", "Ray-tracing structure quality", "Quality of the ray-tracing structures.", 0x4f8, Kind::I32, QUALITY, When::Now),
    untested(Page::RayTracing, "rt_directional_shadows", "Ray-traced sun shadows", "Ray-traced shadows of the sun. Medium at least: Low draws blocky tiles.", 0x588, Kind::I32, &[c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)], When::Now),
    untested(Page::RayTracing, "rt_local_shadows", "Ray-traced local shadows", "Ray-traced shadows of local lights.", 0x58c, Kind::I32, QUALITY, When::Now),
    untested(Page::RayTracing, "rt_lod_light_shadows", "Ray-traced distant lights", "Ray-traced shadows of distant lights.", 0x590, Kind::Bool, SWITCH, When::Now),
    untested(Page::RayTracing, "rt_dynamic_shadows", "Ray-traced moving shadows", "Ray-traced shadows of moving objects.", 0x591, Kind::Bool, SWITCH, When::Now),
    untested(Page::Engine, "desired_fps", "Desired frame rate", "A frame rate the title keeps beside the cap; no reader of it was found.", 0x49c, Kind::U32, &[c("30", 30.0), c("40", 40.0), c("60", 60.0)], When::Now),
    untested(Page::Engine, "graphics_quality_preset", "Graphics quality preset", "The title's graphics preset number; no reader of it was found.", 0x4ac, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested(Page::Engine, "async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.", 0x4f0, Kind::Bool, SWITCH, When::Now),
    untested(Page::Engine, "transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.", 0x5c4, Kind::Bool, SWITCH, When::Now),
    untested(Page::Engine, "vrs_enabled", "Variable-rate shading", "Variable-rate shading.", 0x619, Kind::Bool, SWITCH, When::Now),
    untested(Page::Engine, "map_msaa", "Map multisampling", "Multisampling of the map.", 0x618, Kind::Bool, SWITCH, When::Now),
    untested(Page::Engine, "sharpen_intensity", "Sharpening strength (adv.)", "A second sharpening strength, of the advanced part; no reader of it was found.", 0x5b4, Kind::F32, &[c("0", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.25", 1.25), c("1.5", 1.5), c("2", 2.0)], When::Now),
];

/// The share of the title's people and cars FPS mode keeps. Parked cars go
/// first: they are drawn like any other and a street misses them least.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsFactors {
    pub people: f32,
    pub traffic: f32,
    pub parked: f32,
}

/// What FPS mode's `custom` takes from the player's sliders, as parts of 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FpsCustom {
    distance: f64,
    people: f32,
    traffic: f32,
    parked: f32,
}

/// The sliders' variables, read with `read`: a percentage, `on`'s own where one is not set.
pub fn fps_custom(read: impl Fn(&str) -> Option<String>) -> FpsCustom {
    let part = |name: &str, least: u32, start: u32| {
        let asked = read(name).and_then(|v| v.trim().trim_end_matches('%').parse::<u32>().ok());
        f64::from(asked.unwrap_or(start).clamp(least, 100)) / 100.0
    };
    FpsCustom {
        distance: part("LNX_FPS_DISTANCE", 50, 80),
        people: part("LNX_FPS_PEOPLE", 10, 60) as f32,
        traffic: part("LNX_FPS_TRAFFIC", 10, 55) as f32,
        parked: part("LNX_FPS_PARKED", 10, 40) as f32,
    }
}

/// `LNX_FPS_MODE` as asked: `1` on, `2` max, `3` custom.
fn fps_level(asked: Option<&str>) -> Option<u8> {
    match asked.map(str::trim) {
        Some("1") => Some(1),
        Some("2") => Some(2),
        Some("3") => Some(3),
        _ => None,
    }
}

/// People and cars under FPS mode, `None` while it is off.
pub fn fps_factors(asked: Option<&str>, custom: FpsCustom) -> Option<FpsFactors> {
    Some(match fps_level(asked)? {
        1 => FpsFactors { people: 0.6, traffic: 0.55, parked: 0.4 },
        3 => FpsFactors { people: custom.people, traffic: custom.traffic, parked: custom.parked },
        _ => FpsFactors { people: 0.35, traffic: 0.35, parked: 0.2 },
    })
}

/// The draw distance `key` under FPS mode, from `base` (what is chosen, else
/// the title's own): 80 % of it when on, 65 % at max. Object detail is not
/// taken below half, where far things start to pop.
pub fn fps_distance(asked: Option<&str>, key: &str, base: f64, custom: FpsCustom) -> Option<f64> {
    let share = match fps_level(asked)? {
        1 => 0.8,
        2 => 0.65,
        _ => custom.distance,
    };
    match key {
        "lod_scale" => Some((base * share).max(base.min(0.5))),
        "grass_lod" => Some(base * share),
        _ => None,
    }
}

/// The value FPS mode gives the title's option `key`, while the settings file
/// leaves it at default. Max also takes work off the graphics card.
pub fn fps_option(asked: Option<&str>, key: &str) -> Option<f64> {
    let max = fps_level(asked)? == 2;
    match key {
        "local_shadow_quality" | "reflection_quality" | "mirror_quality" => Some(0.0),
        "small_cull_threshold" => Some(if max { 2.0 } else { 1.0 }),
        "volumetrics_quality" | "volumetrics_lighting_quality" | "tessellation" | "tree_tessellation_enabled" if max => Some(0.0),
        _ => None,
    }
}

#[cfg(test)]
mod fps_tests {
    use super::{Target, fps_custom};
    use super::{FpsFactors, SETTINGS, fps_distance, fps_factors, fps_option};

    #[test]
    fn fps_mode_follows_the_switch() {
        assert_eq!(fps_factors(None, fps_custom(|_| None)), None);
        assert_eq!(fps_factors(Some("0"), fps_custom(|_| None)), None);
        assert_eq!(fps_factors(Some("1"), fps_custom(|_| None)), Some(FpsFactors { people: 0.6, traffic: 0.55, parked: 0.4 }));
        assert_eq!(fps_factors(Some(" 2 "), fps_custom(|_| None)), Some(FpsFactors { people: 0.35, traffic: 0.35, parked: 0.2 }));
    }

    #[test]
    fn fps_mode_takes_a_share_of_the_draw_distances() {
        assert_eq!(fps_distance(Some("1"), "lod_scale", 1.0, fps_custom(|_| None)), Some(0.8));
        assert_eq!(fps_distance(Some("1"), "grass_lod", 1.0, fps_custom(|_| None)), Some(0.8));
        assert_eq!(fps_distance(Some("2"), "lod_scale", 1.0, fps_custom(|_| None)), Some(0.65));
        // Of what was chosen, not in place of it.
        assert_eq!(fps_distance(Some("1"), "lod_scale", 2.0, fps_custom(|_| None)), Some(1.6));
        // Object detail is not taken below half, nor raised where it is already lower.
        assert_eq!(fps_distance(Some("2"), "lod_scale", 0.6, fps_custom(|_| None)), Some(0.5));
        assert_eq!(fps_distance(Some("2"), "lod_scale", 0.25, fps_custom(|_| None)), Some(0.25));
        assert_eq!(fps_distance(None, "lod_scale", 1.0, fps_custom(|_| None)), None);
        assert_eq!(fps_distance(Some("1"), "tree_quality", 1.0, fps_custom(|_| None)), None);
    }

    #[test]
    fn max_also_saves_graphics_card_work() {
        assert_eq!(fps_option(None, "mirror_quality"), None);
        assert_eq!(fps_option(Some("1"), "mirror_quality"), Some(0.0));
        assert_eq!(fps_option(Some("1"), "small_cull_threshold"), Some(1.0));
        assert_eq!(fps_option(Some("2"), "small_cull_threshold"), Some(2.0));
        for key in ["volumetrics_quality", "volumetrics_lighting_quality", "tessellation", "tree_tessellation_enabled"] {
            assert!(SETTINGS.iter().any(|s| s.key == key), "there is no option {key}");
            assert_eq!(fps_option(Some("1"), key), None, "{key}");
            assert_eq!(fps_option(Some("2"), key), Some(0.0), "{key}");
        }
    }

    #[test]
    fn fps_mode_is_on_unless_turned_off() {
        let s = SETTINGS.iter().find(|s| s.key == "fps_mode").unwrap();
        let super::Target::Switch(_, _, from) = s.target else { panic!("not a switch") };
        assert_eq!(from, "on");
    }

    #[test]
    fn custom_takes_the_players_amounts_and_starts_like_on() {
        let none = |_: &str| None;
        let start = fps_custom(none);
        assert_eq!(fps_factors(Some("3"), start), fps_factors(Some("1"), start));
        assert_eq!(fps_distance(Some("3"), "lod_scale", 1.0, start), Some(0.8));
        for key in ["local_shadow_quality", "small_cull_threshold", "tessellation"] {
            assert_eq!(fps_option(Some("3"), key), fps_option(Some("1"), key), "{key}");
        }
        let mine = fps_custom(|name| {
            Some(match name { "LNX_FPS_DISTANCE" => "70", "LNX_FPS_TRAFFIC" => "100", "LNX_FPS_PARKED" => "25%", "LNX_FPS_PEOPLE" => "1000", _ => return None }.to_owned())
        });
        assert_eq!(fps_factors(Some("3"), mine), Some(FpsFactors { people: 1.0, traffic: 1.0, parked: 0.25 }));
        assert_eq!(fps_distance(Some("3"), "grass_lod", 2.0, mine), Some(1.4));
        assert_eq!(fps_factors(Some("1"), mine), fps_factors(Some("1"), start), "on takes no amounts of the player's");
    }

    #[test]
    fn custom_amounts_are_sliders_in_the_settings() {
        for (key, var, shown) in [("fps_distance", "LNX_FPS_DISTANCE", "80%"), ("fps_traffic", "LNX_FPS_TRAFFIC", "55%"), ("fps_parked", "LNX_FPS_PARKED", "40%"), ("fps_people", "LNX_FPS_PEOPLE", "60%")] {
            let s = SETTINGS.iter().find(|s| s.key == key).expect(key);
            let Target::Switch(of, values, from) = s.target else { panic!("{key}") };
            assert_eq!((of, from), (var, shown));
            // Over 40 choices are drawn as a slider, in F10 and in the launcher.
            assert!(s.choices.len() > 40, "{key}");
            for (i, choice) in s.choices.iter().enumerate() {
                assert_eq!((choice.value as usize, format!("{}%", values[i])), (i, choice.text.to_owned()), "{key}");
            }
        }
    }
}

#[cfg(test)]
mod dlss_model_tests {
    use super::{SETTINGS, Target};

    #[test]
    fn the_dlss_model_is_auto_unless_picked_and_old_picks_keep_their_meaning() {
        let s = SETTINGS.iter().find(|s| s.key == "dlss_model").unwrap();
        let Target::Switch(var, values, from) = s.target else { panic!("not a switch") };
        assert_eq!((var, from), ("LARP_DLSS_PRESET", "auto"));
        // A pick is saved as its number: these four must stay what they were.
        for (text, number) in [("M", 0), ("K", 1), ("J", 2), ("L", 3), ("auto", 4)] {
            let choice = s.choices.iter().find(|c| c.text == text).unwrap();
            assert_eq!(choice.value as usize, number, "{text}");
            assert_eq!(values[number], text);
        }
        assert_eq!(s.choices[0].text, "auto", "offered first");
    }
}
