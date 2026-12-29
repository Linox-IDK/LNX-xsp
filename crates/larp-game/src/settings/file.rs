//! The settings file: an ini of `key = value` lines under `[section]`
//! headers, with `;` or `#` comments. Kept as its lines, so that a value
//! changed from the menu replaces its one line and every comment stays.
//!
//! Shared by the menu over the game (`larp_hle::settings`) and the launcher
//! (`launcher/app`), so that both read and write the file the same way.

use std::path::Path;

use super::{Page, SETTINGS, Setting, When};

/// Options that are no more. A file may still have them: they are left there
/// and do nothing, without a word in the log.
pub const RETIRED: &[&str] = &["menu_color"];

/// The settings file, as its lines.
pub struct File {
    lines: Vec<String>,
}

/// One `key = value` line: its number (from 1), the key and the value,
/// trimmed, without an inline comment.
pub struct Entry<'a> {
    pub line: usize,
    pub key: &'a str,
    pub value: &'a str,
}

/// A line's key and value, if it is a `key = value` line.
fn entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = t.split_once('=')?;
    let value = value.split([';', '#']).next().unwrap_or("");
    Some((key.trim(), value.trim()))
}

/// A `key = value` line's inline comment, from its `;` or `#` on (what
/// [`entry`] leaves out of the value), trailing spaces left out.
fn inline_comment(line: &str) -> Option<&str> {
    let (_, value) = line.split_once('=')?;
    let at = value.find([';', '#'])?;
    Some(value[at..].trim_end())
}

/// The section a page's options are in.
pub fn section(page: Page) -> &'static str {
    match page {
        Page::Controls => "controls",
        Page::Extras => "extras",
        Page::Misc => "misc",
        Page::Settings => "settings",
        Page::Keybinds => "keybinds",
        Page::Picture => "picture",
        Page::Upscaling => "upscaling",
        Page::Fixes => "lnx_fixes",
        Page::Shadows => "shadows",
        Page::Lighting => "lighting",
        Page::Textures => "textures",
        Page::Detail => "detail",
        Page::Water => "water",
        Page::RayTracing => "ray_tracing",
        Page::Engine => "engine",
    }
}

impl File {
    pub fn parse(text: &str) -> File {
        // A byte order mark (an editor's "UTF-8 with BOM") would otherwise
        // stay on the first line and hide its key, as `controls.ini` skips it.
        File {
            lines: text.trim_start_matches('\u{FEFF}').lines().map(str::to_owned).collect(),
        }
    }

    /// Lines that are not entries, comments, blank or a section header.
    pub fn strays(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            let t = l.trim();
            let plain = t.is_empty()
                || t.starts_with([';', '#'])
                || (t.starts_with('[') && t.ends_with(']'));
            (!plain && entry(l).is_none()).then_some(i + 1)
        })
    }

    pub fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.lines.iter().enumerate().filter_map(|(i, l)| {
            entry(l).map(|(key, value)| Entry {
                line: i + 1,
                key,
                value,
            })
        })
    }

    /// `key = value` in place of the key's last line; a key the file does
    /// not have goes at the end of its section, a section it does not have
    /// at the end of the file. The replaced line's inline comment stays
    /// after the new value.
    pub fn set(&mut self, key: &str, value: &str, page: Page) {
        let line = format!("{key} = {value}");
        if let Some(i) = self
            .lines
            .iter()
            .rposition(|l| entry(l).is_some_and(|(k, _)| k == key))
        {
            self.lines[i] = match inline_comment(&self.lines[i]) {
                Some(comment) => format!("{line} {comment}"),
                None => line,
            };
            return;
        }
        let header = format!("[{}]", section(page));
        match self.lines.iter().position(|l| l.trim() == header) {
            Some(start) => {
                // After the section's last entry, or its header.
                let end = self.lines[start + 1..]
                    .iter()
                    .position(|l| l.trim().starts_with('['))
                    .map_or(self.lines.len(), |n| start + 1 + n);
                let after = (start + 1..end)
                    .rev()
                    .find(|&i| entry(&self.lines[i]).is_some())
                    .unwrap_or(start);
                self.lines.insert(after + 1, line);
            }
            None => {
                self.lines.push(String::new());
                self.lines.push(header);
                self.lines.push(line);
            }
        }
    }

    pub fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }
}

/// Writes the file's text, through a new file put in its place.
pub fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// The values an option takes, for its comment and for a warning.
pub fn values(setting: &Setting) -> String {
    let numbers: Vec<Option<i64>> = setting
        .choices
        .iter()
        .map(|c| c.text.parse::<i64>().ok().filter(|&n| n as f64 == c.value))
        .collect();
    let consecutive = numbers.len() > 4
        && numbers.iter().all(Option::is_some)
        && numbers
            .windows(2)
            .all(|w| w[1].unwrap() == w[0].unwrap() + 1);
    if consecutive {
        return format!(
            "default, {} to {}",
            setting.choices[0].text,
            setting.choices[setting.choices.len() - 1].text
        );
    }
    let mut out = String::from("default");
    for c in setting.choices {
        out.push_str(", ");
        out.push_str(c.text);
    }
    out
}

/// When a change takes effect, as the file's comments and the menu say it.
pub fn when(when: When) -> String {
    match when {
        When::Now => "Takes effect at once.".into(),
        When::Reset => "Takes effect at once: the title makes its renderer's resources again.".into(),
        When::Start(why) => format!("Takes effect at the next start ({why})."),
    }
}

/// The file as it is written when there is none: every option at its
/// default, which leaves the title's own values.
pub fn default_text() -> String {
    let mut out = String::from(
        "; The compatibility layer's settings for this title: the title's graphics settings, which the
; console build has no menu for, and the layer's own options.
;
; `default` leaves the title's own value (the layer's, for one of the layer's options): with every key at
; default this file changes nothing. The menu over the game (F10) shows the same options and writes
; each change here at once, keeping these comments. An environment variable that sets the same thing
; (each option's comment names it) wins over this file. Unknown keys and values not listed are
; reported in the log and ignored.
",
    );
    for page in [
        Page::Picture,
        Page::Upscaling,
        Page::Controls,
        Page::Extras,
        Page::Misc,
        Page::Settings,
        Page::Fixes,
        Page::Shadows,
        Page::Lighting,
        Page::Textures,
        Page::Detail,
        Page::Water,
        Page::RayTracing,
        Page::Engine,
    ] {
        out.push('\n');
        match page {
            Page::Controls => out.push_str("; Keyboard, controller and driving.\n"),
            Page::Extras => out.push_str("; Off unless turned on here; read at the next start.\n"),
            Page::Misc => out.push_str("; Other things; read at the next start.
"),
            Page::Keybinds => {}
            Page::Settings => out.push_str("; Looks of the menu and panels.\n"),
            Page::Picture => out.push_str("; Settings whose effect was read in the title's code.\n"),
            Page::Upscaling => out.push_str("; Upscaler, frame generation and DLSS 5.\n"),
            Page::Fixes => out.push_str(
                "; LNX-xsp fixes: default keeps what bin\\extra-env.txt says; on or off here wins over it. Read at\n\
                 ; the next start.\n",
            ),
            Page::Shadows => out.push_str(
                "; The game's own settings from here on, by what they change. Read by the game; their effect on\n\
                 ; this host is not confirmed for every one. Quality levels: low, medium, high, ultra.\n; Shadows.\n",
            ),
            Page::Lighting => out.push_str("; Lighting, volumetrics and reflections.\n"),
            Page::Textures => out.push_str("; Textures and their detail distances.\n"),
            Page::Detail => out.push_str("; Object, tree, hair and vehicle detail.\n"),
            Page::Water => out.push_str("; Water.\n"),
            Page::RayTracing => out.push_str("; Ray tracing.\n"),
            Page::Engine => out.push_str("; The game's engine switches.\n"),
        }
        out.push_str(&format!("[{}]\n", section(page)));
        for s in SETTINGS.iter().filter(|s| s.page == page && !s.at_launch()) {
            out.push('\n');
            out.push_str(&format!("; {}. {}\n", s.label, s.about));
            let mut tail = format!("Values: {}. {}", values(s), when(s.when));
            if let Some(var) = s.env {
                tail.push_str(&format!(" {var} wins over it."));
            }
            out.push_str(&format!("; {tail}\n"));
            let value = GIMZZY.iter().find(|g| g.0 == s.key).map_or("default", |g| g.1);
            out.push_str(&format!("{} = {value}\n", s.key));
        }
    }
    out
}

/// GIMZZY's own F10 choices: what a new settings.ini starts with. A file
/// that exists is left as it is.
const GIMZZY: &[(&str, &str)] = &[
    ("frame_rate", "60"),
    ("frame_generation", "2x"),
    ("reflex", "on"),
    ("motion_blur", "off"),
    ("motion_blur_scale", "0.25"),
    ("fullscreen", "on"),
    ("mfg_unlocker", "on"),
    ("vehicle_camera", "off"),
    ("speckle_filter", "on"),
    ("ray_tracing", "full"),
    ("key_icons", "playstation"),
    ("desired_fps", "60"),
    ("intro_video", "off"),
    ("no_vignette", "on"),
    // V4.5: the developer's own settings.
    ("upscaler_mode", "quality"),
    ("upscaler_sharpening", "0.3"),
    ("texture_cache", "6gb"),
    ("aim_vignette", "off"),
    ("reflex_limit", "off"),
    ("even_pacing", "on"),
    ("memory_saver", "on"),
    ("global_illumination_quality", "high"),
    ("graphics_quality_preset", "0"),
    ("lighting_quality", "medium"),
    ("lod_scale", "1"),
    ("tex_lod_scale_lod", "4"),
    ("rt_local_shadows", "high"),
    ("rt_lod_light_shadows", "on"),
    ("rt_dynamic_shadows", "off"),
    ("shadow_soft_shadows", "low"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("manual_mip_bias", "-1"),
    // V4.5.2
    ("dlss_mfg_unlock", "off"),
    ("first_person", "off"),
    ("mouse_capture", "off"),
    ("menu_background", "picture"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retired_option_is_no_setting_and_stays_in_the_file() {
        for key in RETIRED {
            assert!(SETTINGS.iter().all(|s| s.key != *key), "{key}");
            assert!(!default_text().contains(key), "{key}");
        }
        let mut file = File::parse("[settings]\nmenu_color = purple\nmenu_background = dark\n");
        file.set("menu_background", "picture", Page::Settings);
        assert_eq!(file.text(), "[settings]\nmenu_color = purple\nmenu_background = picture\n");
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_first_line() {
        // Notepad's "UTF-8 with BOM" and PowerShell 5's `-Encoding UTF8`
        // start the file with U+FEFF.
        let file = File::parse("\u{FEFF}upscaler = fsr ; comment\n[picture]\nreflex = on\n");
        let entries: Vec<(&str, &str)> = file.entries().map(|e| (e.key, e.value)).collect();
        assert_eq!(entries, [("upscaler", "fsr"), ("reflex", "on")]);
        assert_eq!(file.strays().count(), 0);

        let commented = File::parse("\u{FEFF}; The settings\n[picture]\n");
        assert_eq!(commented.strays().count(), 0);
    }

    #[test]
    fn a_value_changed_from_the_menu_keeps_its_lines_comment() {
        let mut file = File::parse("[picture]\nupscaler = fsr ; best on my card\nreflex = on # boost stutters\nsharpening = 0.5\n");
        file.set("upscaler", "dlss", Page::Picture);
        file.set("reflex", "off", Page::Picture);
        file.set("sharpening", "0.2", Page::Picture);
        assert_eq!(
            file.text(),
            "[picture]\nupscaler = dlss ; best on my card\nreflex = off # boost stutters\nsharpening = 0.2\n"
        );
        let entries: Vec<(&str, &str)> = file.entries().map(|e| (e.key, e.value)).collect();
        assert_eq!(entries, [("upscaler", "dlss"), ("reflex", "off"), ("sharpening", "0.2")]);
    }

    #[test]
    fn a_file_saved_as_ansi_keeps_its_values_when_the_menu_changes_one() {
        // `load` reads a file that is not UTF-8 as `from_utf8_lossy` does: a comment's "caf\xe9".
        let text = String::from_utf8_lossy(b"; caf\xe9\r\n[picture]\r\nupscaler = fsr\r\nreflex = on\r\n");
        let mut file = File::parse(&text);
        file.set("reflex", "off", Page::Picture);
        assert_eq!(file.text(), "; caf\u{FFFD}\n[picture]\nupscaler = fsr\nreflex = off\n");
    }
}
