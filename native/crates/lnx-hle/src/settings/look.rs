//! The parts of this file that the native engine takes (by name, in the build scripts of `lnx-native-menu` and `lnx-native-usual`): it is no module
//! of its own. The rest of Mandy's file served only the engine it comes from and is left out here.

/// The options' places: tab, then its sections and their keys. What a player looks for is where they would look for it,
/// the most wanted first; the last page has what puts a fault right and what nobody has checked. No more than eight
/// rows or so to a heading: the rest is under a row that opens it. A key that is not an option is passed over; `*` marks
/// the menu's own rows, `+` a start option, `=` a control's key, `>` a row that opens others ([`FOLDS`]).
const LAYOUT: &[(&str, &[(&str, &[&str])])] = &[
    (
        "look.tab.picture",
        &[
            ("look.section.preset", &["*recommend", "*console", "+graphics_preset"]),
            ("look.section.upscaler", &["upscaler", "upscaler_mode", "upscaler_sharpening", "fsr_rr"]),
            ("look.section.smooth", &["frame_generation", "frame_generator", "frame_rate", "frame_pacer", "reflex"]),
            (
                "look.section.dlss",
                &["+dlss_preset", "dlss_rr", "raw_reflections", "+rr_preset", "neural_rendering", ">look.fold.neural.label"],
            ),
        ],
    ),
    (
        "look.tab.quality",
        &[
            (
                "look.section.detail",
                &["texture_detail", "texture_sharpness", "sharp_at_speed", "anisotropic_16", "object_detail_distance", "grass_lod", "tree_quality", "particle_quality"],
            ),
            (
                "look.section.light",
                &[
                    "directional_shadow_quality", "local_shadow_quality", "lighting_quality", "global_illumination_quality",
                    "reflection_quality", "full_reflections", "reflection_sparkles",
                ],
            ),
            ("look.section.water", &["water_quality", "volumetrics_quality"]),
            (
                "look.section.effects",
                &["motion_blur", "motion_blur_scale", "motion_blur_limit", "depth_of_field", "heat_haze", "no_vignette", "effect_vignettes", "no_letterbox"],
            ),
            ("look.section.streets", &["crowd_density", "traffic_density"]),
        ],
    ),
    (
        "look.tab.colors",
        &[
            ("look.section.style", &["*look", "*compare", "*look_reset"]),
            ("look.section.colors", &["exposure", "gamma", "color_contrast", "color_saturation", "color_warmth"]),
            ("look.section.finish", &["color_clarity", "color_sharpness", "color_grain", "color_vignette"]),
            (
                "look.section.film",
                &[
                    "color_cine", "color_two_strip", "color_tint_strength", "color_tint", "color_split", "color_shadow_tint",
                    "color_light_tint", "color_neutral_greys",
                ],
            ),
        ],
    ),
    (
        "look.tab.display",
        &[
            ("look.section.output", &["resolution", "+display_mode", "+vsync", "+stretch"]),
            ("look.section.hdr", &["hdr", "hdr_brightness", "hdr_peak_brightness", "hdr_black_level", "hdr_paper_white"]),
            ("look.section.wide", &["hud_placement", "hud_scale"]),
            ("look.section.menu", &["language", "*menu_size", "*menu_opacity", "*see", "perf_alerts", "memory_warning"]),
            ("look.section.sound", &["quiet_behind", "+steadier_sound"]),
            ("look.section.settings", &["+skip_intro", "*export", "*import", "*restart"]),
        ],
    ),
    (
        "look.tab.controls",
        &[
            ("look.section.mouse", &["+sensitivity", "+invert_y", "+wheel_invert"]),
            ("look.section.camera", &["first_person", "first_person_fov", "+vehicle_auto_center"]),
            ("look.section.vehicle", &["*keyboard_driving", "+gas_rise_ms"]),
            ("look.section.pad", &["+controls", "+prompts", "+ds_connection"]),
            ("look.section.ds_vibration", &["+ds_vibration", "+ds_haptics", "+ds_haptics_boost"]),
            (
                "look.section.ds_triggers",
                &[
                    "+ds_triggers", "+ds_trigger_strength", "+ds_trigger_aim", "+ds_trigger_shoot", "+ds_trigger_brake",
                    "+ds_trigger_gas", "+ds_stiffness",
                ],
            ),
            (
                "look.section.ds_speaker",
                &["+ds_speaker", "+ds_speaker_volume", "+ds_phone", "+ds_police_radio", "+ds_mute_button"],
            ),
            ("look.section.ds_lights", &["+ds_lightbar", "+ds_light_lead_two", "+ds_light_lead_one", "+ds_stars"]),
            (
                "look.section.touchpad",
                &["+ds_touchpad", "+ds_touch_speed", "+ds_touch_invert", ">look.fold.swipes.label"],
            ),
        ],
    ),
    (
        "look.tab.keys",
        &[
            ("look.section.layout", &["*layout", "*other_keys", "*key_reset"]),
            (
                "look.section.pad_buttons",
                &[
                    ">look.section.pad_foot", ">look.section.pad_drive", ">look.section.pad_boat", ">look.section.pad_fly",
                    ">look.section.pad_edge",
                ],
            ),
            (
                "look.section.on_foot",
                &["=move_up", "=move_down", "=move_left", "=move_right", "=crouch", "=walk", "=sprint", "=reload"],
            ),
            ("look.section.fight", &["=shoot_key", "=aim_key", "=weapon_wheel", "=cover", "=jump", "=focus"]),
            ("look.section.around", &["=interact", "=enter_vehicle", "=look_behind"]),
            (
                "look.section.vehicle",
                &["=handbrake", "=horn", "=radio_wheel", "=headlights", ">look.section.aircraft"],
            ),
            ("look.section.dpad", &["=menu", "=view", "=dpad_up", "=dpad_down", "=dpad_left", "=dpad_right"]),
            ("look.section.puzzle", &["=left_stick_drag", "=right_stick_drag", "=right_stick_mouse"]),
            ("look.section.function_keys", &["=menu_key", "=panel_key", "=first_person_key"]),
        ],
    ),
    // The last tab: also where every option without a place of its own goes.
    (
        "look.tab.advanced",
        &[
            ("look.section.trouble", &["*heap", "+advisor"]),
            ("look.section.memory", &["+stream_budget", "+card_budget", "nvapi_cvv", "+ray_tracing"]),
            ("look.section.generation", &["+fg_backend", "+mfg_unlocker"]),
            ("look.section.warp", &["frame_warp", "frame_warp_reach"]),
            ("look.section.engine", &["scaling_mode", "taa", "sync_interval"]),
            (
                "look.section.untested",
                &[
                    ">look.section.untested_other", ">look.section.untested_shadows", ">look.section.untested_textures",
                    ">look.section.untested_water",
                ],
            ),
        ],
    ),
];

/// The rows that open others: the name of each, what it is for, and the keys of the rows it keeps, as [`LAYOUT`] writes
/// them. (Those of [`UNTESTED`] keep the options that have no place: [`tabs`].)
const FOLDS: &[(&str, &str, &[&str])] = &[
    (
        "look.fold.neural.label",
        "look.fold.neural.about",
        &[
            "neural_intensity", "neural_level", "neural_scale", "neural_style", "neural_tone", "neural_local_tone",
            "neural_structure", "neural_skin", "neural_keep_lights", "neural_auto_mask", "neural_force",
        ],
    ),
    (
        "look.fold.swipes.label",
        "look.fold.swipes.about",
        &[
            "+ds_swipe_up", "+ds_swipe_down", "+ds_swipe_left", "+ds_swipe_right",
            "+ds_swipe_up_hold", "+ds_swipe_down_hold", "+ds_swipe_left_hold", "+ds_swipe_right_hold",
        ],
    ),
    (
        "look.section.aircraft",
        "look.fold.aircraft.about",
        &[
            "=flight_throttle_up", "=flight_throttle_down", "=flight_yaw_left", "=flight_yaw_right",
            "=flight_pitch_down", "=flight_pitch_up", "=flight_roll_left", "=flight_roll_right", "=flight_fire",
            "=flight_gear",
        ],
    ),
    (
        "look.section.pad_foot",
        "look.start.pad_button.about",
        &[
            "+pad_foot_cross", "+pad_foot_circle", "+pad_foot_square", "+pad_foot_triangle",
            "+pad_foot_l1", "+pad_foot_r1", "+pad_foot_l2", "+pad_foot_r2",
            "+pad_foot_l3", "+pad_foot_r3", "+pad_foot_up", "+pad_foot_down",
            "+pad_foot_left", "+pad_foot_right", "+pad_foot_options", "+pad_foot_touchpad",
        ],
    ),
    (
        "look.section.pad_drive",
        "look.start.pad_button.about",
        &[
            "+pad_drive_cross", "+pad_drive_circle", "+pad_drive_square", "+pad_drive_triangle",
            "+pad_drive_l1", "+pad_drive_r1", "+pad_drive_l2", "+pad_drive_r2",
            "+pad_drive_l3", "+pad_drive_r3", "+pad_drive_up", "+pad_drive_down",
            "+pad_drive_left", "+pad_drive_right", "+pad_drive_options", "+pad_drive_touchpad",
        ],
    ),
    (
        "look.section.pad_boat",
        "look.start.pad_button.about",
        &[
            "+pad_boat_cross", "+pad_boat_circle", "+pad_boat_square", "+pad_boat_triangle",
            "+pad_boat_l1", "+pad_boat_r1", "+pad_boat_l2", "+pad_boat_r2",
            "+pad_boat_l3", "+pad_boat_r3", "+pad_boat_up", "+pad_boat_down",
            "+pad_boat_left", "+pad_boat_right", "+pad_boat_options", "+pad_boat_touchpad",
        ],
    ),
    (
        "look.section.pad_fly",
        "look.start.pad_button.about",
        &[
            "+pad_fly_cross", "+pad_fly_circle", "+pad_fly_square", "+pad_fly_triangle",
            "+pad_fly_l1", "+pad_fly_r1", "+pad_fly_l2", "+pad_fly_r2",
            "+pad_fly_l3", "+pad_fly_r3", "+pad_fly_up", "+pad_fly_down",
            "+pad_fly_left", "+pad_fly_right", "+pad_fly_options", "+pad_fly_touchpad",
        ],
    ),
    (
        "look.section.pad_edge",
        "look.fold.edge.about",
        &["+ds_edge_left_paddle", "+ds_edge_right_paddle", "+ds_edge_left_fn", "+ds_edge_right_fn"],
    ),
    (UNTESTED[0], "look.fold.untested.about", &[]),
    (UNTESTED[1], "look.fold.untested.about", &[]),
    (UNTESTED[2], "look.fold.untested.about", &[]),
    (UNTESTED[3], "look.fold.untested.about", &[]),
];

/// The option shown as a value of the console's row (PS5 Pro is the Series X
/// with it), as the launcher shows it.
pub(super) const IN_CONSOLE_ROW: &str = "picture_preset";

/// The rows that keep the options the title reads whose effect here is not
/// checked yet, by what they are of ([`untested_tab`]).
const UNTESTED: [&str; 4] =
    ["look.section.untested_other", "look.section.untested_shadows", "look.section.untested_textures", "look.section.untested_water"];

fn untested_tab(key: &str) -> usize {
    if key.contains("shadow") || key.starts_with("rt_") {
        1
    } else if key.starts_with("water") || key.starts_with("volumetrics") {
        3
    } else if key.starts_with("tex_")
        || key.contains("lod")
        || key.contains("texture")
        || key.contains("mip")
        || key.contains("cull")
        || key.contains("decoration")
        || key == "object_detail_distance"
    {
        2
    } else {
        0
    }
}

/// The rows that do nothing while another is off, and that one, as [`LAYOUT`] writes them.
const NEEDS: &[(&str, &str)] = &[
    ("frame_generator", "frame_generation"),
    ("frame_warp_reach", "frame_warp"),
    ("motion_blur_scale", "motion_blur"),
    ("motion_blur_limit", "motion_blur"),
    ("effect_vignettes", "no_vignette"),
    ("color_tint", "color_tint_strength"),
    ("color_shadow_tint", "color_split"),
    ("color_light_tint", "color_split"),
    ("neural_intensity", "neural_rendering"),
    ("neural_level", "neural_rendering"),
    ("neural_scale", "neural_rendering"),
    ("neural_style", "neural_rendering"),
    ("neural_tone", "neural_rendering"),
    ("neural_local_tone", "neural_rendering"),
    ("neural_structure", "neural_rendering"),
    ("neural_skin", "neural_rendering"),
    ("neural_keep_lights", "neural_rendering"),
    ("neural_force", "neural_rendering"),
    ("neural_auto_mask", "neural_rendering"),
    ("+rr_preset", "dlss_rr"),
    ("raw_reflections", "dlss_rr"),
    ("+gas_rise_ms", "*keyboard_driving"),
    ("+ds_trigger_strength", "+ds_triggers"),
    ("+ds_trigger_aim", "+ds_triggers"),
    ("+ds_trigger_shoot", "+ds_triggers"),
    ("+ds_trigger_brake", "+ds_triggers"),
    ("+ds_trigger_gas", "+ds_triggers"),
    ("+ds_speaker_volume", "+ds_speaker"),
    ("+ds_phone", "+ds_speaker"),
    ("+ds_police_radio", "+ds_speaker"),
    ("+ds_mute_button", "+ds_speaker"),
    ("+ds_touch_speed", "+ds_touchpad"),
    ("+ds_touch_invert", "+ds_touchpad"),
    ("+ds_swipe_up", "+ds_touchpad"),
    ("+ds_swipe_down", "+ds_touchpad"),
    ("+ds_swipe_left", "+ds_touchpad"),
    ("+ds_swipe_right", "+ds_touchpad"),
    ("+ds_swipe_up_hold", "+ds_touchpad"),
    ("+ds_swipe_down_hold", "+ds_touchpad"),
    ("+ds_swipe_left_hold", "+ds_touchpad"),
    ("+ds_swipe_right_hold", "+ds_touchpad"),
];

/// The rows that count with DLSS alone.
const OF_DLSS: [&str; 4] = ["+dlss_preset", "dlss_rr", "neural_rendering", "reflection_sparkles"];

/// The rows that cannot be changed in play, by what stands in the way.
const WHY_LATER: &[(&[&str], &str)] = &[
    (&["resolution"], "look.why.size"),
    (&["hdr"], "look.why.hdr"),
    (&["depth_of_field", "heat_haze"], "look.why.shaders"),
    (&["nvapi_cvv", "card_budget"], "look.why.memory"),
    (&["mfg_unlocker", "fg_backend"], "look.why.nvidia"),
    (&["skip_intro"], "look.why.film"),
];
