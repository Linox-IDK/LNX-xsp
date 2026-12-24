//! The options by what a player looks for: the categories of the launcher
//! and of the menu over the game. Apart from [`Page`], which is the section
//! of the file an option is written to and so stays as it is.

use super::{Page, Setting};

/// A category, in the order shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Display,
    Upscaling,
    Performance,
    Memory,
    Effects,
    Lighting,
    Shadows,
    RayTracing,
    Textures,
    World,
    Water,
    Controls,
    Interface,
    Fixes,
}

/// Options shown elsewhere than their section of the file says.
const MOVED: &[(Group, &[&str])] = &[
    (Group::Display, &["hdr", "hdr_paper_white", "hdr_peak", "hdr_full_frame", "hdr_black_floor", "fov"]),
    (
        Group::Upscaling,
        &["reflex", "reflex_limit", "frame_pacing", "even_pacing", "frame_warp", "scaling_mode", "taa", "fg_dilated", "fg_jittered", "manual_mip_bias"],
    ),
    (Group::Performance, &["graphics", "speckle_filter"]),
    (
        Group::Memory,
        &[
            "texture_detail", "texture_cache", "memory_saver", "save_vram", "heap_ahead", "kept_mips", "memory_preset",
            "fix_residency_tiers", "fix_dynamic_vram", "fix_kept_tiers", "fix_stream_follow", "fix_tex_pack",
        ],
    ),
    (
        Group::Effects,
        &[
            "lens_flare", "less_bloom", "aim_vignette", "no_vignette", "depth_of_field", "dark_edges", "heat_haze", "luma_sharpen",
            "vibrance", "motion_blur", "motion_blur_limit", "motion_blur_scale", "sharpen_intensity",
        ],
    ),
    (Group::RayTracing, &["ray_tracing", "raw_reflections", "rt_fast_trace", "rt_struct_cache"]),
    (Group::Textures, &["anisotropic_filtering"]),
    (Group::Interface, &["key_icons", "intro_video"]),
    (Group::Fixes, &["weather_fix"]),
];

impl Group {
    pub const ALL: [Group; 14] = [
        Group::Display,
        Group::Upscaling,
        Group::Performance,
        Group::Memory,
        Group::Effects,
        Group::Lighting,
        Group::Shadows,
        Group::RayTracing,
        Group::Textures,
        Group::World,
        Group::Water,
        Group::Controls,
        Group::Interface,
        Group::Fixes,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Group::Display => "Display",
            Group::Upscaling => "Upscaling & frames",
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
            assert!(SETTINGS.iter().any(|s| Group::of(s) == g), "{g:?} is empty");
        }
    }

    #[test]
    fn options_kept_in_mixed_sections_of_the_file_go_where_a_player_looks() {
        let of = |key: &str| Group::of(SETTINGS.iter().find(|s| s.key == key).unwrap());
        assert_eq!(of("reflex"), Group::Upscaling);
        assert_eq!(of("texture_detail"), Group::Memory);
        assert_eq!(of("motion_blur"), Group::Effects);
        assert_eq!(of("ray_tracing"), Group::RayTracing);
        assert_eq!(of("anisotropic_filtering"), Group::Textures);
        assert_eq!(of("frame_pacing"), Group::Upscaling);
        assert_eq!(of("raw_reflections"), Group::RayTracing);
        assert_eq!(of("hdr_peak"), Group::Display);
        assert_eq!(of("compile_threads"), Group::Performance);
        assert_eq!(of("menu_language"), Group::Interface);
        assert_eq!(of("fix_save_newest"), Group::Fixes);
    }

    #[test]
    fn every_key_named_here_is_an_option() {
        for key in MOVED.iter().flat_map(|(_, keys)| keys.iter()) {
            assert!(SETTINGS.iter().any(|s| s.key == *key), "no option {key}");
        }
    }
}
