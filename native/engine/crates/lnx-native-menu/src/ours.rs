//! LNX-xsp's own settings menu (F10) over this engine's rows: that engine's places, categories, names and look (`crates/larp-game`, `settings/groups.rs`;
//! `crates/larp-gpu`, `overlay/page.rs`), and under them what this engine has. A row is one of [`crate::rows`], whatever menu shows it: it has the value this
//! engine reads, and a change goes where F1's goes. What does nothing here has no row.
use lnx_core::i18n::{self, text as t};
use lnx_game::settings::SETTINGS;
use lnx_menu::settings::{Hit, Tone};
use lnx_native_game::settings as native;
use lnx_native_ours::named::groups::{Group, Place};
use lnx_native_ours::overlay::page::{self, ABOUT_FROM, HEIGHT, LABEL_SIZE, LIST, VALUE, VISIBLE, WHEN_TO, WIDTH};
use lnx_native_ours::overlay::{self, Face, Ink, Panel, cut, tr};

use crate::menu::{Act, Menu, Mouse};
use crate::rows::{Item, Own, Section, Tab, every_row, tabs as theirs};
use crate::usual::{FOLDS, STARTS};
use crate::view;

/// How a page is called.
#[derive(Clone, Copy)]
enum Name {
    /// The most used.
    Most,
    /// One of that engine's categories.
    Of(Group),
    /// One it has not: its name and what is in it.
    Text(&'static str, &'static str),
    /// What a search finds.
    Search,
}

struct Page {
    place: Option<Place>,
    name: Name,
    /// The rows as the pages of F1 name them (`usual::LAYOUT`); `~`: an option of this engine alone, by its key.
    rows: &'static [&'static str],
}

impl Page {
    const fn of(group: Group, rows: &'static [&'static str]) -> Page {
        Page { place: Some(group.place()), name: Name::Of(group), rows }
    }

    const fn text(place: Place, name: &'static str, about: &'static str, rows: &'static [&'static str]) -> Page {
        Page { place: Some(place), name: Name::Text(name, about), rows }
    }
}

/// The pages in the order they are gone through. What F1 has and none of these names is at the end of the performance page.
const PAGES: &[Page] = &[
    Page {
        place: Some(Place::Basics),
        name: Name::Most,
        rows: &[
            "*recommend", "+graphics_preset", "upscaler", "upscaler_mode", "frame_rate", "frame_generation", "texture_detail", "directional_shadow_quality",
            "+ray_tracing", "reflex", "~third_person_fov", "hdr", "motion_blur", "first_person", "language", "*restart",
        ],
    },
    Page::of(
        Group::Display,
        &[
            "resolution", "frame_rate", "+display_mode", "+vsync", "+stretch", "sync_interval", "~third_person_fov", "~third_person_vehicle_fov", "exposure", "gamma",
            "hdr", "hdr_brightness", "hdr_peak_brightness", "hdr_black_level", "hdr_paper_white", "hud_placement", "hud_scale",
        ],
    ),
    Page::of(
        Group::Upscaling,
        &[
            "upscaler", "upscaler_mode", "upscaler_sharpening", "~upscaler_sharpener", "+dlss_preset", "dlss_rr", "+rr_preset", "fsr_rr", "~fsr4_int8", "neural_rendering",
            ">look.fold.neural.label", "scaling_mode", "taa",
        ],
    ),
    Page::of(
        Group::Frames,
        &[
            "frame_generation", "frame_generator", "+mfg_unlocker", "+fg_backend", "~total_frame_rate", "~stay_under_screen", "reflex", "~anti_lag", "frame_pacer", "frame_warp",
            "frame_warp_reach",
        ],
    ),
    Page::of(
        Group::Effects,
        &[
            "depth_of_field", "motion_blur", "motion_blur_scale", "motion_blur_limit", "no_vignette", "effect_vignettes", "~lens_flare", "~less_bloom", "heat_haze", "no_letterbox",
            "sharpen_intensity", "lens_flares_screen_res_div_exponent",
        ],
    ),
    Page::text(
        Place::Picture,
        "Colours",
        "Ready-made looks, contrast, tint, grain",
        &[
            "*look", "*compare", "*look_reset", "color_contrast", "color_saturation", "color_warmth", "~shadow_lift", "color_clarity", "color_sharpness", "color_grain",
            "color_vignette", "color_cine", "color_two_strip", "color_tint_strength", "color_tint", "color_split", "color_shadow_tint", "color_light_tint",
            "color_neutral_greys",
        ],
    ),
    Page::of(
        Group::Lighting,
        &[
            "lighting_quality", "global_illumination_quality", "reflection_quality", "full_reflections", "reflection_sparkles", "volumetrics_quality", "+fog_filter",
            "volumetrics_lighting_quality", "volumetrics_raymarch_resolution_unclamped", "mirror_quality", "ssro_sample_count", "subsurface_scatter_quality",
            "alpha_transmission", "timecycle_quality",
        ],
    ),
    Page::of(
        Group::Shadows,
        &[
            "directional_shadow_quality", "~full_sun_shadows", "local_shadow_quality", "directional_screen_space_shadow_quality", "shadow_soft_shadows", "shadow_long_shadows",
            "shadow_grass_shadows", "shadow_particle_shadows", "shadow_alpha_shadow_quality", "shadow_alpha_tinted_shadows", "world_height_shadow_quality",
        ],
    ),
    Page::of(
        Group::RayTracing,
        &[
            "+ray_tracing", "+path_tracing", "raw_reflections", "rt_directional_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows", "bvh_quality",
        ],
    ),
    Page::of(
        Group::Textures,
        &[
            "texture_sharpness", "sharp_at_speed", "anisotropic_16", "texture_quality", "texture_streaming_quality", "texture_upgrades_a_frame", "texture_level_bias",
            "texture_distance_all", "texture_distance_buildings", "texture_distance_objects", "texture_distance_hd_models", "texture_distance_lone_hd",
            "texture_distance_high_mat", "texture_distance_medium_mat", "texture_distance_low_mat", "texture_distance_distant", "texture_distance_far_1",
            "texture_distance_far_2", "texture_distance_far_3", "texture_distance_far_4", "decoration_texture_shift", "people_texture_limit",
            "people_props_texture_limit", "vehicle_texture_limit", "weapon_texture_limit", "pom_quality", "decal_quality",
        ],
    ),
    Page::of(
        Group::World,
        &[
            "~draw_distance", "object_detail_distance", "grass_lod", "tree_quality", "particle_quality", "crowd_density", "traffic_density", "~car_detail_distance",
            "~weather", "vehicle_lod_bias", "vehicle_hd_count", "small_cull_threshold", "tessellation", "tree_tessellation_enabled", "imposter_quality",
            "hair_simulation_quality", "fur_display_quality", "deepsurface_quality", "damage_models_enabled",
            "map_msaa",
        ],
    ),
    Page::of(
        Group::Water,
        &[
            "water_quality", "+water_filter", "water_lighting_quality", "water_reflection_res_x", "water_reflection_res_y", "water_reflection_ssr",
            "water_simulation_quality", "water_surface_wave_sim_quality", "water_tessellation_quality",
        ],
    ),
    Page::of(
        Group::Performance,
        &["*recommend", "+graphics_preset", "*console", "+cores", "+advisor", "graphics_quality_preset", "async_compute_enabled", "transfer_queues_enabled", "vrs_enabled", "desired_fps"],
    ),
    Page::of(Group::Memory, &["texture_detail", "+stream_budget", "+card_budget", "nvapi_cvv", "hair_gpu_memory_budget"]),
    Page::text(
        Place::Controls,
        "Camera & mouse",
        "First person, sensitivity, driving",
        &[
            "first_person", "first_person_fov", "~first_person_vehicle_fov", "+vehicle_auto_center", "+sensitivity", "+invert_y", "+wheel_invert", "*keyboard_driving",
            "+gas_rise_ms",
        ],
    ),
    Page::text(
        Place::Controls,
        "Keybinds",
        "Keyboard and mouse",
        &[
            "*layout", "=move_up", "=move_down", "=move_left", "=move_right", "=sprint", "=jump", "=crouch", "=walk", "=reload", "=shoot_key", "=aim_key", "=weapon_wheel",
            "=cover", "=focus", "=interact", "=enter_vehicle", "=look_behind", "=handbrake", "=horn", "=radio_wheel", "=headlights", ">look.section.aircraft", "=menu",
            "=view", "=dpad_up", "=dpad_down", "=dpad_left", "=dpad_right", "=left_stick_drag", "=right_stick_drag", "=right_stick_mouse", "=menu_key", "=panel_key",
            "=first_person_key", "*key_reset",
        ],
    ),
    Page::text(
        Place::Controls,
        "Controller",
        "Vibration, triggers, lights, touchpad",
        &[
            "+controls", "+prompts", "+ds_connection", "+ds_vibration", "+ds_haptics", "+ds_haptics_boost", "+ds_triggers", "+ds_trigger_strength", "+ds_trigger_aim",
            "+ds_trigger_shoot", "+ds_trigger_brake", "+ds_trigger_gas", "+ds_speed_limiter", "+ds_stiffness", "+ds_speaker", "+ds_speaker_volume", "+ds_phone",
            "+ds_police_radio", "+ds_mute_button", "+ds_lightbar", "+ds_light_lead_two", "+ds_light_lead_one", "+ds_stars", "+ds_touchpad", "+ds_touch_speed",
            "+ds_touch_invert", ">look.fold.swipes.label", "+sc_haptics", "+sc_gyro",
        ],
    ),
    Page::text(
        Place::Controls,
        "Controller buttons",
        "What each button does instead",
        &[">look.section.pad_foot", ">look.section.pad_drive", ">look.section.pad_boat", ">look.section.pad_fly", ">look.section.pad_edge"],
    ),
    Page::of(
        Group::Interface,
        &[
            "language", "*background", "*menu_size", "*menu_opacity", "*see", "perf_alerts", "+skip_intro", "quiet_behind", "~block_sticky_keys",
            "+steadier_sound", "*export", "*import", "*restart",
        ],
    ),
    Page { place: None, name: Name::Search, rows: &[] },
];
const SEARCH: usize = PAGES.len() - 1;
/// As long as a search may be.
const FIND_MOST: usize = 24;
/// Where what no page names goes.
const REST: Group = Group::Performance;

/// The same setting under two names: this engine's row, and that engine's option. (One of the same key needs no line.)
const SAME: &[(&str, &str)] = &[
    ("anisotropic_16", "anisotropic_filtering"),
    ("+dlss_preset", "dlss_model"),
    ("neural_rendering", "dlss_neural_rendering"),
    ("+display_mode", "fullscreen"),
    ("+skip_intro", "intro_video"),
    ("+prompts", "key_icons"),
    ("language", "menu_language"),
    ("*background", "menu_background"),
    ("+mfg_unlocker", "mfg_unlocker"),
    ("+ds_triggers", "ds_triggers"),
    ("+ds_lightbar", "ds_lightbar"),
    ("+ray_tracing", "ray_tracing"),
    ("hdr_peak_brightness", "hdr_peak"),
    ("hdr_black_level", "hdr_black_floor"),
    ("hdr_paper_white", "hdr_paper_white"),
    ("frame_pacer", "frame_pacing"),
    ("object_detail_distance", "lod_scale"),
    ("~third_person_fov", "fov"),
    ("~lens_flare", "lens_flare"),
    ("sharp_at_speed", "speed_textures"),
    ("texture_upgrades_a_frame", "max_tex_upgrades_per_frame"),
    ("texture_distance_all", "tex_lod_scale_global"),
    ("texture_distance_high_mat", "tex_lod_scale_mat_high"),
    ("texture_distance_medium_mat", "tex_lod_scale_mat_med"),
    ("texture_distance_low_mat", "tex_lod_scale_mat_low"),
    ("texture_distance_buildings", "tex_lod_scale_buildings"),
    ("texture_distance_objects", "tex_lod_scale_objects"),
    ("texture_distance_hd_models", "tex_lod_scale_hd"),
    ("texture_distance_lone_hd", "tex_lod_scale_orphan_hd"),
    ("texture_distance_distant", "tex_lod_scale_lod"),
    ("texture_distance_far_1", "tex_lod_scale_slod1"),
    ("texture_distance_far_2", "tex_lod_scale_slod2"),
    ("texture_distance_far_3", "tex_lod_scale_slod3"),
    ("texture_distance_far_4", "tex_lod_scale_slod4"),
    ("decoration_texture_shift", "decoration_resolution_shift"),
    ("people_texture_limit", "ped_max_texture_quality"),
    ("people_props_texture_limit", "ped_prop_max_texture_quality"),
    ("vehicle_texture_limit", "vehicle_max_texture_quality"),
    ("weapon_texture_limit", "weapon_max_texture_quality"),
    ("texture_level_bias", "manual_mip_bias"),
];
/// Of those, the ones whose own name says better what they do here: that engine's switch is the other way round, or has other values.
const OWN_NAME: &[&str] = &["+skip_intro", "+display_mode", "~third_person_fov"];

/// The languages that engine has, by their places there, as this one names them.
const LANGUAGES: [&str; overlay::LANGUAGES] = ["en", "fr", "ro", "es", "pt-BR", "de", "it"];
/// The backgrounds of that engine but for a picture, in its order.
pub(crate) const BACKGROUNDS: [&str; 7] = ["dark", "black", "navy", "purple", "green", "red", "gray"];
/// The line of the menu's file that keeps one.
pub(crate) const BACKGROUND: &str = "f10_background";

/// What a click means ([`Panel::hot`]).
const HIT_RESTART: u32 = 0;
const HIT_QUIT: u32 = 1;
const HIT_LESS: u32 = 2;
const HIT_MORE: u32 = 3;
const HIT_FIND: u32 = 4;
const HIT_ANSWER: u32 = 10;
const HIT_PLACE: u32 = 50;
const HIT_TAB: u32 = 100;
const HIT_ROW: u32 = 200;

/// Where the player is in it, besides [`crate::menu::Place`].
#[derive(Default)]
pub(crate) struct At {
    /// What is looked for.
    pub(crate) find: String,
    /// The page before the search.
    before: usize,
    /// A button of the header has the cursor (`quit`, or it begins anew), and whether it was pressed once.
    header: Option<(bool, bool)>,
}

/// How that engine calls a row; none: it has none of the kind, or another name is better here.
fn named(item: Item) -> Option<&'static str> {
    let key = match item {
        Item::Opt(o) => SETTINGS[o].key.to_owned(),
        Item::Start(i) => format!("+{}", STARTS[i].key),
        Item::Mine(i) => format!("~{}", native::SETTINGS[i].key),
        Item::Own(Own::Background) => "*background".to_owned(),
        _ => return None,
    };
    if OWN_NAME.contains(&key.as_str()) {
        return None;
    }
    let theirs = SAME.iter().find(|(own, _)| *own == key).map_or(key.as_str(), |(_, theirs)| theirs);
    lnx_native_ours::named::SETTINGS.iter().find(|s| s.key == theirs).map(|s| s.label)
}

/// Whether that engine's words are there in the language chosen.
fn speaks() -> bool {
    LANGUAGES.contains(&i18n::language())
}

fn label(menu: &Menu, item: Item) -> String {
    if let Some(name) = named(item).filter(|_| speaks()) {
        return tr(name).to_owned();
    }
    let label = view::label(menu, item);
    // (Which of the four a button is of stood over it on F1.)
    let of = |key: &str| ["foot", "drive", "boat", "fly"].iter().find(|of| key.starts_with(&format!("pad_{of}_"))).and_then(|of| i18n::lookup(&format!("look.section.pad_{of}")));
    match item {
        Item::Start(i) => of(STARTS[i].key).map_or(label.clone(), |of| format!("{of}: {label}")),
        _ => label,
    }
}

fn page_name(page: &Page) -> &'static str {
    match page.name {
        Name::Most => tr("Most used"),
        Name::Of(group) => tr(group.name()),
        Name::Text(name, _) => tr(name),
        Name::Search => tr("Search"),
    }
}

fn page_about(page: &Page) -> &'static str {
    match page.name {
        Name::Most => tr("What most players change. Each one is in its own category too."),
        Name::Of(group) => tr(group.about()),
        Name::Text(_, about) => tr(about),
        Name::Search => tr("Type what you look for: shadow, DLSS, memory."),
    }
}

/// The rows of a page, those another keeps in its place.
fn rows_of(page: &Page) -> impl Iterator<Item = Item> {
    page.rows.iter().filter_map(|key| Item::of(key)).flat_map(|item| match item {
        Item::Fold(fold) => FOLDS[fold].2.iter().filter_map(|key| Item::of(key)).collect(),
        item => vec![item],
    })
}

/// Every row F1 has and no page here names.
fn left_over() -> Vec<Item> {
    let named: Vec<Item> = PAGES.iter().flat_map(rows_of).collect();
    let all = theirs(&(0..FOLDS.len()).collect(), |_| false);
    all.iter().flat_map(every_row).filter(|item| !matches!(item, Item::Fold(_)) && !named.contains(item)).collect()
}

/// The pages as the rest of the menu goes through them.
pub(crate) fn tabs(menu: &Menu, hidden: impl Fn(usize) -> bool) -> Vec<Tab> {
    let shown = |item: &Item| item.is_there() && !matches!(item, Item::Opt(o) if hidden(*o)) && !(matches!(item, Item::Mine(i) if menu.engine.mine(native::SETTINGS[*i].key).is_none()));
    let mut tabs: Vec<Tab> = Vec::with_capacity(PAGES.len());
    for page in PAGES {
        let mut items: Vec<Item> = rows_of(page).filter(shown).collect();
        if matches!(page.name, Name::Of(group) if group == REST) {
            items.extend(left_over().into_iter().filter(shown));
        }
        tabs.push(Tab { name: "", sections: vec![Section { title: "", items }] });
    }
    let words: Vec<String> = menu.place.ours.find.split_whitespace().map(str::to_lowercase).collect();
    if menu.place.tab == SEARCH && !words.is_empty() {
        let mut found: Vec<(bool, Item)> = Vec::new();
        // (The first page has the rows of others.)
        for &item in tabs[1..SEARCH].iter().flat_map(|tab| &tab.sections[0].items) {
            let (name, about) = (label(menu, item).to_lowercase(), view::about(menu, item).to_lowercase());
            if words.iter().all(|w| name.contains(w) || about.contains(w)) && !found.iter().any(|f| f.1 == item) {
                found.push((!words.iter().all(|w| name.contains(w)), item));
            }
        }
        // (What has it in its name comes first.)
        found.sort_by_key(|f| f.0);
        tabs[SEARCH].sections[0].items = found.into_iter().map(|f| f.1).collect();
    }
    tabs
}

/// Where a row belongs.
fn path(item: Item) -> Option<String> {
    let page = PAGES[1..].iter().find(|page| rows_of(page).any(|of| of == item))?;
    let (place, name) = (tr(page.place?.name()), page_name(page));
    Some(if place == name { name.to_owned() } else { format!("{place}  \u{203a}  {name}") })
}

/// The panels speak the language of the menu and have its background.
pub(crate) fn dressed(background: Option<&str>) {
    let place = LANGUAGES.iter().position(|tag| *tag == i18n::language()).unwrap_or(0);
    overlay::set_theme(1, place);
    overlay::set_theme(0, background.and_then(|of| BACKGROUNDS.iter().position(|b| *b == of)).unwrap_or(0));
}

/// The menu as it is to be painted, and how solid it is.
pub struct Sheet {
    pub panel: Panel,
    pub solid: f32,
}

impl Menu {
    /// A key went down while the menu is open: what it is depends on whether a word is typed.
    pub fn down(&mut self, vk: u8) {
        if self.place.tab == SEARCH && self.types(vk) {
            return;
        }
        match vk {
            0x26 => self.act(Act::Up),
            0x28 => self.act(Act::Down),
            0x25 => self.act(Act::Left),
            0x27 => self.act(Act::Right),
            0x0D => self.act(Act::Confirm),
            0x1B => self.act(Act::Back),
            0x09 | 0x22 | b'E' => self.act(Act::NextPage),
            0x21 | b'Q' => self.act(Act::PrevPage),
            0x20 => self.act(Act::Reset),
            b'R' => self.act(Act::ResetPage),
            b'F' => self.finds(),
            _ => {}
        }
    }

    /// A letter of what is looked for. (The keys that move are no letters.)
    fn types(&mut self, vk: u8) -> bool {
        if self.place.choosing.is_some() || self.place.review.is_some() {
            return false;
        }
        let find = &mut self.place.ours.find;
        match vk {
            0x08 => _ = find.pop(),
            b' ' | b'0'..=b'9' | b'A'..=b'Z' => {
                if find.len() < FIND_MOST {
                    find.push(char::from(vk.to_ascii_lowercase()));
                }
            }
            0x60..=0x69 => {
                if find.len() < FIND_MOST {
                    find.push(char::from(vk - 0x60 + b'0'));
                }
            }
            _ => return false,
        }
        self.goes_to(SEARCH);
        self.place.row[SEARCH] = 0;
        true
    }

    /// Whether the letters are a word's now, whatever else they are for.
    pub(crate) fn types_a_word(&self) -> bool {
        self.is_ours() && self.place.tab == SEARCH
    }

    fn finds(&mut self) {
        if self.place.tab != SEARCH {
            self.place.ours.before = self.place.tab;
            self.place.ours.find.clear();
        }
        self.goes_to(SEARCH);
    }

    fn goes_to(&mut self, tab: usize) {
        self.place.row.resize(PAGES.len(), 0);
        (self.place.choosing, self.place.note, self.place.ours.header, self.place.ask_reset) = (None, None, None, false);
        (self.place.tab, self.place.from) = (tab, 0);
        self.in_view();
    }

    /// The menu was opened, or closed: out of a search it is where it was before.
    pub(crate) fn ours_turned(&mut self) {
        self.place.ours.header = None;
        if self.place.tab == SEARCH {
            self.place.tab = self.place.ours.before;
        }
        self.in_view();
    }

    /// What of [`Act`] is this menu's own; the rest is every menu's. True: it was.
    pub(crate) fn ours_act(&mut self, act: Act) -> bool {
        if self.place.ask_reset {
            return false;
        }
        let tab = self.place.tab.min(SEARCH);
        self.place.row.resize(PAGES.len(), 0);
        if self.place.choosing.is_some() {
            // (Left and Right step the value on its blade.)
            match act {
                Act::Left => self.act(Act::Up),
                Act::Right => self.act(Act::Down),
                Act::Up | Act::Down | Act::Confirm | Act::Back => return false,
                _ => {}
            }
            return true;
        }
        if let Some((quit, armed)) = self.place.ours.header {
            self.place.ours.header = match act {
                Act::Confirm => {
                    if armed {
                        self.leaves(quit);
                    }
                    Some((quit, true))
                }
                Act::Left | Act::Right => Some((act == Act::Right, false)),
                Act::Up => {
                    self.place.row[tab] = self.count().saturating_sub(1);
                    None
                }
                _ => None,
            };
            self.in_view();
            return true;
        }
        let last = SEARCH - 1;
        match act {
            Act::Up if self.place.row[tab] == 0 => {
                self.place.note = None;
                self.place.ours.header = Some((false, false));
            }
            // (Nothing was found: there is no row to go to.)
            Act::Up | Act::Down | Act::Confirm | Act::Reset | Act::ResetPage if self.count() == 0 => {}
            Act::Left | Act::Right | Act::PrevPage | Act::NextPage if tab == SEARCH => {
                let before = self.place.ours.before;
                self.goes_to(before);
            }
            Act::Left => self.goes_to(if tab == 0 { last } else { tab - 1 }),
            Act::Right => self.goes_to(if tab == last { 0 } else { tab + 1 }),
            Act::PrevPage | Act::NextPage => {
                let places: Vec<Place> = shown_places().collect();
                let at = places.iter().position(|place| Some(*place) == PAGES[tab].place).unwrap_or(0);
                let n = places.len();
                self.goes_to(door(places[(at + if act == Act::NextPage { 1 } else { n - 1 }) % n]));
            }
            Act::Back if tab == SEARCH => {
                let before = self.place.ours.before;
                self.goes_to(before);
            }
            _ => return false,
        }
        true
    }

    fn leaves(&self, quit: bool) {
        if quit { self.engine.quit() } else { self.engine.restart(self.console() == 0) }
    }

    fn count(&self) -> usize {
        self.tabs()[self.place.tab.min(SEARCH)].rows().len()
    }

    /// The list scrolls so far that the cursor is on it.
    pub(crate) fn in_view(&mut self) {
        let (at, rows) = match &self.place.review {
            Some(review) => (review.at(), review.rows()),
            None => (self.place.row.get(self.place.tab).copied().unwrap_or(0), self.count()),
        };
        let at = at.min(rows.saturating_sub(1));
        self.place.from = self.place.from.clamp((at + 1).saturating_sub(VISIBLE), at).min(rows.saturating_sub(VISIBLE));
    }

    /// The mouse on what the panel painted last numbered `on`. Whether something is to be painted anew.
    pub fn mouse_ours(&mut self, what: Mouse, on: Option<u32>) -> bool {
        if crate::share::picking() {
            return false;
        }
        if self.place.review.is_some() {
            let hit = match on {
                Some(HIT_QUIT) => Some(Hit::Close),
                Some(on) if on >= HIT_ROW => Some(Hit::Entry((on - HIT_ROW) as usize + 1)),
                Some(on) if (HIT_ANSWER..HIT_PLACE).contains(&on) => Some(Hit::Button((on - HIT_ANSWER) as usize)),
                _ => None,
            };
            let anew = self.review_mouse(what, hit).unwrap_or(false);
            self.in_view();
            return anew;
        }
        match what {
            Mouse::Move(_) => return false,
            Mouse::Wheel(notches) => {
                if self.place.rebind.is_some() || self.place.ask_reset || self.place.ours.header.is_some() {
                    return false;
                }
                let act = if notches > 0 { Act::Up } else { Act::Down };
                let (tab, last) = (self.place.tab.min(SEARCH), self.count().saturating_sub(1));
                self.place.row.resize(PAGES.len(), 0);
                for _ in 0..notches.unsigned_abs() {
                    let at = self.place.row[tab];
                    // (It stops at either end, and goes to no button.)
                    if self.place.choosing.is_none() && if notches > 0 { at == 0 } else { at >= last } {
                        break;
                    }
                    self.act(act);
                }
                return true;
            }
            Mouse::Click => {}
        }
        let Some(on) = on.filter(|_| self.place.rebind.is_none()) else { return false };
        if self.place.ask_reset {
            self.act(if on == HIT_ANSWER { Act::Confirm } else { Act::Back });
            return true;
        }
        match on {
            HIT_RESTART | HIT_QUIT => {
                let quit = on == HIT_QUIT;
                if self.place.ours.header == Some((quit, true)) {
                    self.leaves(quit);
                }
                (self.place.choosing, self.place.note) = (None, None);
                self.place.ours.header = Some((quit, true));
            }
            HIT_LESS | HIT_MORE => {
                if self.place.choosing.is_some() {
                    self.act(if on == HIT_LESS { Act::Left } else { Act::Right });
                }
            }
            HIT_FIND => self.finds(),
            on if on >= HIT_ROW => {
                let (tab, row) = (self.place.tab.min(SEARCH), (on - HIT_ROW) as usize);
                self.place.row.resize(PAGES.len(), 0);
                self.place.ours.header = None;
                if row >= self.count() {
                    return false;
                }
                if self.place.row[tab] == row {
                    self.place.comparing = self.picked() == Some(Item::Own(Own::Compare));
                    self.act(Act::Confirm);
                } else {
                    (self.place.choosing, self.place.note) = (None, None);
                    self.place.row[tab] = row;
                    self.in_view();
                }
            }
            on if on >= HIT_TAB => self.goes_to(((on - HIT_TAB) as usize).min(SEARCH)),
            on if on >= HIT_PLACE => {
                let to = shown_places().nth((on - HIT_PLACE) as usize).map_or(0, door);
                self.goes_to(to);
            }
            _ => return false,
        }
        true
    }

    /// The menu to be painted, with that engine's look.
    pub fn sheet(&self) -> Sheet {
        let mut p = Panel::new(WIDTH, HEIGHT);
        p.pictured = true;
        page::ground(&mut p);
        p.ground = p.items.len();
        self.head(&mut p);
        if self.place.review.is_some() {
            self.answers(&mut p);
        } else {
            self.options(&mut p);
        }
        Sheet { panel: p, solid: f32::from(self.opacity()) / 100.0 }
    }

    fn head(&self, p: &mut Panel) {
        let at = self.place.ours.header;
        let buttons = [(true, "Click again to quit", "Quit game", HIT_QUIT), (false, "Click again to restart", "Restart now", HIT_RESTART)].map(|(quit, asks, says, hit)| {
            let on = at.is_some_and(|(of, _)| of == quit);
            page::Button { text: tr(if on && at == Some((quit, true)) { asks } else { says }), on, hit }
        });
        let waiting = match self.all_waiting() {
            0 => None,
            1 => Some(t("look.waiting.one").to_owned()),
            n => Some(i18n::format("look.waiting.many", &[&n])),
        };
        page::header(p, "LNX-native", "F10", buttons, waiting.as_deref());
        let tab = self.place.tab.min(SEARCH);
        let reviewed = self.place.review.is_some();
        let places = shown_places().enumerate().map(|(i, place)| page::Place { name: tr(place.name()), kanji: place.kanji(), on: PAGES[tab].place == Some(place), hit: HIT_PLACE + i as u32 });
        page::places(p, places, (tab == SEARCH).then_some(self.place.ours.find.as_str()), HIT_FIND);
        let pages = PAGES.iter().enumerate().filter(|(i, page)| if tab == SEARCH { *i == SEARCH } else { page.place == PAGES[tab].place });
        page::categories(p, pages.map(|(i, page)| page::Category { name: page_name(page), about: page_about(page), on: i == tab, hit: HIT_TAB + i as u32 }));
        if reviewed {
            // (Nothing but an answer counts now.)
            p.hot.clear();
        }
        let (name, at, rows) = match &self.place.review {
            Some(review) => (t("recommend.title"), review.at(), review.rows()),
            None => (page_name(&PAGES[tab]), self.place.row.get(tab).copied().unwrap_or(0), self.count()),
        };
        p.text(LIST[0], page::NAME_AT, name.to_uppercase(), Face::Name, 25.0, Ink::White);
        if rows > VISIBLE {
            p.right(LIST[1], page::NAME_AT, format!("{} / {rows}", at.min(rows - 1) + 1), Face::Body, 15.0, Ink::Dim);
        }
        p.fill([LIST[0], page::NAME_AT + 20.0, LIST[1], page::NAME_AT + 22.0], Ink::Accent);
    }

    fn options(&self, p: &mut Panel) {
        let tab = self.place.tab.min(SEARCH);
        let tabs = self.tabs();
        let rows = tabs[tab].rows();
        let at = self.place.row.get(tab).copied().unwrap_or(0).min(rows.len().saturating_sub(1));
        let top = self.place.from.min(rows.len().saturating_sub(VISIBLE));
        for (slot, (i, &item)) in rows.iter().enumerate().skip(top).take(VISIBLE).enumerate() {
            let selected = i == at && self.place.ours.header.is_none();
            let y = page::list_row(p, slot, HIT_ROW + i as u32, &label(self, item), selected);
            self.shows(p, y, item, selected);
        }
        page::scroll_mark(p, top, rows.len());
        let hints = tr(match () {
            () if self.place.choosing.is_some() => "Left/Right choose     Enter set     Esc cancel",
            () if tab == SEARCH => "Type a word     Up/Down move     Enter change     Esc back",
            () => "Up/Down move     Left/Right category     Tab, LB/RB section     Enter change     F find     Esc close",
        });
        if self.place.ask_reset {
            page::about(p, t("look.reset.title"), &[(t("look.reset.text").to_owned(), Ink::Silver)], hints);
            buttons(p, &[t("look.reset.yes").to_owned(), t("look.reset.no").to_owned()], 0);
            return;
        }
        if let Some((quit, _)) = self.place.ours.header {
            let (name, text) = if quit {
                ("Quit game", "Closes the game. Unsaved progress is lost: save in the game first.")
            } else {
                ("Restart now", "Closes the game and starts it again, for settings that wait for the next start. Unsaved progress is lost: save in the game first.")
            };
            page::about(p, tr(name), &[(tr(text).to_owned(), Ink::Silver)], hints);
            return;
        }
        let Some(&item) = rows.get(at) else {
            let (name, text) = if self.place.ours.find.trim().is_empty() {
                ("Find a setting", "Type a word: it is looked for in every setting's name and explanation.")
            } else {
                ("Nothing found", "No setting matches. Try one word, such as shadow or DLSS.")
            };
            page::about(p, tr(name), &[(tr(text).to_owned(), Ink::Silver)], hints);
            return;
        };
        if matches!(PAGES[tab].name, Name::Most | Name::Search)
            && self.place.choosing.is_none()
            && let Some(path) = path(item)
        {
            p.right(LIST[1] - 20.0, ABOUT_FROM + 8.0, path, Face::Body, 14.0, Ink::Dim);
        }
        page::about(p, &label(self, item), &self.lines(item), hints);
    }

    /// The value of a row, and in the last column what a change of it waits for.
    fn shows(&self, p: &mut Panel, y: f32, item: Item, selected: bool) {
        let room = VALUE[1] - VALUE[0] - 10.0;
        if let Item::Bind(control) = item
            && self.place.rebind == Some(control)
        {
            p.blade([VALUE[0] - 12.0, y - 13.0, VALUE[1], y + 13.0], Ink::Accent);
            p.middle((VALUE[0] - 12.0 + VALUE[1]) / 2.0, y, tr("press a key..."), Face::Strong, LABEL_SIZE, Ink::OnAccent);
            return;
        }
        if let Some((said, _)) = self.fixed(item) {
            p.text(VALUE[0], y, cut(&said, Face::Strong, LABEL_SIZE, room), Face::Strong, LABEL_SIZE, Ink::Wait);
            p.right(WHEN_TO, y, tr("environment"), Face::Body, 14.0, Ink::Wait);
            return;
        }
        let Some(c) = self.choices(item) else {
            let text = view::action(self, item);
            p.text(VALUE[0], y, cut(&text, Face::Strong, LABEL_SIZE, LIST[1] - VALUE[0] - 20.0), Face::Strong, LABEL_SIZE, Ink::White);
            return;
        };
        if let Some(on) = self.place.choosing.filter(|_| selected).and_then(|on| c.list.get(on)) {
            let ink = if self.has(item, on.raw) { None } else { Some(t("look.native.not_yet")) };
            page::changing(p, y, &on.name, [HIT_LESS, HIT_MORE]);
            if let Some(why) = ink {
                p.right(WHEN_TO, y, cut(why, Face::Body, 14.0, WHEN_TO - VALUE[1] - 6.0), Face::Body, 14.0, Ink::Wait);
            }
            return;
        }
        // (What was chosen stands out from what is as it comes; what does nothing as the others stand is as quiet.)
        let set = c.changed() && self.not_here(item).is_none() && view::idle(self, item).is_none();
        let (face, ink) = if set { (Face::Strong, Ink::White) } else { (Face::Body, Ink::Dim) };
        p.text(VALUE[0], y, cut(c.shown(), face, LABEL_SIZE, room), face, LABEL_SIZE, ink);
        if self.waiting(item).is_some() {
            p.right(WHEN_TO, y, cut(tr("next start"), Face::Body, 14.0, WHEN_TO - VALUE[1] - 6.0), Face::Body, 14.0, Ink::Wait);
        }
    }

    /// What is said of a row under the list.
    fn lines(&self, item: Item) -> Vec<(String, Ink)> {
        let of = view::detail(self, item);
        let mut lines: Vec<(String, Ink)> = self.place.note.iter().map(|note| (note.clone(), Ink::Wait)).collect();
        lines.push((of.text, Ink::Silver));
        lines.extend(of.status.into_iter().map(|(text, tone)| (text, if tone == Tone::Warn { Ink::Wait } else { Ink::Dim })));
        if self.waits_for_start(item) == Some(true) && self.waiting(item).is_none() {
            lines.push((t("look.fact.next_start").to_owned(), Ink::Muted));
        }
        if let Some(usual) = self.choices(item).filter(|c| c.changed()).and_then(|c| Some(c.list.get(c.default?)?.name.clone())) {
            lines.push((format!("{}: {usual}", t("look.fact.default")), Ink::Muted));
        }
        lines
    }

    /// What suits this PC, with the answers to it.
    fn answers(&self, p: &mut Panel) {
        let Some(view) = self.review_view() else { return };
        let rows: Vec<_> = view.entries.iter().filter_map(|e| if let lnx_menu::settings::Entry::Setting(s) = e { Some(s) } else { None }).collect();
        let at = view.selected.map(|at| at - 1);
        let top = self.place.from.min(rows.len().saturating_sub(VISIBLE));
        for (slot, (i, row)) in rows.iter().enumerate().skip(top).take(VISIBLE).enumerate() {
            let y = page::list_row(p, slot, HIT_ROW + i as u32, &row.label, at == Some(i));
            p.text(VALUE[0], y, cut(&row.values.join("  \u{203a}  "), Face::Strong, LABEL_SIZE, LIST[1] - VALUE[0] - 20.0), Face::Strong, LABEL_SIZE, Ink::White);
        }
        page::scroll_mark(p, top, rows.len());
        let of = view.detail.unwrap_or_default();
        let mut lines = vec![(of.text, Ink::Silver)];
        lines.extend(of.status.into_iter().map(|(text, tone)| (text, if tone == Tone::Warn { Ink::Wait } else { Ink::Dim })));
        page::about(p, &of.title, &lines, tr("Left/Right choose     Enter set     Esc cancel"));
        let names: Vec<String> = view.buttons.into_iter().map(|(name, _)| name).collect();
        buttons(p, &names, view.button.unwrap_or(0));
    }
}

/// The answers to a question, at the right end over the keys.
fn buttons(p: &mut Panel, names: &[String], on: usize) {
    // (Left of the sheet's slanted edge.)
    let mut right = LIST[1] - 36.0;
    for (i, name) in names.iter().enumerate().rev() {
        let left = right - overlay::measure(name, Face::Strong, 15.0, 0.0) - 44.0;
        p.blade([left, HEIGHT - 64.0, right, HEIGHT - 34.0], if i == on { Ink::Accent } else { Ink::Shade(34) });
        p.middle((left + right) / 2.0, HEIGHT - 49.0, name.clone(), Face::Strong, 15.0, if i == on { Ink::OnAccent } else { Ink::Silver });
        p.hot.push(([left, HEIGHT - 66.0, right, HEIGHT - 32.0], HIT_ANSWER + i as u32));
        right = left - 6.0;
    }
}

/// The places that have a page. (That engine's fixes are for faults of its own.)
fn shown_places() -> impl Iterator<Item = Place> {
    Place::ALL.into_iter().filter(|place| PAGES.iter().any(|page| page.place == Some(*place)))
}

/// The first page of a place.
fn door(place: Place) -> usize {
    PAGES.iter().position(|page| page.place == Some(place)).unwrap_or(0)
}

#[cfg(test)]
#[path = "launcher.rs"]
mod launcher;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use lnx_native_ours::named;

    use super::*;
    use crate::Ours;
    use crate::files::Folder;
    use crate::tests::{Heard, one};

    pub(super) fn menu(at: &Folder, settings: &str) -> (Menu, Heard) {
        std::fs::write(at.0.join("settings.ini"), settings).unwrap();
        let heard = Heard::default();
        let mut menu = Menu::with(&at.0, at.0.join("controls.ini"), Box::new(heard.clone()), Ours { menu: true, figures: true });
        heard.take();
        menu.open();
        (menu, heard)
    }

    fn file(at: &Folder, name: &str) -> String {
        std::fs::read_to_string(at.0.join(name)).unwrap_or_default()
    }

    /// The cursor on a row of the page it belongs to.
    fn on(menu: &mut Menu, key: &str) -> Item {
        let item = Item::of(key).unwrap_or_else(|| panic!("no row {key}"));
        let tabs = menu.tabs();
        let tab = (1..SEARCH).find(|&i| tabs[i].rows().contains(&item)).unwrap_or_else(|| panic!("no page has {key}"));
        menu.goes_to(tab);
        menu.place.row[tab] = tabs[tab].rows().iter().position(|of| *of == item).unwrap();
        menu.in_view();
        item
    }

    fn hit(menu: &Menu, on: u32) -> bool {
        menu.sheet().panel.hot.iter().any(|h| h.1 == on)
    }

    /// Nothing of F1 is lost, nothing stands twice, and nothing is there that does nothing.
    #[test]
    fn every_row_of_f1_that_does_something_has_one_page() {
        let _one = one();
        let at = Folder::new("ours-rows");
        let (menu, _) = menu(&at, "");
        for key in PAGES.iter().flat_map(|page| page.rows) {
            assert!(Item::of(key).is_some(), "no row {key}");
        }
        assert!(left_over().iter().all(|item| !item.is_there()), "a page is to name: {:?}", left_over().into_iter().filter(|i| i.is_there()).map(|i| view::label(&menu, i)).collect::<Vec<_>>());
        let rows: Vec<Item> = menu.tabs()[1..SEARCH].iter().flat_map(Tab::rows).collect();
        assert_eq!(rows.iter().collect::<BTreeSet<_>>().len(), rows.len(), "a row stands twice");
        assert!(rows.iter().all(|item| item.is_there() && !matches!(item, Item::Fold(_))));
        // (What this engine alone has is there where the engine says so, which the one of the tests does not.)
        let f1: BTreeSet<Item> = theirs(&(0..FOLDS.len()).collect(), |_| false).iter().flat_map(every_row).filter(|i| !matches!(i, Item::Fold(_)) && i.is_there()).collect();
        // (F1 has this one only while the frame rate has no limit, too.)
        let now_and_then = Item::of("sync_interval");
        let missing: Vec<_> = f1.iter().filter(|item| !rows.contains(item) && Some(**item) != now_and_then).map(|item| view::label(&menu, *item)).collect();
        assert!(missing.is_empty(), "{missing:?}");
        // The first page has nothing that is not in its own place too, but where it is asked for and what suits this PC.
        assert!(menu.tabs()[0].rows().iter().all(|item| rows.contains(item)));
    }

    #[test]
    fn a_setting_both_engines_have_has_our_name() {
        let _one = one();
        let at = Folder::new("ours-names");
        let (menu, _) = menu(&at, "language = en\n");
        for (own, theirs) in SAME {
            assert!(Item::of(own).is_some(), "no row {own}");
            assert!(named::SETTINGS.iter().any(|s| s.key == *theirs), "that engine has no {theirs}");
        }
        let name = |key: &str| label(&menu, Item::of(key).unwrap());
        assert_eq!([name("+ray_tracing"), name("anisotropic_16"), name("+dlss_preset")], ["Ray tracing", "Anisotropic filtering", "DLSS model"]);
        assert!(name("+pad_foot_l1").contains(':'), "{}", name("+pad_foot_l1"));
        // No two rows of a page are called the same.
        for (tab, page) in menu.tabs().iter().zip(PAGES) {
            let names: Vec<String> = tab.rows().into_iter().map(|item| label(&menu, item)).collect();
            assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len(), "{}: {names:?}", page_name(page));
        }
    }

    /// Rays are on where nobody turned them off here. What the settings say that came from that engine counts for nothing, and the row shows that.
    #[test]
    fn the_ray_tracing_row_is_the_switch_this_engine_goes_by() {
        let _one = one();
        let at = Folder::new("ours-rays");
        let settings = "[lnx_fixes]\nray_tracing = off\nfps_mode = max\n";
        let (mut menu, heard) = menu(&at, settings);
        let rays = on(&mut menu, "+ray_tracing");
        let said = |menu: &Menu| menu.choices(rays).unwrap().shown().to_owned();
        assert_eq!(said(&menu), t("menu.choice.on"));
        let given = |at: &Folder| crate::given(&file(at, "settings.ini"), &file(at, "menu_style.ini"), None, crate::Asked::default()).into_iter().find(|g| g.0 == "ray_tracing").map(|g| g.1);
        assert_eq!(given(&at), Some("hardware"));
        menu.act(Act::Confirm);
        assert_eq!((said(&menu).as_str(), given(&at)), (t("menu.choice.off"), Some("off")));
        assert!(heard.take().contains(&"ray_tracing = off".to_owned()));
        menu.act(Act::Confirm);
        assert_eq!(given(&at), Some("hardware"));
        assert!(!file(&at, "menu_style.ini").contains("ray_tracing = 0") && file(&at, "settings.ini").contains("fps_mode = max"));
        // That engine's own have no row, by no name.
        menu.finds();
        "fps mode".bytes().for_each(|c| menu.down(c.to_ascii_uppercase()));
        assert_eq!(menu.count(), 0);
    }

    #[test]
    fn a_value_is_chosen_and_goes_where_f1_puts_it() {
        let _one = one();
        let at = Folder::new("ours-values");
        let (mut menu, heard) = menu(&at, "");
        on(&mut menu, "texture_detail");
        menu.act(Act::Confirm);
        assert!(menu.place.choosing.is_some() && hit(&menu, HIT_LESS) && hit(&menu, HIT_MORE));
        let was = menu.place.choosing;
        menu.act(Act::Right);
        assert_ne!(menu.place.choosing, was);
        menu.act(Act::Left);
        assert_eq!(menu.place.choosing, was);
        menu.act(Act::Right);
        menu.act(Act::Confirm);
        assert!(menu.place.choosing.is_none() && file(&at, "settings.ini").contains("texture_detail = "), "{}", file(&at, "settings.ini"));
        assert!(heard.take().iter().any(|said| said.starts_with("texture_detail = ")));
        menu.down(0x20);
        assert!(!file(&at, "settings.ini").contains("texture_detail = l"), "{}", file(&at, "settings.ini"));
        // What only this engine has goes to its own file, which it writes itself.
        let flare = on(&mut menu, "~lens_flare");
        assert_eq!(menu.choices(flare).unwrap().shown(), t("menu.choice.on"));
        heard.take();
        menu.act(Act::Confirm);
        assert_eq!(heard.take(), ["mine lens_flare = Some(0)"]);
        on(&mut menu, "*background");
        menu.act(Act::Confirm);
        menu.act(Act::Right);
        menu.act(Act::Confirm);
        assert!(file(&at, "menu_style.ini").contains("f10_background = black"));
    }

    #[test]
    fn every_page_is_gone_to_and_drawn() {
        let _one = one();
        let at = Folder::new("ours-pages");
        let (mut menu, _) = menu(&at, "");
        assert_eq!(menu.functions().menu, 0x79);
        let mut seen = Vec::new();
        for _ in 0..SEARCH {
            menu.act(Act::Right);
            seen.push(menu.place.tab);
            assert!(hit(&menu, HIT_TAB + menu.place.tab as u32) && hit(&menu, HIT_ROW));
        }
        assert_eq!(seen, (1..SEARCH).chain([0]).collect::<Vec<_>>());
        for place in 0..shown_places().count() {
            assert!(menu.mouse_ours(Mouse::Click, Some(HIT_PLACE + place as u32)));
            assert_eq!(PAGES[menu.place.tab].place, shown_places().nth(place));
        }
        menu.act(Act::NextPage);
        assert_eq!(menu.place.tab, 0, "round again");
        // Down every row of the longest page: the cursor stays in view.
        on(&mut menu, "+pad_foot_cross");
        for _ in 0..menu.count() + 3 {
            menu.act(Act::Down);
            let row = menu.place.row[menu.place.tab];
            assert!((menu.place.from..menu.place.from + VISIBLE).contains(&row) && hit(&menu, HIT_ROW + row as u32), "{row} from {}", menu.place.from);
        }
        menu.down(0x1B);
        assert!(!menu.is_open());
    }

    #[test]
    fn a_word_finds_a_setting_and_its_letters_do_nothing_else() {
        let _one = one();
        let at = Folder::new("ours-find");
        let (mut menu, heard) = menu(&at, "language = en\n");
        menu.act(Act::Right);
        menu.down(b'F');
        assert_eq!((menu.place.tab, menu.count()), (SEARCH, 0));
        "REFLEX".bytes().for_each(|vk| menu.down(vk));
        assert_eq!(menu.place.ours.find, "reflex");
        assert_eq!(menu.tabs()[SEARCH].rows()[0], Item::of("reflex").unwrap());
        menu.down(0x08);
        assert_eq!(menu.place.ours.find, "refle");
        assert!(heard.take().is_empty(), "a letter changed something");
        menu.down(0x1B);
        assert!(menu.is_open() && menu.place.tab == 1);
        menu.down(b'F');
        menu.close();
        menu.open();
        assert_eq!(menu.place.tab, 1);
    }

    #[test]
    fn the_buttons_of_the_header_ask_before_they_do_it() {
        let _one = one();
        let at = Folder::new("ours-header");
        let (mut menu, heard) = menu(&at, "");
        menu.act(Act::Up);
        menu.act(Act::Confirm);
        assert!(heard.take().is_empty());
        menu.act(Act::Confirm);
        assert_eq!(heard.take(), ["restart false"]);
        menu.act(Act::Down);
        assert!(menu.place.ours.header.is_none());
        menu.mouse_ours(Mouse::Click, Some(HIT_QUIT));
        menu.mouse_ours(Mouse::Click, Some(HIT_RESTART));
        assert!(heard.take().is_empty(), "another button is another question");
        menu.mouse_ours(Mouse::Click, Some(HIT_RESTART));
        assert_eq!(heard.take(), ["restart false"]);
    }

    #[test]
    fn a_page_goes_back_only_on_a_yes_and_a_key_is_taken() {
        let _one = one();
        let at = Folder::new("ours-page");
        let (mut menu, _) = menu(&at, "motion_blur_scale = 0.5\nwater_quality = high\n");
        on(&mut menu, "motion_blur_scale");
        menu.down(b'R');
        assert!(menu.place.ask_reset && hit(&menu, HIT_ANSWER));
        menu.mouse_ours(Mouse::Click, Some(HIT_ANSWER + 1));
        assert!(!menu.place.ask_reset && file(&at, "settings.ini").contains("motion_blur_scale = 0.5"));
        menu.down(b'R');
        menu.down(0x0D);
        assert!(file(&at, "settings.ini").contains("motion_blur_scale = default") && file(&at, "settings.ini").contains("water_quality = high"), "{}", file(&at, "settings.ini"));
        on(&mut menu, "=horn");
        menu.down(0x0D);
        assert!(menu.waits_for_key());
        menu.key(b'H');
        assert!(!menu.waits_for_key() && file(&at, "controls.ini").contains("horn = H"), "{}", file(&at, "controls.ini"));
    }

    /// For looking at it: `LNX_NATIVE_SHOTS` is the folder.
    #[test]
    fn it_can_be_looked_at_without_the_game() {
        let _one = one();
        let at = Folder::new("ours-shots");
        let (mut menu, _) = menu(&at, "language = en\nupscaler = dlss\nmotion_blur = off\n");
        let folder = std::env::var_os("LNX_NATIVE_SHOTS").map(std::path::PathBuf::from);
        let save = |menu: &Menu, name: &str| {
            let sheet = menu.sheet();
            assert_eq!((sheet.panel.width, sheet.panel.height), (WIDTH, HEIGHT));
            if let Some(folder) = &folder {
                overlay::save_bitmap(&sheet.panel, 1.0, &folder.join(format!("f10-{name}.bmp")));
            }
        };
        save(&menu, "basics");
        for (name, key) in [("ray", "+ray_tracing"), ("keys", "=horn"), ("pad", "+ds_triggers"), ("buttons", "+pad_drive_l1"), ("colours", "*look"), ("interface", "*background")] {
            on(&mut menu, key);
            save(&menu, name);
        }
        on(&mut menu, "upscaler_mode");
        menu.act(Act::Confirm);
        save(&menu, "choosing");
        menu.act(Act::Back);
        menu.down(b'R');
        save(&menu, "asked");
        menu.act(Act::Back);
        menu.finds();
        "SHADOW".bytes().for_each(|vk| menu.down(vk));
        save(&menu, "find");
        menu.goes_to(0);
        menu.act(Act::Confirm);
        assert!(menu.place.review.is_some());
        save(&menu, "suits");
    }
}
