//! The options by what a player looks for: a few places, each with a few
//! categories, the same in the launcher and in the menu over the game. Apart
//! from [`Page`], which is the section of the file an option is written to
//! and so stays as it is.

use super::{Page, Setting};

/// A place of the settings, in the order shown. The first has the options
/// most players change ([`MOST_USED`]), each of which is in its category too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Basics,
    Picture,
    Detail,
    Speed,
    Controls,
    Fixes,
}

impl Place {
    pub const ALL: [Place; 6] = [Place::Basics, Place::Picture, Place::Detail, Place::Speed, Place::Controls, Place::Fixes];

    pub const fn name(self) -> &'static str {
        match self {
            Place::Basics => "Basics",
            Place::Picture => "Picture",
            Place::Detail => "World & light",
            Place::Speed => "Speed & memory",
            Place::Controls => "Controls",
            Place::Fixes => "Fixes",
        }
    }

    /// The accent beside the name, which says it all without it.
    pub const fn kanji(self) -> &'static str {
        match self {
            Place::Basics => "\u{8981}",
            Place::Picture => "\u{753B}",
            Place::Detail => "\u{5149}",
            Place::Speed => "\u{901F}",
            Place::Controls => "\u{64CD}",
            Place::Fixes => "\u{76F4}",
        }
    }
}

/// The options most players change, first things first.
pub const MOST_USED: &[&str] = &[
    "upscaler", "upscaler_mode", "frame_rate", "frame_generation", "graphics", "texture_detail", "directional_shadow_quality", "ray_tracing",
    "reflex", "fov", "hdr", "motion_blur", "vehicle_camera", "menu_language",
];

/// What stands first in its category; the rest follows as the file has it.
const FIRST: &[&str] = &[
    "resolution", "frame_rate", "fullscreen", "fov", "gamma", "hdr", // the screen
    "frame_generation", "frame_generator", "reflex", "reflex_limit", // frames
    "depth_of_field", "motion_blur", // effects
    "ray_tracing", "anisotropic_filtering", "graphics", "fps_mode", // the picture's cost
    "texture_detail", "memory_preset", // the card's memory
    "vehicle_camera", "first_person", "menu_language", "game_language", // the player's own
];

/// A category, in the order shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Display,
    Upscaling,
    Frames,
    Effects,
    Lighting,
    Shadows,
    RayTracing,
    Textures,
    World,
    Water,
    Performance,
    Memory,
    Controls,
    Interface,
    Fixes,
}

/// Options shown elsewhere than their section of the file says.
const MOVED: &[(Group, &[&str])] = &[
    (Group::Display, &["hdr", "hdr_paper_white", "hdr_peak", "hdr_full_frame", "hdr_black_floor", "fov"]),
    (
        Group::Frames,
        &[
            "frame_generation", "frame_generator", "mfg_unlocker", "dlss_mfg_unlock", "reflex", "reflex_limit", "anti_lag", "frame_pacing", "even_pacing",
            "frame_warp", "fg_dilated", "fg_jittered",
        ],
    ),
    (Group::Upscaling, &["scaling_mode", "taa", "manual_mip_bias"]),
    (Group::Performance, &["graphics", "speckle_filter"]),
    (
        Group::Memory,
        &[
            "texture_detail", "texture_cache", "memory_saver", "save_vram", "vram_fit", "heap_ahead", "kept_mips", "memory_preset",
            "fix_residency_tiers", "fix_dynamic_vram", "fix_kept_tiers", "fix_stream_follow", "stream_back", "fix_tex_pack",
        ],
    ),
    (
        Group::Effects,
        &[
            "lens_flare", "less_bloom", "aim_vignette", "no_vignette", "depth_of_field", "dark_edges", "heat_haze", "luma_sharpen",
            "vibrance", "motion_blur", "motion_blur_limit", "motion_blur_scale", "sharpen_intensity", "fix_phone_photo", "fix_phone_light",
        ],
    ),
    (Group::RayTracing, &["ray_tracing", "raw_reflections", "rt_fast_trace", "rt_struct_cache"]),
    (Group::Textures, &["anisotropic_filtering", "speed_textures"]),
    (Group::Shadows, &["full_sun_shadows"]),
    (Group::Lighting, &["steady_light", "steady_glass"]),
    (Group::Interface, &["key_icons", "intro_video"]),
    (Group::Water, &["fix_water_glass"]),
    (Group::Fixes, &["weather_fix"]),
];

impl Group {
    pub const ALL: [Group; 15] = [
        Group::Display,
        Group::Upscaling,
        Group::Frames,
        Group::Effects,
        Group::Lighting,
        Group::Shadows,
        Group::RayTracing,
        Group::Textures,
        Group::World,
        Group::Water,
        Group::Performance,
        Group::Memory,
        Group::Controls,
        Group::Interface,
        Group::Fixes,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Group::Display => "Screen & HDR",
            Group::Upscaling => "Upscaling",
            Group::Frames => "Frames & delay",
            Group::Performance => "Performance",
            Group::Memory => "Video memory",
            Group::Effects => "Picture effects",
            Group::Lighting => "Lighting",
            Group::Shadows => "Shadows",
            Group::RayTracing => "Ray tracing",
            Group::Textures => "Textures",
            Group::World => "World detail",
            Group::Water => "Water",
            Group::Controls => "Controls",
            Group::Interface => "Menu & language",
            Group::Fixes => "Fixes",
        }
    }

    /// What is in it, for one who does not know where to look.
    pub const fn about(self) -> &'static str {
        match self {
            Group::Display => "Frame cap, field of view, brightness, HDR",
            Group::Upscaling => "DLSS, FSR, XeSS, sharpening",
            Group::Frames => "Frame generation, Reflex, pacing",
            Group::Effects => "Blur, bloom, vignette, sharpness, colour",
            Group::Lighting => "Global light, fog, reflections, mirrors",
            Group::Shadows => "Sun, lamps, grass, softness",
            Group::RayTracing => "Reflections and shadows by ray",
            Group::Textures => "Sharpness near and far",
            Group::World => "Distance, trees, hair, particles",
            Group::Water => "Waves and reflections",
            Group::Performance => "Presets, processor, shader building",
            Group::Memory => "Texture detail, for 8 to 12 GB cards",
            Group::Controls => "Driving camera, controller, first person",
            Group::Interface => "Languages, button icons, background",
            Group::Fixes => "For bugs: leave them unless told",
        }
    }

    /// The place the category is in.
    pub const fn place(self) -> Place {
        match self {
            Group::Display | Group::Upscaling | Group::Frames | Group::Effects => Place::Picture,
            Group::Lighting | Group::Shadows | Group::RayTracing | Group::Textures | Group::World | Group::Water => Place::Detail,
            Group::Performance | Group::Memory => Place::Speed,
            Group::Controls | Group::Interface => Place::Controls,
            Group::Fixes => Place::Fixes,
        }
    }

    /// Where an option stands in its category: sorted by this, and for the same in the file's order.
    pub fn rank(s: &Setting) -> usize {
        FIRST.iter().position(|k| *k == s.key).unwrap_or(FIRST.len())
    }

    /// The category an option is shown in.
    pub fn of(s: &Setting) -> Group {
        if let Some((group, _)) = MOVED.iter().find(|(_, keys)| keys.contains(&s.key)) {
            return *group;
        }
        match s.page {
            Page::Picture => Group::Display,
            Page::Upscaling => Group::Upscaling,
            Page::Extras | Page::Misc | Page::Engine => Group::Performance,
            Page::Lighting => Group::Lighting,
            Page::Shadows => Group::Shadows,
            Page::RayTracing => Group::RayTracing,
            Page::Textures => Group::Textures,
            Page::Detail => Group::World,
            Page::Water => Group::Water,
            Page::Controls | Page::Keybinds => Group::Controls,
            Page::Settings => Group::Interface,
            Page::Fixes => Group::Fixes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::SETTINGS;
    use super::*;

    #[test]
    fn every_category_has_a_name_and_an_option() {
        for g in Group::ALL {
            assert!(!g.name().is_empty(), "{g:?} has no name");
            assert!(!g.about().is_empty(), "{g:?} says nothing of itself");
            assert!(SETTINGS.iter().any(|s| Group::of(s) == g), "{g:?} is empty");
        }
        // The categories come place by place, so that going through them all goes through each place once.
        let order: Vec<usize> = Group::ALL.iter().map(|g| Place::ALL.iter().position(|p| *p == g.place()).unwrap()).collect();
        assert!(order.is_sorted(), "{order:?}");
        for p in &Place::ALL[1..] {
            assert!(Group::ALL.iter().any(|g| g.place() == *p), "{p:?} is empty");
        }
    }

    #[test]
    fn dlss5_layers_is_an_upscaling_option_that_starts_at_one() {
        let s = SETTINGS.iter().find(|s| s.key == "dlss_neural_layers").expect("no layers option");
        assert_eq!(Group::of(s), Group::Upscaling);
        assert_eq!(s.choices.iter().map(|c| c.text).collect::<Vec<_>>(), ["1", "2", "3"]);
        assert!(matches!(s.target, super::super::Target::Switch("LNX_DLSS_NR_LAYERS", ["1", "2", "3"], "extra-env.txt")));
    }

    #[test]
    fn our_own_switches_have_a_row_that_keeps_their_default() {
        for (key, var, group, default) in [
            ("full_sun_shadows", "LNX_FULL_SHADOWS", Group::Shadows, "off"),
            ("steady_light", "LNX_STEADY_LIGHT", Group::Lighting, "off"),
            ("steady_glass", "LNX_STEADY_GLASS", Group::Lighting, "off"),
            ("speed_textures", "LNX_SPEED_TEXTURES", Group::Textures, "on"),
            ("stream_back", "LNX_STREAM_BACK", Group::Memory, "on"),
            ("fix_small_apart", "LNX_SMALL_APART", Group::Fixes, "on"),
            ("anti_lag", "LNX_ANTILAG", Group::Frames, "off"),
        ] {
            let s = SETTINGS.iter().find(|s| s.key == key).unwrap_or_else(|| panic!("no option {key}"));
            assert_eq!(Group::of(s), group, "{key}");
            let super::super::Target::Switch(of, values, shown) = s.target else { panic!("{key} is no switch") };
            assert_eq!((of, values, shown), (var, &["0", "1"][..], default), "{key}");
            assert_eq!(s.choices.iter().map(|c| c.text).collect::<Vec<_>>(), ["off", "on"], "{key}");
        }
    }

    #[test]
    fn no_cap_is_the_most_the_title_takes() {
        let s = SETTINGS.iter().find(|s| s.key == "frame_rate").unwrap();
        for text in ["no cap", "NO CAP", "1000"] {
            let pick = super::super::parse(s, text).flatten().unwrap_or_else(|| panic!("{text} is no choice"));
            assert_eq!(s.choices[pick].value, super::super::NO_CAP, "{text}");
        }
        // 0 is not one: the title's clock would step by the display's refresh.
        assert!(super::super::parse(s, "0").is_none());
    }

    #[test]
    fn a_new_settings_file_caps_at_60() {
        let text = super::super::file::default_text();
        assert!(text.contains("\nframe_rate = 60\n"), "a new file does not say 60");
    }

    #[test]
    fn options_kept_in_mixed_sections_of_the_file_go_where_a_player_looks() {
        let of = |key: &str| Group::of(SETTINGS.iter().find(|s| s.key == key).unwrap());
        assert_eq!(of("reflex"), Group::Frames);
        assert_eq!(of("texture_detail"), Group::Memory);
        assert_eq!(of("motion_blur"), Group::Effects);
        assert_eq!(of("ray_tracing"), Group::RayTracing);
        assert_eq!(of("anisotropic_filtering"), Group::Textures);
        assert_eq!(of("frame_pacing"), Group::Frames);
        assert_eq!(of("upscaler"), Group::Upscaling);
        assert_eq!(of("raw_reflections"), Group::RayTracing);
        assert_eq!(of("hdr_peak"), Group::Display);
        assert_eq!(of("compile_threads"), Group::Performance);
        assert_eq!(of("menu_language"), Group::Interface);
        assert_eq!(of("fix_save_newest"), Group::Fixes);
        assert_eq!(of("fix_busy_scenes"), Group::Fixes);
        assert_eq!(of("fix_water_glass"), Group::Water);
        assert_eq!(of("fix_phone_photo"), Group::Effects);
    }

    #[test]
    fn every_key_named_here_is_an_option() {
        for key in MOVED.iter().flat_map(|(_, keys)| keys.iter()).chain(MOST_USED).chain(FIRST) {
            assert!(SETTINGS.iter().any(|s| s.key == *key), "no option {key}");
        }
    }
}
