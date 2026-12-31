//! How a page of the settings menu is drawn: the header, the places, a place's categories, the list and what is said of the row picked. What the rows
//! are is the menu's (`larp_hle::settings`), or the second engine's (`native/engine/crates/lnx-native-menu`), which has this file too.

use super::{Face, Ink, Item, LEAN, Panel, Wipe, cut, measure, tr, wrap};

/// Options shown at once; the list scrolls past them.
pub const VISIBLE: usize = 10;

/// The panel's size, and its parts: the header, the places with the search
/// beside them, the sheet with the place's categories, the list and what the
/// option under the cursor does, and the picture right of the sheet's slanted
/// edge.
pub const WIDTH: f32 = 1240.0;
pub const HEIGHT: f32 = 720.0;
pub const HEADER: f32 = 56.0;
/// The sheet's edge at its top and at the panel's foot.
pub const EDGE: [f32; 2] = [1196.0, 1196.0 - (HEIGHT - HEADER) * LEAN];
/// The places' row, and the search at its right end.
pub const PLACES: [f32; 2] = [HEADER + 6.0, HEADER + 40.0];
pub const PLACE_SIZE: f32 = 16.0;
pub const FIND: [f32; 2] = [946.0, 1176.0];
/// A place's categories: each its name, and what is in it.
pub const TABS_AT: [f32; 2] = [28.0, 238.0];
pub const TABS_FROM: f32 = 122.0;
pub const TAB_SIZE: f32 = 13.0;
pub const TAB_ROW: f32 = 16.5;
/// Where the page changes: under the places, right of the categories.
pub const SHEET_FROM: f32 = 106.0;
/// The list: its left and right, and where the values and the last column are.
pub const LIST: [f32; 2] = [262.0, 1052.0];
pub const LABEL_AT: f32 = LIST[0] + 18.0;
pub const VALUE: [f32; 2] = [632.0, 912.0];
pub const WHEN_TO: f32 = LIST[1] - 14.0;
pub const NAME_AT: f32 = 132.0;
pub const LIST_FROM: f32 = 164.0;
pub const ROW: f32 = 32.0;
/// What the option does, under the list.
pub const ABOUT_FROM: f32 = LIST_FROM + VISIBLE as f32 * ROW + 14.0;
pub const ABOUT_WIDTH: f32 = 746.0;
pub const ABOUT_SIZE: f32 = 15.0;
pub const ABOUT_ROW: f32 = 19.5;
/// Lines an option may take under its name: there is room for two more, a note and how it stands.
pub const ABOUT_ROWS: usize = 7;
pub const LABEL_SIZE: f32 = 17.0;

/// A place, on a blade while it is the one shown.
pub struct Place<'a> {
    pub name: &'a str,
    pub kanji: &'a str,
    pub on: bool,
    pub hit: u32,
}

/// A category of the place shown.
pub struct Category<'a> {
    pub name: &'a str,
    pub about: &'a str,
    pub on: bool,
    pub hit: u32,
}

/// A button of the header.
pub struct Button<'a> {
    pub text: &'a str,
    pub on: bool,
    pub hit: u32,
}

/// The blade lands on the sheet's own edge. Another place has other categories: it comes in with them.
pub fn wipe_of(change: Option<(bool, bool)>) -> Option<Wipe> {
    change.map(|(forward, place)| Wipe { top: SHEET_FROM, left: if place { 0.0 } else { LIST[0] - 14.0 }, right: EDGE[1], forward })
}

/// The places, and the search beside them: what is looked for, while it is the page shown.
pub fn places<'a>(p: &mut Panel, list: impl IntoIterator<Item = Place<'a>>, find: Option<&str>, find_hit: u32) {
    let [top, bottom] = PLACES;
    let y = (top + bottom) / 2.0;
    let mut x = 14.0;
    for Place { name, kanji, on, hit } in list {
        let right = x + place_wide(name);
        if on {
            p.blade([x, top, right, bottom], Ink::Accent);
        }
        p.text(x + 16.0, y, kanji, Face::Kanji, 14.0, if on { Ink::OnAccent } else { Ink::Muted });
        p.text(x + 38.0, y, name, Face::Strong, PLACE_SIZE, if on { Ink::OnAccent } else { Ink::Silver });
        p.hot.push(([x, top, right, bottom], hit));
        x = right;
    }
    let searching = find.is_some();
    let (key, room) = (FIND[0], FIND[1] - FIND[0] - 30.0);
    p.blade([key, y - 10.0, key + 24.0, y + 10.0], if searching { Ink::Accent } else { Ink::Shade(34) });
    p.middle(key + 12.0, y, "F", Face::Strong, 13.0, if searching { Ink::OnAccent } else { Ink::Silver });
    if let Some(find) = find {
        p.text(key + 32.0, y, format!("{find}|"), Face::Strong, PLACE_SIZE, Ink::White);
    } else {
        p.text(key + 32.0, y, cut(tr("Find a setting"), Face::Body, 15.0, room), Face::Body, 15.0, Ink::Dim);
    }
    p.fill([key + 30.0, bottom - 3.0, FIND[1], bottom - 1.0], if searching { Ink::Accent } else { Ink::Shade(34) });
    p.hot.push(([key, top, FIND[1], bottom], find_hit));
}

/// How wide a place's blade is around its name.
pub fn place_wide(name: &str) -> f32 {
    38.0 + measure(name, Face::Strong, PLACE_SIZE, 0.0) + 22.0
}

/// The categories of the place shown.
pub fn categories<'a>(p: &mut Panel, list: impl IntoIterator<Item = Category<'a>>) {
    let mut top = TABS_FROM;
    for Category { name, about, on, hit } in list {
        let lines = wrap(about, Face::Body, TAB_SIZE, TABS_AT[1] - TABS_AT[0] - 30.0);
        let bottom = top + 34.0 + lines.len() as f32 * TAB_ROW;
        if on {
            let at = [TABS_AT[0], top, TABS_AT[1], bottom];
            p.items.push(Item::Slab { at, lean: [0.0; 2], paint: [(Ink::Accent, 0.55), (Ink::Accent, 0.0)] });
            p.fill([at[0], at[1], at[0] + 4.0, at[3]], Ink::Accent);
        }
        let face = if on { Face::Strong } else { Face::Body };
        p.text(TABS_AT[0] + 18.0, top + 16.0, name, face, LABEL_SIZE, if on { Ink::White } else { Ink::Silver });
        for (n, line) in lines.iter().enumerate() {
            p.text(TABS_AT[0] + 18.0, top + 35.0 + n as f32 * TAB_ROW, line, Face::Body, TAB_SIZE, if on { Ink::Silver } else { Ink::Dim });
        }
        p.hot.push(([TABS_AT[0], top, TABS_AT[1], bottom], hit));
        top = bottom + 8.0;
    }
}

/// The background, and the sheet the text is on.
pub fn ground(p: &mut Panel) {
    let picture = super::pictured();
    let lean = EDGE[0] - EDGE[1];
    let sheet = |right: f32| ([0.0, HEADER, right, HEIGHT], [0.0, lean]);
    if picture.is_none() {
        // Plain and dark beside the sheet, with a breath of the colour and one large accent.
        p.items.push(Item::Slab { at: [600.0, HEADER, WIDTH, HEIGHT], lean: [0.0; 2], paint: [(Ink::Accent, 0.0), (Ink::Accent, 0.22)] });
        p.text(EDGE[1] + 34.0, 540.0, "刃", Face::Kanji, 190.0, Ink::Rgb([92, 26, 40]));
    }
    p.items.push(Item::Slab { at: [0.0, 0.0, WIDTH, HEADER], lean: [0.0; 2], paint: [(Ink::Shade(0), 0.94), (Ink::Shade(0), 0.7)] });
    let (at, lean) = sheet(EDGE[1]);
    p.items.push(Item::Slab { at, lean, paint: [(Ink::Shade(3), 0.96), (Ink::Shade(3), 0.92)] });
    p.items.push(Item::Slab { at: [at[2], at[1], at[2] + 3.0, at[3]], lean: [lean[1]; 2], paint: [(Ink::Accent, 1.0); 2] });
    // The artist's line, above the corner the signature is in.
    if let Some(Some(credit)) = picture {
        let room = WIDTH - EDGE[1] - 70.0;
        let lines = credit.split(" · ").flat_map(|part| wrap(part, Face::Body, 13.0, room)).collect::<Vec<_>>();
        for (i, line) in lines.iter().rev().enumerate() {
            p.right(WIDTH - 14.0, 660.0 - i as f32 * 17.0, line, Face::Body, 13.0, Ink::Silver);
        }
    }
}

/// The name with the cut through it, its version, the buttons (the first at the right end), and what is new.
pub fn header<const N: usize>(p: &mut Panel, name: &str, version: &str, buttons: [Button; N], news: Option<&str>) {
    let y = HEADER / 2.0;
    p.text(28.0, y, name, Face::Name, 25.0, Ink::White);
    let wide = measure(name, Face::Name, 25.0, 0.0);
    p.items.push(Item::Cut { from: [14.0, y + 6.0], to: [44.0 + wide, y - 5.0], thick: 2.6, ink: Ink::Accent });
    let after = 28.0 + wide + 22.0;
    p.text(after, y + 1.0, version, Face::Body, 15.0, Ink::Dim);
    let mut right = WIDTH - 24.0;
    for Button { text, on, hit } in buttons {
        let left = right - measure(text, Face::Strong, 15.0, 0.0) - 44.0;
        p.blade([left, 12.0, right, HEADER - 12.0], if on { Ink::Accent } else { Ink::Shade(28) });
        p.middle((left + right) / 2.0, y, text, Face::Strong, 15.0, if on { Ink::OnAccent } else { Ink::Silver });
        p.hot.push(([left, 8.0, right, HEADER - 8.0], hit));
        right = left - 6.0;
    }
    if let Some(text) = news {
        let from = after + 60.0;
        p.text(from, y + 1.0, cut(text, Face::Strong, 15.0, right - from - 10.0), Face::Strong, 15.0, Ink::Good);
    }
}

/// Which part of a list longer than the panel is shown.
pub fn scroll_mark(p: &mut Panel, top: usize, rows: usize) {
    if rows <= VISIBLE {
        return;
    }
    let tall = VISIBLE as f32 * ROW;
    let at = |row: usize| LIST_FROM + tall * row as f32 / rows as f32;
    p.fill([LIST[1] - 3.0, LIST_FROM, LIST[1], LIST_FROM + tall], Ink::Shade(16));
    p.fill([LIST[1] - 3.0, at(top.min(rows - VISIBLE)), LIST[1], at((top + VISIBLE).min(rows))], Ink::Muted);
}

/// The row at `slot` of the list, with its label; its middle is returned.
pub fn list_row(p: &mut Panel, slot: usize, hit: u32, label: &str, selected: bool) -> f32 {
    let top = LIST_FROM + slot as f32 * ROW;
    let y = top + ROW / 2.0;
    if selected {
        let at = [LIST[0], top + 1.0, LIST[1] - 10.0, top + ROW - 1.0];
        p.items.push(Item::Slab { at, lean: [0.0; 2], paint: [(Ink::Accent, 0.42), (Ink::Accent, 0.06)] });
        p.fill([at[0], at[1], at[0] + 4.0, at[3]], Ink::Accent);
    }
    let (face, ink) = if selected { (Face::Strong, Ink::White) } else { (Face::Body, Ink::Silver) };
    p.text(LABEL_AT, y, cut(label, face, LABEL_SIZE, VALUE[0] - LABEL_AT - 12.0), face, LABEL_SIZE, ink);
    p.hot.push(([LIST[0], top, LIST[1], top + ROW], hit));
    y
}

/// The value being changed on row `y`, on a blade between two marks that step it.
pub fn changing(p: &mut Panel, y: f32, text: &str, [less, more]: [u32; 2]) {
    let [left, right] = [VALUE[0] - 12.0, VALUE[1]];
    let (top, bottom) = (y - 13.0, y + 13.0);
    p.blade([left, top, right, bottom], Ink::Accent);
    p.middle(left + 20.0, y, "<", Face::Strong, 18.0, Ink::OnAccent);
    p.middle(right - 20.0, y, ">", Face::Strong, 18.0, Ink::OnAccent);
    p.middle((left + right) / 2.0, y, cut(text, Face::Strong, LABEL_SIZE, right - left - 84.0), Face::Strong, LABEL_SIZE, Ink::OnAccent);
    p.hot.push(([left, top, left + 44.0, bottom], less));
    p.hot.push(([right - 44.0, top, right, bottom], more));
}

/// The lines under the list: the name of what is on the cursor, then its
/// lines, each in its colour, and the keys at the foot.
pub fn about(p: &mut Panel, name: &str, lines: &[(String, Ink)], hints: &str) {
    p.text(LIST[0], ABOUT_FROM + 8.0, name, Face::Strong, LABEL_SIZE, Ink::White);
    let mut y = ABOUT_FROM + 31.0;
    for (text, ink) in lines {
        for line in wrap(text, Face::Body, ABOUT_SIZE, ABOUT_WIDTH) {
            if y < HEIGHT - 34.0 {
                p.text(LIST[0], y, line, Face::Body, ABOUT_SIZE, *ink);
            }
            y += ABOUT_ROW;
        }
    }
    // The keys: "Enter change     Esc close" as it comes, each pair apart.
    let mut x = TABS_AT[0];
    for pair in hints.split("     ") {
        p.blade([x, HEIGHT - 23.0, x + 8.0, HEIGHT - 13.0], Ink::Accent);
        p.text(x + 14.0, HEIGHT - 18.0, pair, Face::Body, 14.0, Ink::Dim);
        x += 14.0 + measure(pair, Face::Body, 14.0, 0.0) + 24.0;
    }
}
