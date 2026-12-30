use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::common::{Color, Rect};
use crate::components::draw_common::{draw_number, Alignment};
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::framework::graphics::{self, BlendMode};
use crate::game::shared_game_state::{GameDifficulty, MenuCharacter, SharedGameState};
use crate::graphics::font::{Font, SymbolsOwned};
use crate::input::combined_menu_controller::CombinedMenuController;
use crate::menu::save_select_menu::MenuSaveInfo;

pub mod controls_menu;
pub mod coop_menu;
pub mod pause_menu;
pub mod save_select_menu;
pub mod settings_menu;
pub mod touch_customizer;

const MENU_MIN_PADDING: f32 = 30.0;

#[derive(Clone, Debug)]
pub enum ControlMenuData {
    String(String),
    Rect(Rect<u16>),
}

#[allow(dead_code)]
#[derive(Clone)]
pub enum MenuEntry {
    Hidden,
    Title(String, bool, bool),    // text, centered, white
    LongText(String, bool, bool), // text, centered, white
    Active(String),
    DisabledWhite(String),
    Disabled(String),
    Toggle(String, bool),
    Options(String, usize, Vec<String>),
    DescriptiveOptions(String, usize, Vec<String>, Vec<String>),
    OptionsBar(String, f32),
    SaveData(MenuSaveInfo),
    SaveDataSingle(MenuSaveInfo),
    NewSave,
    PlayerSkin,
    Control(String, ControlMenuData),
    Spacer(f64),
}

impl MenuEntry {
    pub fn height(&self) -> f64 {
        match self {
            MenuEntry::Hidden => 0.0,
            MenuEntry::Title(_, _, _) => 16.0,    // individual line
            MenuEntry::LongText(_, _, _) => 16.0, // individual line
            MenuEntry::Active(_) => 16.0,
            MenuEntry::DisabledWhite(_) => 16.0,
            MenuEntry::Disabled(_) => 16.0,
            MenuEntry::Toggle(_, _) => 16.0,
            MenuEntry::Options(_, _, _) => 16.0,
            MenuEntry::DescriptiveOptions(_, _, _, _) => 32.0,
            MenuEntry::OptionsBar(_, _) => 16.0,
            MenuEntry::SaveData(_) => 32.0,
            MenuEntry::SaveDataSingle(_) => 32.0,
            MenuEntry::NewSave => 32.0,
            MenuEntry::PlayerSkin => 24.0,
            MenuEntry::Control(_, _) => 16.0,
            MenuEntry::Spacer(height) => *height,
        }
    }

    pub fn selectable(&self) -> bool {
        match self {
            MenuEntry::Hidden => false,
            MenuEntry::Title(_, _, _) => false,
            MenuEntry::LongText(_, _, _) => false,
            MenuEntry::Active(_) => true,
            MenuEntry::DisabledWhite(_) => false,
            MenuEntry::Disabled(_) => false,
            MenuEntry::Toggle(_, _) => true,
            MenuEntry::Options(_, _, _) => true,
            MenuEntry::DescriptiveOptions(_, _, _, _) => true,
            MenuEntry::OptionsBar(_, _) => true,
            MenuEntry::SaveData(_) => true,
            MenuEntry::SaveDataSingle(_) => true,
            MenuEntry::NewSave => true,
            MenuEntry::PlayerSkin => true,
            MenuEntry::Control(_, _) => true,
            MenuEntry::Spacer(_) => false,
        }
    }
}

pub enum MenuSelectionResult<'a, T: std::cmp::PartialEq> {
    None,
    Canceled,
    Selected(T, &'a mut MenuEntry),
    Left(T, &'a mut MenuEntry, i16),
    Right(T, &'a mut MenuEntry, i16),
}

pub struct Menu<T: std::cmp::PartialEq> {
    pub x: isize,
    pub y: isize,
    pub width: u16,
    pub height: u16,
    pub selected: T,
    pub entries: Vec<(T, MenuEntry)>,
    pub height_overrides: Vec<(T, f64)>,
    anim_num: u16,
    anim_wait: u16,
    custom_cursor: Cell<bool>,
    pub draw_cursor: bool,
    pub non_interactive: bool,
    pub center_options: bool,
    pub symbols: Option<SymbolsOwned>,
    /// Extra vertical offset from touch drag / arrow paging, in canvas pixels.
    touch_scroll: Cell<f32>,
    touch_gesture: Cell<Option<MenuTouchGesture>>,
    /// Entry index currently held by a finger, before the gesture becomes a drag.
    press_highlight: Cell<Option<usize>>,
    /// Entry index and remaining frames of the post-tap release fade.
    tap_flash: Cell<Option<(usize, u8)>>,
    /// UI frame counter from the last time this menu was actively ticked.
    last_active_frame: Cell<Option<u64>>,
    /// Wall-clock timestamp from the last time this menu was actively ticked.
    last_active_at: Cell<Option<Instant>>,
}

const TOUCH_SLOP: f64 = 9.0;
const TAP_FLASH_FRAMES: u8 = 6;
const STALE_FEEDBACK_MS: u64 = 120;
const ARROW_PAGE: f32 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TouchZone {
    Row,
    Left,
    Right,
    UpArrow,
    DownArrow,
}

#[derive(Clone, Copy, Debug)]
struct MenuTouchGesture {
    id: u64,
    start_x: f64,
    start_y: f64,
    last_x: f64,
    last_y: f64,
    pressed: Option<usize>,
    zone: TouchZone,
    dragging: bool,
    horizontal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TouchMenuAction {
    None,
    Select(usize),
    Left(usize),
    Right(usize),
}

impl<T: std::cmp::PartialEq + std::default::Default + Clone> Menu<T> {
    pub fn new(x: isize, y: isize, width: u16, height: u16) -> Menu<T> {
        Menu {
            x,
            y,
            width,
            height,
            selected: T::default(),
            anim_num: 0,
            anim_wait: 0,
            entries: Vec::new(),
            height_overrides: Vec::new(),
            custom_cursor: Cell::new(true),
            draw_cursor: true,
            non_interactive: false,
            center_options: false,
            symbols: None,
            touch_scroll: Cell::new(0.0),
            touch_gesture: Cell::new(None),
            press_highlight: Cell::new(None),
            tap_flash: Cell::new(None),
            last_active_frame: Cell::new(None),
            last_active_at: Cell::new(None),
        }
    }

    pub fn push_entry(&mut self, id: T, entry: MenuEntry) {
        self.entries.push((id, entry));
    }

    pub fn set_entry(&mut self, id: T, entry: MenuEntry) {
        for i in 0..self.entries.len() {
            if self.entries[i].0 == id {
                self.entries[i].1 = entry;
                return;
            }
        }
    }

    pub fn set_id(&mut self, old_id: T, new_id: T) {
        for i in 0..self.entries.len() {
            if self.entries[i].0 == old_id {
                self.entries[i].0 = new_id;
                return;
            }
        }
    }

    pub fn update_width(&mut self, state: &SharedGameState) {
        let mut width = self.width as f32;

        let symbols = self.symbols.as_ref().map(|s| s.as_ref());

        for (_, entry) in &self.entries {
            match entry {
                MenuEntry::Hidden => {}
                MenuEntry::Active(entry) | MenuEntry::DisabledWhite(entry) | MenuEntry::Disabled(entry) => {
                    let entry_width = state.font.builder().with_symbols(symbols).compute_width(&entry) + 32.0;
                    width = width.max(entry_width);
                }
                MenuEntry::Title(entry, _, _) | MenuEntry::LongText(entry, _, _) => {
                    let entry_width =
                        state.font.builder().with_symbols(symbols).compute_width(&entry).min(state.canvas_size.0)
                            + 32.0;
                    width = width.max(entry_width);
                }
                MenuEntry::Toggle(entry, _) => {
                    let mut entry_with_option = entry.clone();
                    entry_with_option.push_str(" ");

                    let longest_option_width = if state.loc.t("common.off").len() > state.loc.t("common.on").len() {
                        state.font.builder().with_symbols(symbols).compute_width(state.loc.t("common.off"))
                    } else {
                        state.font.builder().with_symbols(symbols).compute_width(state.loc.t("common.on"))
                    };

                    let entry_width = state.font.builder().with_symbols(symbols).compute_width(&entry_with_option)
                        + longest_option_width
                        + 32.0;
                    width = width.max(entry_width);
                }
                MenuEntry::Options(entry, _, options) => {
                    let mut entry_with_option = entry.clone();
                    entry_with_option.push_str(" ");

                    let longest_option = options.iter().max_by(|&a, &b| a.len().cmp(&b.len())).unwrap();
                    entry_with_option.push_str(longest_option);

                    let entry_width =
                        state.font.builder().with_symbols(symbols).compute_width(&entry_with_option) + 32.0;
                    width = width.max(entry_width);
                }
                MenuEntry::DescriptiveOptions(entry, _, options, descriptions) => {
                    let mut entry_with_option = entry.clone();
                    entry_with_option.push_str(" ");

                    let longest_option = options.iter().max_by(|&a, &b| a.len().cmp(&b.len())).unwrap();
                    entry_with_option.push_str(longest_option);

                    let entry_width =
                        state.font.builder().with_symbols(symbols).compute_width(&entry_with_option) + 32.0;
                    width = width.max(entry_width);

                    let longest_description = descriptions.iter().max_by(|&a, &b| a.len().cmp(&b.len())).unwrap();
                    let description_width =
                        state.font.builder().with_symbols(symbols).compute_width(longest_description) + 32.0;
                    width = width.max(description_width);
                }
                MenuEntry::OptionsBar(entry, _) => {
                    let bar_width = if state.constants.is_switch { 81.0 } else { 109.0 };
                    let entry_width =
                        state.font.builder().with_symbols(symbols).compute_width(entry) + 32.0 + bar_width;
                    width = width.max(entry_width);
                }
                MenuEntry::SaveData(_) => {}
                MenuEntry::SaveDataSingle(_) => {}
                MenuEntry::NewSave => {}
                MenuEntry::PlayerSkin => {}
                MenuEntry::Control(_, _) => {}
                MenuEntry::Spacer(_) => {}
            }
        }

        width = width.max(16.0).min(state.canvas_size.0 - MENU_MIN_PADDING);
        self.width = if (width + 4.0) % 8.0 != 0.0 { (width + 4.0 - width % 8.0) as u16 } else { width as u16 };
    }

    pub fn update_height(&mut self, state: &SharedGameState) {
        let mut height = 8.0;

        let symbols = self.symbols.as_ref().map(|s| s.as_ref());
        for (id, entry) in &self.entries {
            match entry {
                MenuEntry::Title(text, _, _) | MenuEntry::LongText(text, _, _) => {
                    let text_width = state.font.builder().with_symbols(symbols).compute_width(text) + 32.0;
                    let lines = (text_width / state.canvas_size.0).ceil();

                    let actual_entry_height = lines as f64 * entry.height();

                    self.height_overrides.push((id.clone(), actual_entry_height));

                    height += actual_entry_height;
                }
                _ => {
                    height += entry.height();
                }
            }
        }

        self.height = height.max(16.0) as u16;
    }

    pub fn draw(&self, state: &mut SharedGameState, ctx: &mut Context) -> GameResult {
        self.clear_stale_touch_feedback(state.touch_controls.ui_frame);
        let selected_y = self.get_selected_entry_y() as f32;
        let computed_y = self.compute_y(state, Some(selected_y));

        let symbols = self.symbols.as_ref().map(|s| s.as_ref());
        let ui_texture = if state.constants.is_cs_plus { "ui" } else { "TextBox" };
        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, ui_texture)?;

        let mut rect;
        let mut rect2;

        let mut x = self.x as f32;
        let mut y = computed_y;
        let mut width = self.width;
        let mut height = self.height;

        rect = state.constants.title.menu_left_top;
        batch.add_rect(self.x as f32 - rect.width() as f32, y - rect.height() as f32, &rect);
        rect = state.constants.title.menu_right_top;
        batch.add_rect(self.x as f32 + self.width as f32, y - rect.height() as f32, &rect);
        rect = state.constants.title.menu_left_bottom;
        batch.add_rect(self.x as f32 - rect.width() as f32, y + self.height as f32, &rect);
        rect = state.constants.title.menu_right_bottom;
        batch.add_rect(self.x as f32 + self.width as f32, y + self.height as f32, &rect);

        rect = state.constants.title.menu_top;
        rect2 = state.constants.title.menu_bottom;

        while width > 0 {
            rect.right = if width >= rect.width() {
                width = width.saturating_sub(rect.width());
                rect.right
            } else {
                let old_width = width;
                width = 0;
                rect.left + old_width
            };
            rect2.right = rect.right;

            batch.add_rect(x, y - rect.height() as f32, &rect);
            batch.add_rect(x, y + self.height as f32, &rect2);
            x += rect.width() as f32;
        }

        x = self.x as f32;
        rect = state.constants.title.menu_left;
        rect2 = state.constants.title.menu_right;
        while height > 0 {
            rect.bottom = if height >= rect.height() {
                height = height.saturating_sub(rect.height());
                rect.bottom
            } else {
                let old_height = height;
                height = 0;
                rect.top + old_height
            };
            rect2.bottom = rect.bottom;

            batch.add_rect(x - rect.width() as f32, y, &rect);
            batch.add_rect(x + self.width as f32, y, &rect2);
            y += rect.height() as f32;
        }

        height = self.height;
        y = computed_y;

        while height > 0 {
            rect = state.constants.title.menu_middle;
            width = self.width;
            x = self.x as f32;

            rect.bottom = if height >= rect.height() {
                height = height.saturating_sub(rect.height());
                rect.bottom
            } else {
                let old_height = height;
                height = 0;
                rect.top + old_height
            };

            while width > 0 {
                rect.right = if width >= rect.width() {
                    width = width.saturating_sub(rect.width());
                    rect.right
                } else {
                    let old_width = width;
                    width = 0;
                    rect.left + old_width
                };

                batch.add_rect(x, y, &rect);

                x += rect.width() as f32;
            }

            y += rect.height() as f32;
        }

        batch.draw(ctx)?;

        self.draw_touch_feedback(state, ctx, computed_y)?;

        let options_x = if self.center_options {
            let mut longest_option_width = 20.0;

            for (_, entry) in &self.entries {
                match entry {
                    MenuEntry::Options(text, _, _) | MenuEntry::Active(text) => {
                        let text_width = state.font.builder().with_symbols(symbols).compute_width(text) + 32.0;
                        if text_width > longest_option_width {
                            longest_option_width = text_width;
                        }
                    }
                    _ => {}
                }
            }

            (state.canvas_size.0 / 2.0) - (longest_option_width / 2.0)
        } else {
            self.x as f32
        };

        if self.draw_cursor {
            if self.custom_cursor.get() {
                if let Ok(batch) = state.texture_set.get_or_load_batch(ctx, &state.constants, "MenuCursor") {
                    rect.left = self.anim_num * 16;
                    rect.top = 16;
                    rect.right = rect.left + 16;
                    rect.bottom = rect.top + 16;

                    let cursor_dy = self.selected_press_offset();
                    batch.add_rect(options_x, computed_y + 3.0 + selected_y + cursor_dy, &rect);

                    batch.draw(ctx)?;
                } else {
                    self.custom_cursor.set(false);
                }
            }

            if !self.custom_cursor.get() {
                let menu_texture: &str;
                let character_rect: [Rect<u16>; 4];

                match state.menu_character {
                    MenuCharacter::Quote => {
                        menu_texture = "MyChar";
                        character_rect = state.constants.title.cursor_quote;
                    }
                    MenuCharacter::Curly => {
                        menu_texture = "Npc/NpcRegu";
                        character_rect = state.constants.title.cursor_curly;
                    }
                    MenuCharacter::Toroko => {
                        menu_texture = "Npc/NpcRegu";
                        character_rect = state.constants.title.cursor_toroko;
                    }
                    MenuCharacter::King => {
                        menu_texture = "Npc/NpcRegu";
                        character_rect = state.constants.title.cursor_king;
                    }
                    MenuCharacter::Sue => {
                        menu_texture = "Npc/NpcRegu";
                        character_rect = state.constants.title.cursor_sue;
                    }
                }

                let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, menu_texture)?;

                let cursor_dy = self.selected_press_offset();
                batch.add_rect(options_x, computed_y + 4.0 + selected_y + cursor_dy, &character_rect[self.anim_num as usize]);

                batch.draw(ctx)?;
            }
        }

        let mut row_y = computed_y + 8.0;
        for (index, (_, entry)) in self.entries.iter().enumerate() {
            let press_dy = self.row_press_offset(index);
            let mut y = row_y + press_dy;
            match entry {
                MenuEntry::Active(name) | MenuEntry::DisabledWhite(name) => {
                    state.font.builder().with_symbols(symbols).position(options_x + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;
                }
                // FIXME: when the window width is small and cursor is on a selectable entry (like `Active`),
                // it's displayed in the wrong location if `LongText` is before the selected entry
                // (e.g. a confirmation dialog for creating a portable user dir).
                MenuEntry::Title(text, is_centered, is_white) | MenuEntry::LongText(text, is_centered, is_white) => {
                    let mut lines = Vec::new();
                    let mut line = String::new();

                    // TODO: we should probably abstract this away in some capacity
                    // (or use icu, to support line breaks for locales where words aren't separated)
                    let separator = match state.loc.code.as_str() {
                        "jp" => "",
                        _ => " ",
                    };

                    for word in text.split(separator) {
                        let combined_word = line.clone() + separator + word;
                        let line_length =
                            state.font.builder().with_symbols(symbols).compute_width(&combined_word) + 32.0;

                        if line_length > x {
                            lines.push(line);
                            line = String::new();
                        }

                        line.push_str(word);
                        line.push_str(separator);
                    }

                    lines.push(line);

                    let mut local_y = y;

                    for line in lines.iter() {
                        let x = if *is_centered {
                            (state.canvas_size.0 as f32
                                - state.font.builder().with_symbols(symbols).compute_width(&line))
                                / 2.0
                        } else {
                            self.x as f32 + 20.0
                        };

                        let mut builder = state.font.builder().with_symbols(symbols).position(x, local_y);

                        if !*is_white {
                            builder = builder.color((0xa0, 0xa0, 0xff, 0xff));
                        }

                        builder.draw(&line, ctx, &state.constants, &mut state.texture_set)?;

                        local_y += entry.height() as f32;
                    }

                    y += entry.height() as f32 * (lines.len() - 1) as f32;
                }
                MenuEntry::Disabled(name) => {
                    state
                        .font
                        .builder()
                        .with_symbols(symbols)
                        .position(self.x as f32 + 20.0, y)
                        .color((0xa0, 0xa0, 0xff, 0xff))
                        .draw(name, ctx, &state.constants, &mut state.texture_set)?;
                }
                MenuEntry::Toggle(name, value) => {
                    let value_text = if *value { state.loc.t("common.on") } else { state.loc.t("common.off") };
                    let name_text_len = state.font.builder().with_symbols(symbols).compute_width(name);

                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 25.0 + name_text_len, y).draw(
                        value_text,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;
                }
                MenuEntry::Options(name, index, value) => {
                    let value_text = if let Some(text) = value.get(*index) { text } else { "???" };
                    let name_text_len = state.font.builder().with_symbols(symbols).compute_width(name);

                    state.font.builder().with_symbols(symbols).position(options_x + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    state.font.builder().with_symbols(symbols).position(options_x + 25.0 + name_text_len, y).draw(
                        value_text,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;
                }
                MenuEntry::DescriptiveOptions(name, index, value, description) => {
                    let value_text = if let Some(text) = value.get(*index) { text } else { "???" };
                    let description_text = if let Some(text) = description.get(*index) { text } else { "???" };
                    let name_text_len = state.font.builder().with_symbols(symbols).compute_width(name);

                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 25.0 + name_text_len, y).draw(
                        value_text,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    state
                        .font
                        .builder()
                        .position(self.x as f32 + 20.0, y + 16.0)
                        .color((0xc0, 0xc0, 0xff, 0xff))
                        .draw(description_text, ctx, &state.constants, &mut state.texture_set)?;
                }
                MenuEntry::OptionsBar(name, percent) => {
                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    if state.constants.is_switch || state.constants.is_cs_plus {
                        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "ui")?;
                        let bar_width = if state.constants.is_switch { 81.0 } else { 109.0 };

                        let rect = Rect::new(0, 18, (bar_width - (bar_width * (1.0 - percent))) as u16, 32);

                        batch.add_rect(
                            (self.x + self.width as isize) as f32 - (bar_width + 2.0),
                            y - 2.0,
                            &rect,
                        );
                        batch.draw(ctx)?;
                    } else {
                        let scale = state.scale;

                        let bar_rect = Rect::new_size(
                            ((self.x + self.width as isize - 80) as f32 * scale) as isize,
                            (y * scale) as isize,
                            (75.0 * scale * percent) as isize,
                            (8.0 * scale) as isize,
                        );

                        graphics::draw_rect(
                            ctx,
                            Rect::new_size(
                                bar_rect.left + (2.0 * scale) as isize,
                                bar_rect.top + (2.0 * scale) as isize,
                                (75.0 * scale) as isize,
                                (8.0 * scale) as isize,
                            ),
                            Color::new(0.0, 0.0, 0.0, 1.0),
                        )?;

                        graphics::draw_rect(ctx, bar_rect, Color::new(1.0, 1.0, 1.0, 1.0))?;
                    }

                    if ctx.flags.has_touch_screen() {
                        state.font.builder().with_symbols(symbols).x(self.x as f32 - 25.0).y(y).shadow(true).draw(
                            "<",
                            ctx,
                            &state.constants,
                            &mut state.texture_set,
                        )?;
                        state
                            .font
                            .builder()
                            .with_symbols(symbols)
                            .x((self.x + self.width as isize) as f32 + 15.0)
                            .y(y)
                            .shadow(true)
                            .draw(">", ctx, &state.constants, &mut state.texture_set)?;
                    }
                }
                MenuEntry::NewSave => {
                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        state.loc.t("menus.save_menu.new"),
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;
                }
                MenuEntry::PlayerSkin => {
                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        state.loc.t("menus.skin_menu.label"),
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    let spritesheet_name =
                        state.constants.player_skin_paths[state.player2_skin_location.texture_index as usize].as_str();

                    let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, spritesheet_name)?;
                    batch.add_rect(
                        self.x as f32 + 88.0,
                        y - 4.0,
                        &Rect::new_size(0, (state.player2_skin_location.offset).saturating_mul(2 * 16), 16, 16),
                    );
                    batch.draw(ctx)?;
                }
                MenuEntry::SaveData(save) | MenuEntry::SaveDataSingle(save) => {
                    let valid_save = state.stages.get(save.current_map as usize).is_some();
                    let name = if valid_save {
                        state.stages.get(save.current_map as usize).unwrap().name.as_str()
                    } else {
                        state.loc.t("menus.save_menu.invalid_save")
                    };
                    let bar_width = (save.life as f32 / save.max_life as f32 * 39.0) as u16;
                    let right_edge = self.x as f32 + self.width as f32 - 4.0;

                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    if valid_save {
                        // Lifebar
                        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "TextBox")?;

                        batch.add_rect(right_edge - 60.0, y, &Rect::new_size(0, 40, 24, 8));
                        batch.add_rect(right_edge - 36.0, y, &Rect::new_size(24, 40, 40, 8));
                        batch.add_rect(right_edge - 36.0, y, &Rect::new_size(0, 24, bar_width, 8));

                        // Difficulty
                        if state.constants.is_cs_plus {
                            let difficulty = GameDifficulty::from_primitive(save.difficulty);

                            let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "MyChar")?;
                            batch.add_rect(
                                self.x as f32 + 20.0,
                                y + 10.0,
                                &Rect::new_size(0, (difficulty as u16).saturating_mul(2 * 16), 16, 16),
                            );
                            batch.draw(ctx)?;
                        } else {
                            let difficulty = match save.difficulty {
                                0 => state.loc.t("menus.difficulty_menu.normal"),
                                2 => state.loc.t("menus.difficulty_menu.easy"),
                                4 => state.loc.t("menus.difficulty_menu.hard"),
                                _ => state.loc.t("menus.difficulty_menu.unknown"),
                            };
                            let difficulty_name =
                                state.loc.tt("menus.difficulty_menu.difficulty_name", &[("difficulty", &difficulty)]);

                            state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y + 10.0).draw(
                                &difficulty_name,
                                ctx,
                                &state.constants,
                                &mut state.texture_set,
                            )?;
                        }

                        // Weapons
                        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "ArmsImage")?;

                        for weapon_slot in 0..save.weapon_count {
                            let wtype = save.weapon_id[weapon_slot];
                            let pos_x = weapon_slot as f32 * 16.0 - (16 * save.weapon_count.saturating_sub(4)) as f32;
                            let mut rect = Rect::new(0, 0, 0, 16);
                            if wtype != 0 {
                                rect.left = wtype as u16 * 16;
                                rect.right = rect.left + 16;
                                batch.add_rect(right_edge + pos_x - 60.0, y + 8.0, &rect);
                            }
                        }

                        batch.draw(ctx)?;

                        draw_number(right_edge - 36.0, y, save.life as usize, Alignment::Right, state, ctx)?;
                    }
                }
                MenuEntry::Control(name, data) => {
                    state.font.builder().with_symbols(symbols).position(self.x as f32 + 20.0, y).draw(
                        name,
                        ctx,
                        &state.constants,
                        &mut state.texture_set,
                    )?;

                    match data {
                        ControlMenuData::String(value) => {
                            let text_width = state.font.builder().with_symbols(symbols).compute_width(value);

                            state
                                .font
                                .builder()
                                .position(self.x as f32 + self.width as f32 - 5.0 - text_width, y)
                                .draw(value, ctx, &state.constants, &mut state.texture_set)?;
                        }
                        ControlMenuData::Rect(value) => {
                            let rect_width = value.width() as f32;
                            let y = y + rect.height() as f32 / 2.0 - state.font.line_height() + 4.0;

                            let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "buttons")?;
                            batch.add_rect(self.x as f32 + self.width as f32 - 5.0 - rect_width, y, &value);
                            batch.draw(ctx)?;
                        }
                    }
                }
                _ => {}
            }

            row_y = (y - press_dy) + entry.height() as f32;
        }

        if self.down_arrow_visible(state, computed_y) {
            // draw down triangle
            let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "triangles")?;
            batch.add_rect(self.x as f32 + 6.0, state.canvas_size.1 - 10.0, &Rect::new_size(0, 0, 5, 5));
            batch.draw(ctx)?;
        }

        if self.up_arrow_visible(state, computed_y) {
            // draw up triangle
            let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "triangles")?;
            batch.add_rect(self.x as f32 + 6.0, 7.0, &Rect::new_size(5, 0, 5, 5));
            batch.draw(ctx)?;
        }

        Ok(())
    }


    /// Clear stale tap flash / press gesture if this menu was inactive for more than one frame
    /// (for example after entering a submenu and returning via < Back).
    pub(crate) fn clear_stale_touch_feedback(&self, current_frame: u64) {
        let frame_gap = self
            .last_active_frame
            .get()
            .map(|prev| current_frame.saturating_sub(prev) > 1)
            .unwrap_or(false);
        let time_gap = self
            .last_active_at
            .get()
            .map(|prev| prev.elapsed() > Duration::from_millis(STALE_FEEDBACK_MS))
            .unwrap_or(false);
        if frame_gap || time_gap {
            self.tap_flash.set(None);
            self.press_highlight.set(None);
            self.touch_gesture.set(None);
        }
    }

    /// Logical Y depression offset (+1px while held down, 0px otherwise) for tactile button press feel.
    pub(crate) fn row_press_offset(&self, index: usize) -> f32 {
        if self.press_highlight.get() == Some(index)
            && self.entries.get(index).map(|(_, e)| e.selectable()).unwrap_or(false)
        {
            1.0
        } else {
            0.0
        }
    }

    fn selected_press_offset(&self) -> f32 {
        let Some(pressed_idx) = self.press_highlight.get() else {
            return 0.0;
        };
        if self.entries.get(pressed_idx).map(|(id, e)| *id == self.selected && e.selectable()).unwrap_or(false) {
            1.0
        } else {
            0.0
        }
    }

    /// Returns Some((is_held_press, eased_strength_0_to_1)) for a row's current touch feedback plate.
    pub(crate) fn row_feedback_strength(&self, index: usize) -> Option<(bool, f32)> {
        if !self.entries.get(index).map(|(_, e)| e.selectable()).unwrap_or(false) {
            return None;
        }
        if self.press_highlight.get() == Some(index) {
            return Some((true, 1.0));
        }
        if let Some((flash_idx, frames)) = self.tap_flash.get() {
            if flash_idx == index && frames > 0 {
                let t = (frames as f32 / TAP_FLASH_FRAMES as f32).clamp(0.0, 1.0);
                let eased = t * (0.35 + 0.65 * t);
                return Some((false, eased));
            }
        }
        None
    }

    fn draw_touch_feedback(&self, state: &mut SharedGameState, ctx: &mut Context, computed_y: f32) -> GameResult {
        if self.press_highlight.get().is_none() && self.tap_flash.get().is_none() {
            return Ok(());
        }

        graphics::set_blend_mode(ctx, BlendMode::Alpha)?;

        let scale = state.scale;
        let px = scale.max(1.0).round() as isize;
        let clip_top = 4.0f32;
        let clip_bot = (state.canvas_size.1 - 4.0).max(clip_top + 4.0);
        let mut row_y = computed_y + 8.0;

        for (index, (id, entry)) in self.entries.iter().enumerate() {
            let h = self.entry_layout_height(id, entry);
            if let Some((is_press, strength)) = self.row_feedback_strength(index) {
                let raw_top = row_y - 2.0;
                let raw_bot = row_y + h - 1.0;
                let vis_top = raw_top.max(clip_top);
                let vis_bot = raw_bot.min(clip_bot);
                if vis_bot - vis_top >= 3.0 {
                    let left = ((self.x as f32 + 5.0) * scale).round() as isize;
                    let top = (vis_top * scale).round() as isize;
                    let width = ((self.width as f32 - 10.0).max(8.0) * scale).round() as isize;
                    let height = ((vis_bot - vis_top) * scale).round() as isize;

                    if is_press {
                        // Tactile recessed pixel button plate (fits Cave Story's dark navy menu, keeps white text crisp)
                        let body = Color::new(0.14, 0.22, 0.42, 0.72);
                        let inner_sh = Color::new(0.03, 0.05, 0.12, 0.86);
                        let inner_sh_soft = Color::new(0.06, 0.10, 0.22, 0.48);
                        let catch_bot = Color::new(0.40, 0.56, 0.88, 0.55);
                        let catch_right = Color::new(0.36, 0.50, 0.82, 0.45);

                        graphics::draw_rect(ctx, Rect::new_size(left, top, width, height), body)?;
                        // Top & left deep inner shadow bevels (button pushed IN)
                        graphics::draw_rect(ctx, Rect::new_size(left, top, width, px), inner_sh)?;
                        graphics::draw_rect(ctx, Rect::new_size(left, top + px, px, (height - px).max(0)), inner_sh)?;
                        if height > px * 3 {
                            graphics::draw_rect(
                                ctx,
                                Rect::new_size(left + px, top + px, (width - px * 2).max(0), px),
                                inner_sh_soft,
                            )?;
                        }
                        // Bottom & right soft cool-blue catch-light rims
                        graphics::draw_rect(ctx, Rect::new_size(left + px, top + height - px, (width - px).max(0), px), catch_bot)?;
                        graphics::draw_rect(ctx, Rect::new_size(left + width - px, top + px, px, (height - px * 2).max(0)), catch_right)?;
                    } else {
                        // Smooth spring-back release fade (gentle cool blue-indigo sheen, never blinding white)
                        let sheen = Color::new(0.24, 0.38, 0.68, 0.42 * strength);
                        let rim = Color::new(0.48, 0.68, 0.96, 0.38 * strength);
                        graphics::draw_rect(ctx, Rect::new_size(left, top, width, height), sheen)?;
                        graphics::draw_rect(ctx, Rect::new_size(left, top, width, px), rim)?;
                        graphics::draw_rect(ctx, Rect::new_size(left, top + height - px, width, px), rim)?;
                    }
                }
            }
            row_y += h;
        }
        Ok(())
    }

    pub fn tick(
        &mut self,
        controller: &mut CombinedMenuController,
        state: &mut SharedGameState,
    ) -> MenuSelectionResult<'_, T> {
        // the engine does 4 times more ticks during cutscene skipping
        let max_anim_wait = if state.textscript_vm.flags.cutscene_skip() { 32 } else { 8 };

        self.anim_wait += 1;
        if self.anim_wait > max_anim_wait {
            self.anim_wait = 0;

            self.anim_num += 1;
            if self.anim_num >= 4 as u16 {
                self.anim_num = 0;
            }
        }

        self.clear_stale_touch_feedback(state.touch_controls.ui_frame);
        self.last_active_frame.set(Some(state.touch_controls.ui_frame));
        self.last_active_at.set(Some(Instant::now()));

        if let Some((idx, frames)) = self.tap_flash.get() {
            if frames <= 1 {
                self.tap_flash.set(None);
            } else {
                self.tap_flash.set(Some((idx, frames - 1)));
            }
        }

        if self.non_interactive {
            self.touch_gesture.set(None);
            self.press_highlight.set(None);
            return MenuSelectionResult::None;
        }

        if controller.trigger_back() {
            state.sound_manager.play_sfx(5);
            return MenuSelectionResult::Canceled;
        }

        if (controller.trigger_up() || controller.trigger_down()) && !self.entries.is_empty() {
            // Keyboard / gamepad navigation owns the scroll again.
            self.touch_scroll.set(0.0);
            state.sound_manager.play_sfx(1);

            let mut selected = self.entries.iter().position(|(idx, _)| *idx == self.selected).ok_or(0).unwrap();

            loop {
                if controller.trigger_down() {
                    selected += 1;
                    if selected == self.entries.len() {
                        selected = 0;
                    }
                } else if controller.trigger_up() {
                    if selected == 0 {
                        selected = self.entries.len();
                    }
                    selected -= 1;
                }

                if let Some((id, entry)) = self.entries.get(selected) {
                    if entry.selectable() {
                        self.selected = id.clone();
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        let mut is_selected_entry_in_array = false;
        for (id, _) in &self.entries {
            if *id == self.selected {
                is_selected_entry_in_array = true;
                break;
            }
        }

        if !is_selected_entry_in_array {
            if let Some((id, _)) = self.entries.first() {
                self.selected = id.clone();
            }
        }

        let touch_action = self.update_touch_gesture(state);

        // Keyboard confirm / left / right stay immediate. Touch activation is decided above,
        // and only on release, so a drag used to scroll cannot also fire a row.
        for (index, (id, entry)) in self.entries.iter_mut().enumerate() {
            let idx = id.clone();
            let touch_here = |action: TouchMenuAction| match (action, touch_action) {
                (TouchMenuAction::Select(i), TouchMenuAction::Select(j))
                | (TouchMenuAction::Left(i), TouchMenuAction::Left(j))
                | (TouchMenuAction::Right(i), TouchMenuAction::Right(j)) => i == j,
                _ => false,
            };
            let _ = index;

            match entry {
                MenuEntry::Active(_)
                | MenuEntry::Toggle(_, _)
                | MenuEntry::Options(_, _, _)
                | MenuEntry::DescriptiveOptions(_, _, _, _)
                | MenuEntry::SaveData(_)
                | MenuEntry::NewSave
                | MenuEntry::PlayerSkin
                    if (self.selected == idx && controller.trigger_ok())
                        || touch_here(TouchMenuAction::Select(index)) =>
                {
                    state.sound_manager.play_sfx(18);
                    self.selected = idx.clone();
                    return MenuSelectionResult::Selected(idx, entry);
                }
                MenuEntry::Options(_, _, _) | MenuEntry::OptionsBar(_, _)
                    if (self.selected == idx && controller.trigger_left())
                        || touch_here(TouchMenuAction::Left(index)) =>
                {
                    state.sound_manager.play_sfx(1);
                    self.selected = idx.clone();
                    return MenuSelectionResult::Left(self.selected.clone(), entry, -1);
                }
                MenuEntry::Options(_, _, _) | MenuEntry::OptionsBar(_, _)
                    if (self.selected == idx && controller.trigger_right())
                        || touch_here(TouchMenuAction::Right(index)) =>
                {
                    state.sound_manager.play_sfx(1);
                    self.selected = idx.clone();
                    return MenuSelectionResult::Right(self.selected.clone(), entry, 1);
                }
                MenuEntry::DescriptiveOptions(_, _, _, _)
                    if (self.selected == idx && controller.trigger_left())
                        || touch_here(TouchMenuAction::Left(index)) =>
                {
                    state.sound_manager.play_sfx(1);
                    return MenuSelectionResult::Left(self.selected.clone(), entry, -1);
                }
                MenuEntry::DescriptiveOptions(_, _, _, _) | MenuEntry::SaveData(_)
                    if (self.selected == idx && controller.trigger_right())
                        || touch_here(TouchMenuAction::Right(index)) =>
                {
                    state.sound_manager.play_sfx(1);
                    return MenuSelectionResult::Right(self.selected.clone(), entry, 1);
                }
                MenuEntry::OptionsBar(_, _)
                    if touch_here(TouchMenuAction::Left(index)) || touch_here(TouchMenuAction::Right(index)) =>
                {
                    state.sound_manager.play_sfx(1);
                    self.selected = idx.clone();
                    if matches!(touch_action, TouchMenuAction::Left(_)) {
                        return MenuSelectionResult::Left(idx, entry, -1);
                    }
                    return MenuSelectionResult::Right(idx, entry, 1);
                }
                MenuEntry::Control(_, _)
                    if (self.selected == idx && controller.trigger_ok())
                        || touch_here(TouchMenuAction::Select(index)) =>
                {
                    state.sound_manager.play_sfx(18);
                    self.selected = idx.clone();
                    return MenuSelectionResult::Selected(idx, entry);
                }
                _ => {}
            }
        }

        MenuSelectionResult::None
    }

    fn entry_layout_height(&self, id: &T, entry: &MenuEntry) -> f32 {
        match self.height_overrides.iter().find(|(entry_id, _)| entry_id == id) {
            Some((_, height)) => *height as f32,
            None => entry.height() as f32,
        }
    }

    fn row_supports_sides(entry: &MenuEntry) -> (bool, bool) {
        match entry {
            MenuEntry::Options(_, _, _) | MenuEntry::OptionsBar(_, _) => (true, true),
            MenuEntry::DescriptiveOptions(_, _, _, _) => (true, true),
            MenuEntry::SaveData(_) => (false, true),
            _ => (false, false),
        }
    }

    fn scroll_limits(&self, state: &SharedGameState) -> Option<(f32, f32)> {
        let top = MENU_MIN_PADDING;
        let bottom = state.canvas_size.1 - 8.0 - self.height as f32;
        if bottom < top - 0.5 && self.height as f32 > state.canvas_size.1 - MENU_MIN_PADDING {
            Some((bottom, top))
        } else {
            None
        }
    }

    fn displayed_y(&self, state: &SharedGameState) -> f32 {
        self.compute_y(state, None)
    }

    fn set_displayed_y(&self, state: &SharedGameState, desired: f32) {
        let Some((min_y, max_y)) = self.scroll_limits(state) else {
            self.touch_scroll.set(0.0);
            return;
        };
        let base = self.selection_compute_y(state);
        let clamped = desired.clamp(min_y, max_y);
        self.touch_scroll.set(clamped - base);
    }

    fn hit_test(&self, state: &SharedGameState, x: f64, y: f64) -> Option<(usize, TouchZone)> {
        let displayed = self.displayed_y(state);
        let xi = x as isize;
        let yi = y as isize;

        let up_visible = self.up_arrow_visible(state, displayed);
        let down_visible = self.down_arrow_visible(state, displayed);
        let menu_left = self.x - 8;
        let menu_right = self.x + self.width as isize + 8;

        let mut row_y = displayed + 8.0;
        let mut row_hit: Option<(usize, TouchZone)> = None;
        for (index, (id, entry)) in self.entries.iter().enumerate() {
            let h = self.entry_layout_height(id, entry);
            let top = row_y;
            let bottom = row_y + h;
            row_y += h;
            if (yi as f32) <= top || (yi as f32) >= bottom {
                continue;
            }
            let entry_left = self.x;
            let entry_right = self.x + self.width as isize;
            if xi > entry_left && xi < entry_right {
                row_hit = Some((index, TouchZone::Row));
                break;
            }
            let (left_ok, right_ok) = Self::row_supports_sides(entry);
            if left_ok && xi > self.x - self.width as isize && xi <= entry_left {
                row_hit = Some((index, TouchZone::Left));
                break;
            }
            if right_ok && xi >= entry_right && xi < self.x + self.width as isize * 2 {
                row_hit = Some((index, TouchZone::Right));
                break;
            }
        }

        if let Some(hit) = row_hit {
            // Prefer a real row over the arrow band when the finger is on that row.
            let on_arrow_band = (up_visible && yi < 28) || (down_visible && yi > state.canvas_size.1 as isize - 28);
            if !on_arrow_band || matches!(hit.1, TouchZone::Row | TouchZone::Left | TouchZone::Right) {
                if !on_arrow_band {
                    return Some(hit);
                }
                // If the row is actually drawn in the arrow band, still prefer the row
                // unless the touch is on the small arrow glyph itself.
                let on_glyph = xi >= self.x && xi <= self.x + 28;
                if !on_glyph {
                    return Some(hit);
                }
            }
        }

        if up_visible && yi >= 0 && yi <= 28 && xi >= menu_left && xi <= menu_right {
            return Some((0, TouchZone::UpArrow));
        }
        if down_visible
            && yi >= state.canvas_size.1 as isize - 28
            && yi <= state.canvas_size.1 as isize
            && xi >= menu_left
            && xi <= menu_right
        {
            return Some((0, TouchZone::DownArrow));
        }

        row_hit
    }

    fn up_arrow_visible(&self, state: &SharedGameState, displayed: f32) -> bool {
        if let Some((_, max_y)) = self.scroll_limits(state) {
            displayed < max_y - 1.0 || displayed < 0.0
        } else {
            displayed < 0.0
        }
    }

    fn down_arrow_visible(&self, state: &SharedGameState, displayed: f32) -> bool {
        if let Some((min_y, _)) = self.scroll_limits(state) {
            displayed > min_y + 1.0
        } else {
            self.height as f32 > state.canvas_size.1
                && self.entries.last().map(|(id, _)| *id != self.selected).unwrap_or(false)
        }
    }

    fn point_still_down(&self, state: &SharedGameState, id: u64) -> Option<(f64, f64)> {
        state.touch_controls.points.iter().find(|p| p.id == id).map(|p| p.position)
    }

    fn consume_click_id(&self, state: &mut SharedGameState, id: u64) {
        let mut claimed = None;
        for click in state.touch_controls.clicks.iter_mut() {
            if click.id == id {
                claimed = Some(click.touch_id);
                click.touch_id = 0;
            }
        }
        if let Some(touch_id) = claimed {
            state.touch_controls.claim_touch_id_for_ui(touch_id);
        }
    }

    fn update_touch_gesture(&mut self, state: &mut SharedGameState) -> TouchMenuAction {
        let mut action = TouchMenuAction::None;

        if self.touch_gesture.get().is_none() {
            let started = state.touch_controls.clicks.iter().find(|c| c.touch_id != 0).copied();
            if let Some(click) = started {
                if let Some((index, zone)) = self.hit_test(state, click.first_position.0, click.first_position.1) {
                    let lifted = self.point_still_down(state, click.id).is_none();
                    let gesture = MenuTouchGesture {
                        id: click.id,
                        start_x: click.first_position.0,
                        start_y: click.first_position.1,
                        last_x: click.position.0,
                        last_y: click.position.1,
                        pressed: if matches!(zone, TouchZone::Row | TouchZone::Left | TouchZone::Right) {
                            Some(index)
                        } else {
                            None
                        },
                        zone,
                        dragging: false,
                        horizontal: false,
                    };
                    self.consume_click_id(state, click.id);
                    self.touch_gesture.set(Some(gesture));
                    if !lifted {
                        if let Some(pressed) = gesture.pressed {
                            if self.entries.get(pressed).map(|(_, e)| e.selectable()).unwrap_or(false) {
                                self.press_highlight.set(Some(pressed));
                            }
                        }
                        return TouchMenuAction::None;
                    }
                    // Quick Down+Up in the same poll: finish the tap now.
                    return self.finish_touch_gesture(state, gesture, click.position);
                }
            }
        }

        let Some(mut gesture) = self.touch_gesture.get() else {
            return TouchMenuAction::None;
        };

        if let Some(pos) = self.point_still_down(state, gesture.id) {
            let dy = pos.1 - gesture.last_y;
            let total_dx = pos.0 - gesture.start_x;
            let total_dy = pos.1 - gesture.start_y;
            gesture.last_x = pos.0;
            gesture.last_y = pos.1;

            if !gesture.dragging && !gesture.horizontal {
                if total_dy.abs() >= TOUCH_SLOP && total_dy.abs() >= total_dx.abs() {
                    gesture.dragging = true;
                    self.press_highlight.set(None);
                } else if total_dx.abs() >= TOUCH_SLOP && total_dx.abs() > total_dy.abs() {
                    let slider = gesture
                        .pressed
                        .and_then(|i| self.entries.get(i))
                        .map(|(_, e)| matches!(e, MenuEntry::OptionsBar(_, _)))
                        .unwrap_or(false);
                    if slider {
                        gesture.horizontal = true;
                        self.press_highlight.set(None);
                    } else if total_dx.abs() >= TOUCH_SLOP {
                        // Horizontal travel that leaves the press cancels activation later;
                        // don't turn it into a vertical scroll.
                        gesture.dragging = true;
                        self.press_highlight.set(None);
                    }
                }
            }

            if gesture.dragging && !gesture.horizontal && self.scroll_limits(state).is_some() {
                let current = self.displayed_y(state);
                self.set_displayed_y(state, current + dy as f32);
            }

            if gesture.horizontal {
                let travel = gesture.last_x - gesture.start_x;
                if travel.abs() >= 16.0 {
                    if let Some(index) = gesture.pressed {
                        action = if travel > 0.0 {
                            TouchMenuAction::Right(index)
                        } else {
                            TouchMenuAction::Left(index)
                        };
                        gesture.start_x = gesture.last_x;
                    }
                }
            }

            if !gesture.dragging && !gesture.horizontal {
                if let Some(pressed) = gesture.pressed {
                    let still = self.hit_test(state, pos.0, pos.1);
                    let same = matches!(still, Some((i, z)) if i == pressed && z == gesture.zone);
                    if same && self.entries.get(pressed).map(|(_, e)| e.selectable()).unwrap_or(false) {
                        self.press_highlight.set(Some(pressed));
                    } else {
                        self.press_highlight.set(None);
                    }
                }
            }

            self.touch_gesture.set(Some(gesture));
            return action;
        }

        self.finish_touch_gesture(state, gesture, (gesture.last_x, gesture.last_y))
    }

    fn finish_touch_gesture(
        &mut self,
        state: &mut SharedGameState,
        mut gesture: MenuTouchGesture,
        release: (f64, f64),
    ) -> TouchMenuAction {
        self.touch_gesture.set(None);
        self.press_highlight.set(None);

        let total_dx = release.0 - gesture.start_x;
        let total_dy = release.1 - gesture.start_y;
        if !gesture.dragging && !gesture.horizontal && total_dy.abs() >= TOUCH_SLOP && total_dy.abs() >= total_dx.abs() {
            gesture.dragging = true;
            if self.scroll_limits(state).is_some() {
                let current = self.displayed_y(state);
                self.set_displayed_y(state, current + total_dy as f32);
            }
        }

        if gesture.dragging || gesture.horizontal {
            return TouchMenuAction::None;
        }

        match gesture.zone {
            TouchZone::UpArrow => {
                let current = self.displayed_y(state);
                self.set_displayed_y(state, current + ARROW_PAGE);
                state.sound_manager.play_sfx(1);
                TouchMenuAction::None
            }
            TouchZone::DownArrow => {
                let current = self.displayed_y(state);
                self.set_displayed_y(state, current - ARROW_PAGE);
                state.sound_manager.play_sfx(1);
                TouchMenuAction::None
            }
            TouchZone::Row | TouchZone::Left | TouchZone::Right => {
                let Some(pressed) = gesture.pressed else {
                    return TouchMenuAction::None;
                };
                let released = self.hit_test(state, release.0, release.1);
                let same = matches!(released, Some((i, z)) if i == pressed && z == gesture.zone);
                if !same {
                    return TouchMenuAction::None;
                }
                let selectable = self.entries.get(pressed).map(|(_, e)| e.selectable()).unwrap_or(false);
                if !selectable {
                    return TouchMenuAction::None;
                }
                self.tap_flash.set(Some((pressed, TAP_FLASH_FRAMES)));
                self.last_active_frame.set(Some(state.touch_controls.ui_frame));
                self.last_active_at.set(Some(Instant::now()));
                match gesture.zone {
                    TouchZone::Left => TouchMenuAction::Left(pressed),
                    TouchZone::Right => TouchMenuAction::Right(pressed),
                    _ => TouchMenuAction::Select(pressed),
                }
            }
        }
    }

    #[inline]
    fn selection_compute_y(&self, state: &SharedGameState) -> f32 {
        let selected_y = self.get_selected_entry_y() as f32;
        let mut computed_y = (self.y as f32).max(MENU_MIN_PADDING);

        if (selected_y + MENU_MIN_PADDING) > state.canvas_size.1 - MENU_MIN_PADDING {
            computed_y -= (selected_y + MENU_MIN_PADDING) - (state.canvas_size.1 - MENU_MIN_PADDING) + 4.0;
        }

        computed_y
    }

    #[inline]
    fn compute_y(&self, state: &SharedGameState, selected_y: Option<f32>) -> f32 {
        let selected_y = selected_y.unwrap_or(self.get_selected_entry_y() as f32);

        let mut computed_y = (self.y as f32).max(MENU_MIN_PADDING);

        if (selected_y + MENU_MIN_PADDING) > state.canvas_size.1 - MENU_MIN_PADDING {
            computed_y -= (selected_y + MENU_MIN_PADDING) - (state.canvas_size.1 - MENU_MIN_PADDING) + 4.0;
        }

        let displayed = computed_y + self.touch_scroll.get();
        if let Some((min_y, max_y)) = self.scroll_limits(state) {
            displayed.clamp(min_y, max_y)
        } else {
            computed_y
        }
    }

    fn get_selected_entry_y(&self) -> u16 {
        let mut entry_y: u16 = 0;

        if !self.entries.is_empty() {
            let mut sum = 0.0;

            for (id, entry) in &self.entries {
                if *id == self.selected {
                    break;
                }

                let entry_height = match self.height_overrides.iter().find(|(entry_id, _)| *entry_id == *id) {
                    Some((_, height)) => *height,
                    None => entry.height(),
                };

                sum += entry_height;
            }

            entry_y = sum as u16;
        }

        entry_y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::touch_controls::TouchEvent;

    
    struct Env {
        state: SharedGameState,
        controller: CombinedMenuController,
        menu: Menu<usize>,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    fn setup(rows: usize) -> Env {
        let guard = crate::TEST_CONTEXT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ctx = Context::new();
        ctx.headless = true;
        crate::framework::filesystem::mount_vfs(&mut ctx, Box::new(crate::data::builtin_fs::BuiltinFS::new()));
        let mut state = SharedGameState::new(&mut ctx).expect("state");
        state.settings.touch_controls = true;
        state.canvas_size = (426.0, 240.0);

        let mut menu = Menu::new(0, 0, 220, 0);
        for i in 0..rows {
            menu.push_entry(i, MenuEntry::Active(format!("设置 {i}")));
        }
        menu.push_entry(rows, MenuEntry::Active("< 返回".to_owned()));
        menu.update_height(&state);
        menu.x = ((state.canvas_size.0 - menu.width as f32) / 2.0).floor() as isize;
        menu.y = ((state.canvas_size.1 - menu.height as f32) / 2.0).floor() as isize;
        menu.selected = 0;

        Env { state, controller: CombinedMenuController::new(), menu, _guard: guard }
    }

    impl Env {
        fn tick(&mut self) -> MenuSelectionResult<'_, usize> {
            let result = self.menu.tick(&mut self.controller, &mut self.state);
            result
        }

        fn end_frame(&mut self) {
            self.state.touch_controls.end_frame_touch_ui();
        }

        fn row_center(&self, index: usize) -> (f64, f64) {
            let displayed = self.menu.displayed_y(&self.state);
            let mut y = displayed + 8.0;
            for (i, (id, entry)) in self.menu.entries.iter().enumerate() {
                let h = self.menu.entry_layout_height(id, entry);
                if i == index {
                    return ((self.menu.x + self.menu.width as isize / 2) as f64, (y + h / 2.0) as f64);
                }
                y += h;
            }
            panic!("row {index} missing");
        }

        fn down(&mut self, id: u64, x: f64, y: f64) {
            self.state.touch_controls.apply_event(TouchEvent::Down { id, x, y });
        }

        fn mv(&mut self, id: u64, x: f64, y: f64) {
            self.state.touch_controls.apply_event(TouchEvent::Move { id, x, y });
        }

        fn up(&mut self, id: u64) {
            self.state.touch_controls.apply_event(TouchEvent::Up { id });
        }
    }

    fn is_none(result: &MenuSelectionResult<'_, usize>) -> bool {
        matches!(result, MenuSelectionResult::None)
    }

    fn selected_index(result: &MenuSelectionResult<'_, usize>) -> Option<usize> {
        match result {
            MenuSelectionResult::Selected(idx, _) => Some(*idx),
            _ => None,
        }
    }

    #[test]
    fn touch_down_highlights_and_activates_only_on_release() {
        let mut env = setup(24);
        let (x, y) = env.row_center(2);
        env.down(1, x, y);
        let down = env.tick();
        assert!(is_none(&down), "touch down must not activate a settings row");
        assert_eq!(env.menu.press_highlight.get(), Some(2));
        env.end_frame();

        env.up(1);
        let up = env.tick();
        assert_eq!(selected_index(&up), Some(2));
        assert_eq!(env.menu.press_highlight.get(), None);
        assert!(matches!(env.menu.tap_flash.get(), Some((2, frames)) if frames > 0));
    }

    #[test]
    fn quick_same_frame_tap_activates_and_flashes() {
        let mut env = setup(24);
        let (x, y) = env.row_center(3);
        env.down(7, x, y);
        env.up(7);
        let result = env.tick();
        assert_eq!(selected_index(&result), Some(3));
        assert!(matches!(env.menu.tap_flash.get(), Some((3, frames)) if frames > 0));
    }

    #[test]
    fn vertical_drag_scrolls_and_does_not_activate_on_lift() {
        let mut env = setup(24);
        assert!(env.menu.scroll_limits(&env.state).is_some(), "menu should be taller than the canvas");
        let before = env.menu.displayed_y(&env.state);
        let (x, y) = env.row_center(4);
        env.down(2, x, y);
        let down = env.tick();
        assert!(is_none(&down));
        env.end_frame();

        env.mv(2, x, y - 48.0);
        let drag = env.tick();
        assert!(is_none(&drag), "dragging must not activate a row");
        env.end_frame();

        let after = env.menu.displayed_y(&env.state);
        assert!(after < before - 20.0, "dragging finger up should scroll down, before={before} after={after}");

        env.up(2);
        let up = env.tick();
        assert!(is_none(&up), "lifting after a scroll drag must not activate a row");
        assert_eq!(env.menu.tap_flash.get(), None);
    }

    #[test]
    fn moving_off_pressed_row_before_lift_does_not_activate() {
        let mut env = setup(24);
        let (x, y) = env.row_center(2);
        env.down(3, x, y);
        let down = env.tick();
        assert!(is_none(&down));
        env.end_frame();

        // Leave the row horizontally without turning the gesture into a vertical scroll.
        env.mv(3, x - 180.0, y);
        let moved = env.tick();
        assert!(is_none(&moved));
        env.end_frame();

        env.up(3);
        let up = env.tick();
        assert!(is_none(&up), "releasing off the pressed row must not activate it");
    }

    #[test]
    fn submenu_return_clears_stale_tap_flash_without_replaying() {
        let mut env = setup(12);
        let (x, y) = env.row_center(1);

        // Tap "Options" row -> sets tap_flash and transitions to submenu.
        env.down(21, x, y);
        let _ = env.tick();
        env.end_frame();
        env.up(21);
        let selected = env.tick();
        assert_eq!(selected_index(&selected), Some(1));
        assert!(env.menu.tap_flash.get().is_some());
        env.end_frame();

        // Simulate spending several frames in a submenu while parent menu is inactive.
        for _ in 0..10 {
            env.end_frame();
        }

        // Returning to parent menu: draw/clear sees the frame gap and clears stale flash immediately.
        env.menu.clear_stale_touch_feedback(env.state.touch_controls.ui_frame);
        assert_eq!(env.menu.tap_flash.get(), None, "stale flash must not replay after submenu return");
        assert_eq!(env.menu.row_feedback_strength(1), None);

        // Ticking the parent menu afterwards must stay clean.
        let idle = env.tick();
        assert!(is_none(&idle));
        assert_eq!(env.menu.tap_flash.get(), None);
    }

    #[test]
    fn tactile_row_press_depresses_by_1px_and_fades_smoothly_on_release() {
        let mut env = setup(12);
        let (x, y) = env.row_center(2);

        // Idle: 0px offset, no feedback plate.
        assert_eq!(env.menu.row_press_offset(2), 0.0);
        assert_eq!(env.menu.row_feedback_strength(2), None);

        // Held down: +1px depression and pressed feedback plate.
        env.down(22, x, y);
        let _ = env.tick();
        assert_eq!(env.menu.row_press_offset(2), 1.0);
        assert_eq!(env.menu.row_feedback_strength(2), Some((true, 1.0)));
        env.end_frame();

        // Released: returns to 0px offset and enters smooth release fade.
        env.up(22);
        let _ = env.tick();
        assert_eq!(env.menu.row_press_offset(2), 0.0);
        let mut prev_strength = match env.menu.row_feedback_strength(2) {
            Some((false, s)) => s,
            other => panic!("expected release fade, got {other:?}"),
        };
        assert!(prev_strength > 0.9);
        env.end_frame();

        // Subsequent continuous ticks decay monotonically to None.
        for _ in 0..TAP_FLASH_FRAMES {
            let _ = env.tick();
            env.end_frame();
            if let Some((is_press, s)) = env.menu.row_feedback_strength(2) {
                assert!(!is_press);
                assert!(s < prev_strength, "release fade should decay monotonically");
                prev_strength = s;
            }
        }
        assert_eq!(env.menu.row_feedback_strength(2), None);
    }
}
