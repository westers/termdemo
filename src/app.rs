use std::time::Instant;

use crate::framebuffer::PixelFramebuffer;
use crate::input::{self, Action};
use crate::sequencer::Sequencer;

/// Key presses needed to sweep a parameter from min to max.
const PARAM_STEPS: f64 = 40.0;
/// Longest time step an effect is ever given, in seconds.
const MAX_DT: f64 = 0.1;
/// Weight of the newest frame in the smoothed HUD timings.
const STATS_SMOOTHING: f64 = 0.1;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    AutoPlay,
    Interactive,
}

pub struct App {
    pub fb: PixelFramebuffer,
    pub sequencer: Sequencer,
    pub mode: Mode,
    pub show_hud: bool,
    pub selected_param: usize,
    pub should_quit: bool,
    /// Smoothed time between frames, including pacing sleep and drawing.
    pub frame_secs: f64,
    /// Smoothed time spent computing the effect itself.
    pub render_secs: f64,
    last_frame: Instant,
}

impl App {
    pub fn new(sequencer: Sequencer, mode: Mode) -> Self {
        Self {
            fb: PixelFramebuffer::new(0, 0),
            sequencer,
            mode,
            show_hud: mode == Mode::Interactive,
            selected_param: 0,
            should_quit: false,
            frame_secs: 1.0 / 60.0,
            render_secs: 0.0,
            last_frame: Instant::now(),
        }
    }

    pub fn init(&mut self, width: u32, height: u32) {
        self.fb.resize(width, height);
        self.sequencer.init(width, height);
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.fb.resize(width, height);
        self.sequencer.resize(width, height);
    }

    pub fn handle_input(&mut self) -> std::io::Result<()> {
        match input::poll_action()? {
            Action::Quit => self.should_quit = true,
            Action::TogglePause => self.sequencer.toggle_pause(),
            Action::ToggleMode => {
                self.mode = match self.mode {
                    Mode::AutoPlay => {
                        self.sequencer.looping = false;
                        self.show_hud = true;
                        Mode::Interactive
                    }
                    Mode::Interactive => {
                        self.sequencer.looping = true;
                        self.show_hud = false;
                        Mode::AutoPlay
                    }
                };
            }
            Action::NextScene => {
                self.sequencer.next_scene();
                self.selected_param = 0;
            }
            Action::PrevScene => {
                self.sequencer.prev_scene();
                self.selected_param = 0;
            }
            Action::GotoScene(idx) => {
                self.sequencer.goto_scene(idx);
                self.selected_param = 0;
            }
            Action::SkipScenes(delta) => {
                let last = self.sequencer.scene_count().saturating_sub(1);
                let target = self
                    .sequencer
                    .current
                    .saturating_add_signed(delta)
                    .min(last);
                self.sequencer.goto_scene(target);
                self.selected_param = 0;
            }
            Action::LastScene => {
                let last = self.sequencer.scene_count().saturating_sub(1);
                self.sequencer.goto_scene(last);
                self.selected_param = 0;
            }
            Action::ToggleHud => self.show_hud = !self.show_hud,
            Action::ToggleHold => self.sequencer.toggle_hold(),
            Action::ParamUp => self.adjust_param(1.0),
            Action::ParamDown => self.adjust_param(-1.0),
            Action::ParamPrev => {
                self.selected_param = self.selected_param.saturating_sub(1);
            }
            Action::ParamNext => {
                if let Some(effect) = self.sequencer.current_effect_mut() {
                    let count = effect.params().len();
                    if count > 0 {
                        self.selected_param = (self.selected_param + 1).min(count - 1);
                    }
                }
            }
            Action::None => {}
        }
        Ok(())
    }

    pub fn update(&mut self) {
        let now = Instant::now();
        let frame = now.duration_since(self.last_frame).as_secs_f64();
        self.last_frame = now;

        // A stall (slow init, suspended terminal) must not reach the effects
        // as one huge step, which blows up the physics simulations.
        let dt = frame.min(MAX_DT);
        self.sequencer.update(dt, &mut self.fb.pixels);

        let render = now.elapsed().as_secs_f64();
        self.frame_secs += (frame - self.frame_secs) * STATS_SMOOTHING;
        self.render_secs += (render - self.render_secs) * STATS_SMOOTHING;
    }

    /// Move the selected parameter by one step in `direction` (+1.0 / -1.0).
    /// A step is a fixed fraction of the parameter's range, so every
    /// parameter takes the same number of key presses end to end.
    fn adjust_param(&mut self, direction: f64) {
        if self.mode != Mode::Interactive {
            return;
        }
        if let Some(effect) = self.sequencer.current_effect_mut() {
            let params = effect.params();
            if let Some(param) = params.get(self.selected_param) {
                let step = (param.max - param.min) / PARAM_STEPS;
                let new_val =
                    (param.value + direction * step).clamp(param.min, param.max);
                let name = param.name.clone();
                effect.set_param(&name, new_val);
            }
        }
    }
}
