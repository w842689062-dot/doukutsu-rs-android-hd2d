use crate::common::Rect;
use crate::entity::GameEntity;
use crate::framework::context::Context;
use crate::framework::error::GameResult;
use crate::game::frame::Frame;
use crate::game::shared_game_state::SharedGameState;
use crate::input::touch_controls::TouchControlType;
use crate::game::player::Player;
use crate::game::scripting::tsc::text_script::ScriptMode;

pub struct StageSelect {
    pub current_teleport_slot: u8,
    prev_teleport_slot: u8,
    stage_select_text_y_pos: usize,
    tick: usize,
}

impl StageSelect {
    pub fn new() -> StageSelect {
        StageSelect {
            current_teleport_slot: 0,
            prev_teleport_slot: 0,
            stage_select_text_y_pos: 54,
            tick: 0,
        }
    }

    pub fn reset(&mut self) {
        self.stage_select_text_y_pos = 54;
        self.tick = 0;
    }
}

impl GameEntity<(&mut Context, &mut Player, &mut Player)> for StageSelect {
    fn tick(&mut self, state: &mut SharedGameState, (ctx, player1, player2): (&mut Context, &mut Player, &mut Player)) -> GameResult {
        state.touch_controls.control_type = TouchControlType::None;

        let slot_count = state.teleporter_slots.iter()
            .filter(|&&(index, _event_num)| index != 0)
            .count();

        if slot_count <= self.current_teleport_slot as usize {
            self.current_teleport_slot = 0;
        }

        if self.stage_select_text_y_pos > 46 {
            self.stage_select_text_y_pos -= 1;
        }

        let left_pressed = player1.controller.trigger_left() || player2.controller.trigger_left();
        let right_pressed = player1.controller.trigger_right() || player2.controller.trigger_right();
        let mut ok_pressed = player1.controller.trigger_jump() || player1.controller.trigger_menu_ok()
            || player2.controller.trigger_jump() || player2.controller.trigger_menu_ok();
        let mut cancel_pressed = player1.controller.trigger_shoot() || player2.controller.trigger_shoot();

        if left_pressed {
            if self.current_teleport_slot == 0 {
                self.current_teleport_slot = slot_count.saturating_sub(1) as u8;
            } else {
                self.current_teleport_slot -= 1;
            }
        } else if right_pressed {
            if self.current_teleport_slot == slot_count.saturating_sub(1) as u8 {
                self.current_teleport_slot = 0;
            } else {
                self.current_teleport_slot += 1;
            }
        }

        if self.prev_teleport_slot != self.current_teleport_slot {
            self.prev_teleport_slot = self.current_teleport_slot;
            state.sound_manager.play_sfx(1);
            if let Some(&(index, _event_num)) = state.teleporter_slots.get(self.current_teleport_slot as usize) {
                state.textscript_vm.start_script(1000 + index);
            } else {
                state.textscript_vm.start_script(1000);
            }
        }

        if state.settings.touch_controls {
            let slot_offset = ((state.canvas_size.0 - 40.0 * slot_count as f32) / 2.0).floor();
            let mut slot_rect;

            for i in 0..slot_count {
                slot_rect = Rect::new_size(slot_offset as isize + i as isize * 40 - 2, 64 - 8, 36, 32);

                if state.touch_controls.consume_click_in(slot_rect) {
                    if self.current_teleport_slot as usize == i {
                        ok_pressed = true;
                    } else {
                        state.sound_manager.play_sfx(1);
                        self.current_teleport_slot = i as u8;
                    }

                    break;
                }
            }

            let (_, off_top, off_right, _) = crate::framework::graphics::screen_insets_scaled(ctx, state.scale);
            slot_rect = crate::input::touch_controls::close_button_bounds(state.canvas_size.0, off_top, off_right);

            if state.touch_controls.consume_click_in(slot_rect) {
                state.sound_manager.play_sfx(5);
                cancel_pressed = true;
            }
        }

        if ok_pressed || cancel_pressed {
            self.reset();
            state.textscript_vm.set_mode(ScriptMode::Map);
            // Closing the teleporter (X / cancel) drops the script instead of
            // running its trailing <END, which is what normally clears the
            // "interacted" condition set by the Down press. Leaving it set made
            // the still-overlapping teleporter NPC restart its event at once,
            // looping forever. Clear it here like <END does.
            player1.cond.set_interacted(false);
            player2.cond.set_interacted(false);
            state.control_flags.set_tick_world(true);
            state.control_flags.set_control_enabled(true);
            state.control_flags.set_interactions_disabled(false);

            if ok_pressed {
                if let Some(&(_index, event_num)) = state.teleporter_slots.get(self.current_teleport_slot as usize) {
                    state.textscript_vm.start_script(event_num);
                }
            }
        }

        self.tick += 1;

        Ok(())
    }

    fn draw(&self, state: &mut SharedGameState, ctx: &mut Context, _frame: &Frame) -> GameResult {
        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "StageImage")?;

        let slot_count = state.teleporter_slots.iter()
            .filter(|&&(index, _event_num)| index != 0)
            .count();
        let slot_offset = ((state.canvas_size.0 - 40.0 * slot_count as f32) / 2.0).floor();
        let mut slot_rect = Rect::new(0, 0, 0, 0);

        for i in 0..slot_count {
            let index = state.teleporter_slots[i].0;

            slot_rect.left = 32 * (index as u16 % 8);
            slot_rect.top = 16 * (index as u16 / 8);
            slot_rect.right = slot_rect.left + 32;
            slot_rect.bottom = slot_rect.top + 16;

            batch.add_rect(slot_offset + i as f32 * 40.0, 64.0, &slot_rect);
        }

        batch.draw(ctx)?;

        let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "TextBox")?;

        batch.add_rect((state.canvas_size.0 / 2.0) - 32.0, self.stage_select_text_y_pos as f32, &state.constants.textscript.stage_select_text);
        if slot_count > 0 {
            batch.add_rect(slot_offset + self.current_teleport_slot as f32 * 40.0, 64.0, &state.constants.textscript.cursor[self.tick / 2 % 2]);
        }

        batch.draw(ctx)?;

        if state.settings.touch_controls {
            let (_, off_top, off_right, _) = crate::framework::graphics::screen_insets_scaled(ctx, state.scale);

            let close_rect = Rect { left: 110, top: 110, right: 128, bottom: 128 };
            let batch = state.texture_set.get_or_load_batch(ctx, &state.constants, "builtin/touch")?;

            batch.add_rect(state.canvas_size.0 - off_right - 30.0, 12.0 + off_top, &close_rect);
            batch.draw(ctx)?;
        }

        Ok(())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::scripting::tsc::text_script::TextScriptExecutionState;
    use crate::input::touch_controls::TouchEvent;

    /// Mirrors Player::tick_npc_collisions: an interactable NPC the player still
    /// overlaps starts its event again while the "interacted" condition (set by
    /// the Down press that opened the dialogue) is on and interactions are enabled.
    fn teleporter_would_restart(player: &Player, state: &SharedGameState) -> bool {
        player.cond.interacted()
            && !state.control_flags.interactions_disabled()
            && state.control_flags.control_enabled()
    }

    struct Env {
        ctx: Context,
        state: SharedGameState,
        p1: Player,
        p2: Player,
        ss: StageSelect,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    /// imgui allows one active context per process, so tests that build a Context run one at a time.
    
    /// Arthur's House: Down on the teleporter ran #0500
    /// `<KEY<MSG是传送装置。<NOD<SLP<NOD<END`, and <SLP opened the stage select.
    fn setup(slots: &[(u16, u16)]) -> Env {
        let guard = crate::TEST_CONTEXT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ctx = Context::new();
        ctx.headless = true;
        crate::framework::filesystem::mount_vfs(&mut ctx, Box::new(crate::data::builtin_fs::BuiltinFS::new()));
        let mut state = SharedGameState::new(&mut ctx).expect("state");
        state.settings.touch_controls = true;
        state.canvas_size = (426.0, 240.0);
        state.teleporter_slots = slots.to_vec();
        let mut p1 = Player::new(&mut state, &mut ctx);
        let mut p2 = Player::new(&mut state, &mut ctx);
        p1.cond.set_interacted(true);
        p2.cond.set_interacted(true);
        state.textscript_vm.set_mode(ScriptMode::StageSelect);
        state.textscript_vm.state = TextScriptExecutionState::Running(1000, 0);
        state.control_flags.set_control_enabled(false);
        state.control_flags.set_interactions_disabled(true);
        Env { ctx, state, p1, p2, ss: StageSelect::new(), _guard: guard }
    }

    impl Env {
        fn tick(&mut self) {
            self.ss.tick(&mut self.state, (&mut self.ctx, &mut self.p1, &mut self.p2)).unwrap();
        }

        fn close_center(&self) -> (f64, f64) {
            let b = crate::input::touch_controls::close_button_bounds(self.state.canvas_size.0, 0.0, 0.0);
            ((b.left + b.right) as f64 / 2.0, (b.top + b.bottom) as f64 / 2.0)
        }

        fn slot_center(&self, i: usize, count: usize) -> (f64, f64) {
            let off = ((self.state.canvas_size.0 - 40.0 * count as f32) / 2.0).floor() as f64;
            (off + i as f64 * 40.0 - 2.0 + 18.0, 64.0 - 8.0 + 16.0)
        }
    }

    fn assert_closed_without_restart(env: &Env) {
        assert_eq!(env.state.textscript_vm.mode, ScriptMode::Map, "stage select must close");
        assert!(env.state.control_flags.control_enabled());
        assert!(!env.state.control_flags.interactions_disabled());
        assert!(!env.p1.cond.interacted(), "closing must clear the interacted condition like <END");
        assert!(!env.p2.cond.interacted());
        assert!(
            !teleporter_would_restart(&env.p1, &env.state),
            "teleporter event would restart immediately -> infinite loop"
        );
    }

    #[test]
    fn quick_tap_on_x_closes_and_does_not_restart_teleporter() {
        // No destinations unlocked: "尚未取得传送许可。"
        let mut env = setup(&[]);
        let (x, y) = env.close_center();
        // Quick tap: Down and Up arrive in the same event poll, before the UI ticks.
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 1, x, y });
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 1 });
        env.tick();
        assert_closed_without_restart(&env);
        assert_eq!(env.state.textscript_vm.state, TextScriptExecutionState::Ended);
        env.state.touch_controls.end_frame_touch_ui();

        // Next frames: nothing re-opens the stage select or the dialogue by itself.
        for _ in 0..5 {
            assert!(!teleporter_would_restart(&env.p1, &env.state));
            env.state.touch_controls.end_frame_touch_ui();
        }
    }

    #[test]
    fn held_tap_on_x_closes_and_finger_stays_ui_owned() {
        let mut env = setup(&[]);
        let (x, y) = env.close_center();
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 2, x, y });
        env.tick();
        assert_closed_without_restart(&env);
        env.state.touch_controls.end_frame_touch_ui();
        // Step 3.2: the finger that closed the overlay cannot fall through to Pause.
        let touch_id = env.state.touch_controls.points[0].touch_id;
        assert!(env.state.touch_controls.is_ui_owned(touch_id));
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 2 });
        env.state.touch_controls.end_frame_touch_ui();
        assert!(!teleporter_would_restart(&env.p1, &env.state));
    }

    #[test]
    fn x_close_with_unlocked_destinations_does_not_restart_or_warp() {
        let mut env = setup(&[(1, 6001), (2, 6002)]);
        let (x, y) = env.close_center();
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 3, x, y });
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 3 });
        env.tick();
        assert_closed_without_restart(&env);
        // Cancel must not start a destination event.
        assert_eq!(env.state.textscript_vm.state, TextScriptExecutionState::Ended);
    }

    #[test]
    fn tapping_selected_destination_starts_its_event() {
        let mut env = setup(&[(1, 6001), (2, 6002)]);
        let (x, y) = env.slot_center(0, 2);
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 4, x, y });
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 4 });
        env.tick();
        assert_eq!(env.state.textscript_vm.mode, ScriptMode::Map);
        assert_eq!(env.state.textscript_vm.state, TextScriptExecutionState::Running(6001, 0));
        assert!(!env.p1.cond.interacted());
    }

    #[test]
    fn tapping_other_destination_only_moves_cursor() {
        let mut env = setup(&[(1, 6001), (2, 6002)]);
        let (x, y) = env.slot_center(1, 2);
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 5, x, y });
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 5 });
        env.tick();
        assert_eq!(env.state.textscript_vm.mode, ScriptMode::StageSelect, "first tap selects, does not warp");
        assert_eq!(env.ss.current_teleport_slot, 1);
        env.state.touch_controls.end_frame_touch_ui();
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 5 });

        // Second tap on the now-selected slot confirms it.
        env.state.touch_controls.apply_event(TouchEvent::Down { id: 6, x, y });
        env.state.touch_controls.apply_event(TouchEvent::Up { id: 6 });
        env.tick();
        assert_eq!(env.state.textscript_vm.mode, ScriptMode::Map);
        assert_eq!(env.state.textscript_vm.state, TextScriptExecutionState::Running(6002, 0));
    }

    #[test]
    fn idle_stage_select_keeps_waiting() {
        let mut env = setup(&[]);
        env.tick();
        assert_eq!(env.state.textscript_vm.mode, ScriptMode::StageSelect);
        assert!(env.p1.cond.interacted());
    }
}
