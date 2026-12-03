mod app;
mod canvas;
mod effect;
mod effects;
mod framebuffer;
mod input;
mod kitty;
mod parallel;
mod scene;
mod scenes;
mod sequencer;
mod transition;
mod ui;

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::process::ExitCode;
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::{execute, queue};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, BeginSynchronizedUpdate, EndSynchronizedUpdate,
    EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use app::{App, Mode};
use framebuffer::{ColorMode, HalfBlockWidget};
use kitty::KittyOutput;
use scene::Scene;
use scenes::{build_scenes, find_scene};
use sequencer::Sequencer;
use ui::HudWidget;

const USAGE: &str = "\
A love letter to the demoscene, running entirely in your terminal.

Usage: termdemo [OPTIONS]

Options:
  -i, --interactive       Start in interactive mode (HUD and parameter panel)
  -e, --effect <NAME|N>   Start on one effect and hold it; takes a name, part
                          of a name, or its number in the running order
  -l, --list              List all effects and exit
      --seed <N>          Seed for the per-effect randomisation
      --colors <MODE>     auto (default), truecolor, or 256 for terminals
                          without 24-bit colour
      --pixels            Draw real pixels instead of half-blocks, on terminals
                          with the kitty graphics protocol (kitty, Ghostty)
      --scale <N>         With --pixels: image pixels per half-block pixel,
                          1 to 8 (default: as many as fit in 640x400)
      --fps <N>           Frame rate cap, 10 to 120 (default 60); lower it if
                          the terminal tears or lags on busy effects
  -h, --help              Print this help
  -V, --version           Print the version

Keys: q quit, Space pause, n/p next/previous, PgUp/PgDn skip 10, Home/End
first/last, f hold, Tab mode, h HUD, [ ] select parameter, Up/Down adjust.";

/// While set, [`FrameWriter::flush`] keeps collecting instead of writing.
static HOLD_FRAME: AtomicBool = AtomicBool::new(false);

/// Collects terminal output and hands it to stdout in a single write.
///
/// Rust's stdout flushes at every kilobyte or so, which splits a frame of
/// several hundred kilobytes into hundreds of writes; the terminal repaints
/// between them and the picture tears. Written in one piece, together with
/// the synchronized-update markers, a frame arrives whole.
struct FrameWriter {
    out: io::Stdout,
    pending: Vec<u8>,
}

impl FrameWriter {
    fn new() -> Self {
        Self {
            out: io::stdout(),
            pending: Vec::with_capacity(1 << 20),
        }
    }
}

impl Write for FrameWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if HOLD_FRAME.load(Ordering::Relaxed) || self.pending.is_empty() {
            return Ok(());
        }
        let mut out = self.out.lock();
        let result = out.write_all(&self.pending).and_then(|()| out.flush());
        self.pending.clear();
        result
    }
}

/// What the command line asked for.
struct Options {
    interactive: bool,
    seed: Option<u64>,
    start: Option<usize>,
    /// `None` means detect from the environment.
    colors: Option<ColorMode>,
    fps: f64,
    pixels: bool,
    /// `None` means choose from the terminal size.
    scale: Option<u32>,
}

enum Command {
    Run(Options),
    /// Print this text and exit successfully.
    Print(String),
}

fn parse_args(args: &[String], scenes: &[Scene]) -> Result<Command, String> {
    let mut opts = Options {
        interactive: false,
        seed: None,
        start: None,
        colors: None,
        fps: 60.0,
        pixels: false,
        scale: None,
    };

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Print(USAGE.to_string())),
            "-V" | "--version" => {
                return Ok(Command::Print(format!(
                    "termdemo {}",
                    env!("CARGO_PKG_VERSION")
                )))
            }
            "-l" | "--list" => {
                let list: Vec<String> = scenes
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("{:3}  {}", i + 1, s.effect.name()))
                    .collect();
                return Ok(Command::Print(list.join("\n")));
            }
            "-i" | "--interactive" => opts.interactive = true,
            "--seed" => {
                let value = it.next().ok_or("--seed needs a value")?;
                opts.seed = Some(value.parse::<u64>().map_err(|_| {
                    format!("--seed must be a non-negative integer, got '{}'", value)
                })?);
            }
            "--colors" => {
                let value = it.next().ok_or("--colors needs auto, truecolor or 256")?;
                opts.colors = match value.as_str() {
                    "auto" => None,
                    "truecolor" | "24bit" => Some(ColorMode::TrueColor),
                    "256" => Some(ColorMode::Indexed256),
                    other => {
                        return Err(format!(
                            "--colors must be auto, truecolor or 256, got '{}'",
                            other
                        ))
                    }
                };
            }
            "--pixels" => opts.pixels = true,
            "--scale" => {
                let value = it.next().ok_or("--scale needs a value")?;
                opts.scale = match value.parse::<u32>() {
                    Ok(n) if (kitty::MIN_SCALE..=kitty::MAX_SCALE).contains(&n) => Some(n),
                    _ => {
                        return Err(format!(
                            "--scale must be between {} and {}, got '{}'",
                            kitty::MIN_SCALE,
                            kitty::MAX_SCALE,
                            value
                        ))
                    }
                };
            }
            "--fps" => {
                let value = it.next().ok_or("--fps needs a value")?;
                opts.fps = match value.parse::<u32>() {
                    Ok(n) if (10..=120).contains(&n) => n as f64,
                    _ => return Err(format!("--fps must be between 10 and 120, got '{}'", value)),
                };
            }
            "-e" | "--effect" => {
                let value = it.next().ok_or("--effect needs a name or number")?;
                opts.start = Some(find_scene(scenes, value)?);
            }
            other => return Err(format!("unknown option '{}'", other)),
        }
    }
    if opts.scale.is_some() && !opts.pixels {
        return Err("--scale only applies with --pixels".to_string());
    }
    Ok(Command::Run(opts))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scenes = build_scenes();

    let opts = match parse_args(&args, &scenes) {
        Ok(Command::Run(opts)) => opts,
        Ok(Command::Print(text)) => {
            println!("{}", text);
            return ExitCode::SUCCESS;
        }
        Err(msg) => {
            eprintln!("termdemo: {}\nTry 'termdemo --help'.", msg);
            return ExitCode::from(2);
        }
    };

    let seed = opts.seed.unwrap_or_else(|| {
        let s: u64 = rand::random();
        eprintln!("termdemo: seed {}", s);
        s
    });

    match run_in_terminal(scenes, &opts, seed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("termdemo: {}", err);
            ExitCode::FAILURE
        }
    }
}

fn run_in_terminal(scenes: Vec<Scene>, opts: &Options, seed: u64) -> io::Result<()> {
    // Restore the terminal before printing a panic, otherwise the message is
    // lost on the alternate screen and the shell is left in raw mode.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
        default_hook(info);
    }));

    enable_raw_mode()?;
    // The capability query has to happen before anything else reads input.
    let mut kitty = if opts.pixels {
        match KittyOutput::detect(&mut io::stdout()) {
            Ok(output) => Some(output),
            Err(err) => {
                disable_raw_mode()?;
                return Err(err);
            }
        }
    } else {
        None
    };

    let mut writer = FrameWriter::new();
    execute!(writer, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(writer);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let result = run(&mut terminal, scenes, opts, seed, kitty.as_mut());

    if let Some(output) = kitty.as_mut() {
        output.cleanup(terminal.backend_mut())?;
    }
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Some(output) = &kitty {
        eprintln!("termdemo: pixel frames were sent by {}", output.medium_name());
    }
    result
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<FrameWriter>>,
    scenes: Vec<Scene>,
    opts: &Options,
    seed: u64,
    mut kitty: Option<&mut KittyOutput>,
) -> io::Result<()> {
    let mode = if opts.interactive {
        Mode::Interactive
    } else {
        Mode::AutoPlay
    };

    let mut seq = Sequencer::new(scenes, mode == Mode::AutoPlay, seed);
    if let Some(index) = opts.start {
        // An explicitly requested effect stays up until the user moves on.
        seq.current = index;
        seq.held = true;
    }
    let mut app = App::new(seq, mode);
    let color_mode = opts.colors.unwrap_or_else(ColorMode::detect);

    // Framebuffer pixels per half-block pixel: one, unless drawing an
    // image, which the terminal scales to fill the screen whatever its size.
    let pixels = kitty.is_some();
    let scale_for = |cols: u32, rows: u32| match (pixels, opts.scale) {
        (false, _) => 1,
        (true, Some(scale)) => scale,
        (true, None) => kitty::auto_scale(cols, rows),
    };

    let size = terminal.size()?;
    let scale = scale_for(size.width as u32, size.height as u32);
    app.init(size.width as u32 * scale, size.height as u32 * 2 * scale);

    let target_frame = Duration::from_secs_f64(1.0 / opts.fps);
    // Whether the terminal answers the end-of-frame query (see below).
    let mut wait_for_terminal = true;

    loop {
        let frame_start = std::time::Instant::now();

        app.handle_input()?;
        if app.should_quit {
            return Ok(());
        }

        // Handle resize (guard against zero-size)
        let new_size = terminal.size()?;
        let scale = scale_for(new_size.width as u32, new_size.height as u32);
        let new_w = new_size.width as u32 * scale;
        let new_h = new_size.height as u32 * 2 * scale;
        if new_w > 0 && new_h > 0 && (new_w != app.fb.width || new_h != app.fb.height) {
            app.resize(new_w, new_h);
        }

        if app.fb.width > 0 && app.fb.height > 0 {
            app.update();

            let show_hud = app.show_hud;
            // Send the whole frame, wrapped in synchronized-update markers,
            // as one write. Terminals that support the markers present it
            // atomically; the rest at least receive it in one piece.
            HOLD_FRAME.store(true, Ordering::Relaxed);
            queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
            let half_blocks = kitty.is_none();
            let drawn = terminal.draw(|frame| {
                let area = frame.size();
                if half_blocks {
                    frame.render_widget(
                        HalfBlockWidget {
                            framebuffer: &app.fb,
                            color_mode,
                        },
                        area,
                    );
                }
                if show_hud {
                    frame.render_widget(HudWidget { app: &app }, area);
                }
            });
            HOLD_FRAME.store(false, Ordering::Relaxed);
            drawn?;
            if let Some(output) = kitty.as_deref_mut() {
                // The image goes beneath the (otherwise empty) text layer,
                // so the HUD still shows on top of it.
                output.write_frame(terminal.backend_mut(), &app.fb, new_size.width, new_size.height)?;
            }
            execute!(terminal.backend_mut(), EndSynchronizedUpdate)?;

            // A busy frame is several hundred kilobytes, more than many
            // terminals can take in 60 times a second. Sending frames faster
            // than they are consumed builds a backlog that shows as lag and
            // tearing, so ask the terminal a question after each frame and
            // wait for the answer: it only answers once it has worked
            // through everything sent before. A terminal that never answers
            // is not asked again.
            if wait_for_terminal && crossterm::cursor::position().is_err() {
                wait_for_terminal = false;
            }
        }

        // Frame pacing
        let elapsed = frame_start.elapsed();
        if elapsed < target_frame {
            std::thread::sleep(target_frame - elapsed);
        }
    }
}
