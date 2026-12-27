use bitfield::bitfield;

use crate::common::Rect;
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::game::shared_game_state::SharedGameState;
use crate::input::player_controller::PlayerController;
use crate::input::touch_controls::TouchControlType;
use crate::input::touch_layout::{self, CircleButton, TouchLayout, SLIDE_OUT};

/// Touch player controller implementing touch-controls-spec v0.2.
#[derive(Clone)]
pub struct TouchPlayerController {
    state: KeyState,
    old_state: KeyState,
    trigger: KeyState,
    prev_touch_len: usize,
    /// Finger id -> buttons held because of slide-out retention.
    held: Vec<(u64, u16)>,
    dpad_sector: Dir,
    dpad_down_frames: u8,
    dpad_captured: Option<u64>,
    prev_pressed_visual: u16,
    prev_dpad_visual: u8,
}

bitfield! {
    #[allow(unused)]
    #[derive(Clone, Copy)]
    pub struct KeyState(u16);
    impl Debug;

    pub left, set_left: 0;
    pub right, set_right: 1;
    pub up, set_up: 2;
    pub down, set_down: 3;
    pub map, set_map: 4;
    pub inventory, set_inventory: 5;
    pub jump, set_jump: 6;
    pub shoot, set_shoot: 7;
    pub next_weapon, set_next_weapon: 8;
    pub prev_weapon, set_prev_weapon: 9;
    pub pause, set_pause: 10;
}

const BIT_JUMP: u16 = 1 << 6;
const BIT_SHOOT: u16 = 1 << 7;
const BIT_NEXT: u16 = 1 << 8;
const BIT_PREV: u16 = 1 << 9;
const BIT_MAP: u16 = 1 << 4;
const BIT_INV: u16 = 1 << 5;
const BIT_PAUSE: u16 = 1 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    None,
    Right,
    DownRight,
    Down,
    DownLeft,
    Left,
    UpLeft,
    Up,
    UpRight,
}

impl Dir {
    fn bits(self) -> (bool, bool, bool, bool) {
        // left, right, up, down
        match self {
            Dir::None => (false, false, false, false),
            Dir::Right => (false, true, false, false),
            Dir::DownRight => (false, true, false, true),
            Dir::Down => (false, false, false, true),
            Dir::DownLeft => (true, false, false, true),
            Dir::Left => (true, false, false, false),
            Dir::UpLeft => (true, false, true, false),
            Dir::Up => (false, false, true, false),
            Dir::UpRight => (false, true, true, false),
        }
    }
}

fn norm_angle(dx: f32, dy: f32) -> f32 {
    let mut ang = dy.atan2(dx).to_degrees();
    if ang < 0.0 {
        ang += 360.0;
    }
    ang
}

fn raw_sector(ang: f32) -> Dir {
    // 0° = right, 90° = down, 180° = left, 270° = up.
    if ang >= 330.0 || ang < 30.0 {
        Dir::Right
    } else if ang < 67.5 {
        Dir::DownRight
    } else if ang < 112.5 {
        Dir::Down
    } else if ang < 150.0 {
        Dir::DownLeft
    } else if ang < 210.0 {
        Dir::Left
    } else if ang < 247.5 {
        Dir::UpLeft
    } else if ang < 292.5 {
        Dir::Up
    } else {
        Dir::UpRight
    }
}

fn angle_in_expanded(ang: f32, dir: Dir, pad: f32) -> bool {
    let (start, end) = match dir {
        Dir::Right => (330.0, 30.0),
        Dir::DownRight => (30.0, 67.5),
        Dir::Down => (67.5, 112.5),
        Dir::DownLeft => (112.5, 150.0),
        Dir::Left => (150.0, 210.0),
        Dir::UpLeft => (210.0, 247.5),
        Dir::Up => (247.5, 292.5),
        Dir::UpRight => (292.5, 330.0),
        Dir::None => return false,
    };
    let start = (start - pad + 360.0) % 360.0;
    let end = (end + pad) % 360.0;
    if start <= end {
        ang >= start && ang <= end
    } else {
        ang >= start || ang <= end
    }
}

fn below_horizontal(ang: f32) -> f32 {
    // Degrees below the horizontal axis, 0 on the axis, 90 straight down.
    if ang <= 180.0 {
        if ang <= 90.0 { ang } else { 180.0 - ang }
    } else {
        0.0
    }
}

impl TouchPlayerController {
    pub fn new() -> TouchPlayerController {
        TouchPlayerController {
            state: KeyState(0),
            old_state: KeyState(0),
            trigger: KeyState(0),
            prev_touch_len: 0,
            held: Vec::new(),
            dpad_sector: Dir::None,
            dpad_down_frames: 0,
            dpad_captured: None,
            prev_pressed_visual: 0,
            prev_dpad_visual: 0,
        }
    }

    fn assign_action_buttons(layout: &TouchLayout, x: f32, y: f32, previous: u16) -> u16 {
        let buttons: [(u16, CircleButton); 7] = [
            (BIT_JUMP, layout.jump),
            (BIT_SHOOT, layout.shoot),
            (BIT_PREV, layout.prev_weapon),
            (BIT_NEXT, layout.next_weapon),
            (BIT_MAP, layout.map),
            (BIT_INV, layout.inventory),
            (BIT_PAUSE, layout.pause),
        ];

        let jump_hit = layout.jump.contains(x, y, layout.jump.hit_r);
        let shoot_hit = layout.shoot.contains(x, y, layout.shoot.hit_r);
        if jump_hit && shoot_hit {
            return BIT_JUMP | BIT_SHOOT;
        }

        let mut best: Option<(u16, f32)> = None;
        for (bit, btn) in buttons {
            if btn.contains(x, y, btn.hit_r) {
                let d = btn.dist2(x, y);
                if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((bit, d));
                }
            }
        }
        if let Some((bit, _)) = best {
            return bit;
        }

        // Slide-out retention: keep the previously owned button while still within 30% outside its hitbox.
        if previous != 0 {
            let mut kept = 0u16;
            for (bit, btn) in buttons {
                if previous & bit != 0 && btn.contains(x, y, btn.hit_r * SLIDE_OUT) {
                    kept |= bit;
                }
            }
            return kept;
        }
        0
    }

    fn update_dpad(&mut self, layout: &TouchLayout, points: &[(u64, f32, f32)]) {
        let dpad = layout.dpad;
        let capture_r = dpad.visual_r * 1.2;
        let retain_r = dpad.visual_r * 1.5;
        let dead_r = dpad.visual_r * 0.18;

        let mut chosen: Option<(u64, f32, f32)> = None;
        if let Some(id) = self.dpad_captured {
            if let Some(p) = points.iter().find(|p| p.0 == id) {
                let dx = p.1 - dpad.cx;
                let dy = p.2 - dpad.cy;
                if dx * dx + dy * dy <= retain_r * retain_r {
                    chosen = Some(*p);
                }
            }
        }
        if chosen.is_none() {
            for p in points {
                if dpad.contains(p.1, p.2, capture_r) {
                    chosen = Some(*p);
                    break;
                }
            }
        }

        let Some((id, x, y)) = chosen else {
            self.dpad_captured = None;
            self.dpad_sector = Dir::None;
            self.dpad_down_frames = 0;
            return;
        };
        self.dpad_captured = Some(id);

        let dx = x - dpad.cx;
        let dy = y - dpad.cy;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < dead_r {
            self.dpad_sector = Dir::None;
            self.dpad_down_frames = 0;
            return;
        }
        if dist > retain_r {
            self.dpad_sector = Dir::None;
            self.dpad_down_frames = 0;
            return;
        }

        let ang = norm_angle(dx, dy);
        let mut sector = raw_sector(ang);
        if self.dpad_sector != Dir::None && sector != self.dpad_sector && angle_in_expanded(ang, self.dpad_sector, 6.0) {
            sector = self.dpad_sector;
        }

        // Drifting from left/right into a down diagonal does not emit down unless > 40° below horizontal.
        if matches!(self.dpad_sector, Dir::Left | Dir::Right) {
            if matches!(sector, Dir::DownLeft | Dir::DownRight) && below_horizontal(ang) <= 40.0 {
                sector = if matches!(sector, Dir::DownLeft) { Dir::Left } else { Dir::Right };
            }
        }

        if sector == Dir::Down {
            if self.dpad_sector == Dir::Down {
                self.dpad_down_frames = self.dpad_down_frames.saturating_add(1);
            } else {
                self.dpad_down_frames = 1;
            }
            if self.dpad_down_frames < 2 {
                // Not yet active. Keep previous non-down direction if any, otherwise none.
                if self.dpad_sector != Dir::Down {
                    sector = if matches!(self.dpad_sector, Dir::None) { Dir::None } else { self.dpad_sector };
                    // Don't lock previous if previous was none; still count frames via a pending marker.
                    // Use DownRight? No. Store pending by keeping down_frames and sector None/previous.
                }
                // If we replaced sector, the next frame sees previous != Down and resets counter.
                // So remember pending pure-down by storing Down only after threshold, but keep counter.
                if self.dpad_down_frames < 2 && sector != Dir::Down {
                    // counter must survive. We'll special-case below by not overwriting counter.
                }
            }
        } else {
            self.dpad_down_frames = 0;
        }

        let pending_down = raw_sector(ang) == Dir::Down && self.dpad_down_frames > 0 && self.dpad_down_frames < 2;
        if pending_down {
            // Keep counting even if output is suppressed.
            self.dpad_sector = sector;
            // Mark pending by leaving counter as-is. Next frame raw down increments only if previous == Down.
            // Force previous marker:
            self.dpad_sector = Dir::Down;
            // But output suppressed:
            let out = if self.dpad_down_frames >= 2 { Dir::Down } else { Dir::None };
            let (l, r, u, d) = out.bits();
            self.state.set_left(l);
            self.state.set_right(r);
            self.state.set_up(u);
            self.state.set_down(d);
            return;
        }

        self.dpad_sector = sector;
        let (l, r, u, d) = sector.bits();
        self.state.set_left(l);
        self.state.set_right(r);
        self.state.set_up(u);
        self.state.set_down(d);
    }
}

impl PlayerController for TouchPlayerController {
    fn update(&mut self, state: &mut SharedGameState, ctx: &mut Context) -> GameResult {
        match state.touch_controls.control_type {
            TouchControlType::None => {
                self.held.clear();
                self.dpad_captured = None;
                self.dpad_sector = Dir::None;
                state.touch_controls.pressed_visual = 0;
                state.touch_controls.dpad_visual = 0;
                self.prev_pressed_visual = 0;
                self.prev_dpad_visual = 0;
            }
            TouchControlType::Dialog => {
                self.state.set_jump(
                    state
                        .touch_controls
                        .point_in(Rect::new_size(
                            0,
                            state.canvas_size.1 as isize / 2,
                            state.canvas_size.0 as isize,
                            state.canvas_size.1 as isize / 2,
                        ))
                        .is_some(),
                );

                if state.touch_controls.points.len() > 1 && self.prev_touch_len != state.touch_controls.points.len() {
                    self.prev_touch_len = state.touch_controls.points.len();
                    self.old_state.set_jump(false);
                }

                let layout = touch_layout::compute(state, ctx);
                let ff = layout.fast_forward;
                let pressed = state.touch_controls.points.iter().any(|p| {
                    ff.contains(p.position.0 as f32, p.position.1 as f32, ff.hit_r)
                });
                self.state.set_inventory(pressed);
                state.touch_controls.pressed_visual = if pressed { BIT_INV } else { 0 };
                state.touch_controls.dpad_visual = 0;
            }
            TouchControlType::Controls => {
                let layout = touch_layout::compute(state, ctx);
                self.state.0 = 0;

                let points: Vec<(u64, f32, f32)> = state
                    .touch_controls
                    .points
                    .iter()
                    .map(|p| (p.id, p.position.0 as f32, p.position.1 as f32))
                    .collect();

                self.update_dpad(&layout, &points);

                let mut next_held: Vec<(u64, u16)> = Vec::new();
                let mut bits = 0u16;
                for (id, x, y) in &points {
                    // A finger captured by the D-Pad does not also press action buttons.
                    if self.dpad_captured == Some(*id) {
                        continue;
                    }
                    let prev = self.held.iter().find(|(hid, _)| hid == id).map(|(_, b)| *b).unwrap_or(0);
                    let assigned = Self::assign_action_buttons(&layout, *x, *y, prev);
                    if assigned != 0 {
                        next_held.push((*id, assigned));
                        bits |= assigned;
                    }
                }
                self.held = next_held;

                self.state.set_jump(bits & BIT_JUMP != 0);
                self.state.set_shoot(bits & BIT_SHOOT != 0);
                self.state.set_prev_weapon(bits & BIT_PREV != 0);
                self.state.set_next_weapon(bits & BIT_NEXT != 0);
                self.state.set_map(bits & BIT_MAP != 0);
                self.state.set_inventory(bits & BIT_INV != 0);
                self.state.set_pause(bits & BIT_PAUSE != 0);

                let dpad_vis = match self.dpad_sector {
                    Dir::None => 0,
                    Dir::Left => 1,
                    Dir::Right => 2,
                    Dir::Up => 3,
                    Dir::Down => 4,
                    Dir::UpLeft => 5,
                    Dir::UpRight => 6,
                    Dir::DownLeft => 7,
                    Dir::DownRight => 8,
                };
                if state.touch_custom.haptic_enabled {
                    let newly_pressed = bits & !self.prev_pressed_visual;
                    if newly_pressed != 0 {
                        touch_layout::trigger_touch_haptic(12);
                    } else if dpad_vis != 0 && self.prev_dpad_visual == 0 {
                        touch_layout::trigger_touch_haptic(10);
                    }
                }
                self.prev_pressed_visual = bits;
                self.prev_dpad_visual = dpad_vis;

                state.touch_controls.pressed_visual = bits;
                state.touch_controls.dpad_visual = dpad_vis;
                if !state.touch_controls.points.is_empty() {
                    state.touch_controls.note_activity();
                }
            }
        }

        if !state.touch_controls.points.is_empty() {
            state.touch_controls.note_activity();
        }

        Ok(())
    }

    fn update_trigger(&mut self) {
        let mut trigger = self.state.0 ^ self.old_state.0;
        trigger &= self.state.0;
        self.old_state = self.state;
        self.trigger = KeyState(trigger);
    }

    fn move_up(&self) -> bool {
        self.state.up()
    }

    fn move_left(&self) -> bool {
        self.state.left()
    }

    fn move_down(&self) -> bool {
        self.state.down()
    }

    fn move_right(&self) -> bool {
        self.state.right()
    }

    fn prev_weapon(&self) -> bool {
        self.state.prev_weapon()
    }

    fn next_weapon(&self) -> bool {
        self.state.next_weapon()
    }

    fn map(&self) -> bool {
        self.state.map()
    }

    fn inventory(&self) -> bool {
        self.state.inventory()
    }

    fn jump(&self) -> bool {
        self.state.jump()
    }

    fn shoot(&self) -> bool {
        self.state.shoot()
    }

    fn skip(&self) -> bool {
        self.state.inventory()
    }

    fn strafe(&self) -> bool {
        // TODO
        false
    }

    fn trigger_up(&self) -> bool {
        self.trigger.up()
    }

    fn trigger_left(&self) -> bool {
        self.trigger.left()
    }

    fn trigger_down(&self) -> bool {
        self.trigger.down()
    }

    fn trigger_right(&self) -> bool {
        self.trigger.right()
    }

    fn trigger_prev_weapon(&self) -> bool {
        self.trigger.prev_weapon()
    }

    fn trigger_next_weapon(&self) -> bool {
        self.trigger.next_weapon()
    }

    fn trigger_map(&self) -> bool {
        self.trigger.map()
    }

    fn trigger_inventory(&self) -> bool {
        self.trigger.inventory()
    }

    fn trigger_jump(&self) -> bool {
        self.trigger.jump()
    }

    fn trigger_shoot(&self) -> bool {
        self.trigger.shoot()
    }

    fn trigger_skip(&self) -> bool {
        self.trigger.inventory()
    }

    fn trigger_strafe(&self) -> bool {
        // TODO
        false
    }

    fn trigger_menu_ok(&self) -> bool {
        self.trigger.jump()
    }

    fn trigger_menu_back(&self) -> bool {
        self.trigger.shoot()
    }

    fn trigger_menu_pause(&self) -> bool {
        self.trigger.pause()
    }

    fn look_up(&self) -> bool {
        self.state.up()
    }

    fn look_left(&self) -> bool {
        self.state.left()
    }

    fn look_down(&self) -> bool {
        self.state.down()
    }

    fn look_right(&self) -> bool {
        self.state.right()
    }

    fn move_analog_x(&self) -> f64 {
        if self.state.left() && self.state.right() {
            0.0
        } else if self.state.left() {
            -1.0
        } else if self.state.right() {
            1.0
        } else {
            0.0
        }
    }

    fn move_analog_y(&self) -> f64 {
        if self.state.up() && self.state.down() {
            0.0
        } else if self.state.up() {
            -1.0
        } else if self.state.down() {
            1.0
        } else {
            0.0
        }
    }

    fn set_rumble(&mut self, _low_freq: u16, _hi_freq: u16, _ticks: u32) {
        // we could probably vibrate the phone? do mobile games do that?
    }
}
