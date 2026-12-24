//! The heart that the window and the tests share. It turns what happens in a window into input for the panels, and what
//! they say into a picture. So a test presses the same keys and sees the same pixels as a person.

use crate::app::{App, Page};
use crate::panels::start::{COVER, COVER_SIZE};
use crate::pictures::Pictures;
use crate::play::{Play, Rules};
use crate::prefs::Prefs;
use crate::work::{Host, sentence};
use crate::{look, look::Look};
use egui::{ClippedPrimitive, Context, OutputCommand, Pos2, RawInput, Rect, TexturesDelta, vec2};
use gpu::{Gpu, Texture};
use panels::Painter;
use renderer::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use window::tool::{self, Pointer, State};

/// What the window has to do after a frame.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// Until then, nobody needs another frame, unless something happens.
    pub wait: Duration,
    pub pointer: Pointer,
    pub copied: Option<String>,
    /// Where somebody writes, in pixels: x, y, width and height. Windows shows its lists of letters there.
    pub writing: Option<[f64; 4]>,
    /// The pointer stays where it is, and the window only says how the hand moves.
    pub hold: bool,
}

/// How long the parts of a frame took on the processor, in milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    pub panels: f32,
    pub shapes: f32,
    pub world: f32,
    pub paint: f32,
}
impl Times {
    pub fn sum(&self) -> f32 {
        self.panels + self.shapes + self.world + self.paint
    }
}

pub struct Studio {
    pub app: App,
    pub times: Times,
    gpu: Arc<Gpu>,
    context: Context,
    painter: Painter,
    pictures: Pictures,
    ears: Ears,
    /// The last thought, until somebody paints it.
    parts: Vec<ClippedPrimitive>,
    textures: TexturesDelta,
    points: f32,
    /// Something is still on its way to the card.
    more: bool,
    /// Which project the pictures belong to.
    opened: u64,
    tidied: f64,
    /// Projects that are on their way to the disk.
    closing: Vec<JoinHandle<()>>,
}

use panels::input::{Ears, pointer};
fn context() -> Context {
    let context = Context::default();
    context.set_fonts(look::fonts());
    look::letters::install(&context);
    context.options_mut(|options| {
        // These keys belong to Studio.
        options.zoom_with_keyboard = false;
    });
    context
}

impl Drop for Studio {
    fn drop(&mut self) {
        // The last frame may have had no picture. egui wants to hear that this is no mistake.
        self.textures.clear();
    }
}

impl Studio {
    /// `folder` keeps the settings. `wake` may be called from any thread, and lets the window think again.
    pub fn new(
        gpu: Arc<Gpu>,
        prefs: Prefs,
        folder: Option<PathBuf>,
        rules: Rules,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Studio, Error> {
        let mut painter = Painter::new(&gpu)?;
        let (pictures, pictured) = Pictures::new(&gpu, &mut painter)?;
        let app = App::new(Host::new(prefs, pictured, wake), folder, rules);
        Ok(Studio {
            app,
            times: Times::default(),
            gpu,
            context: context(),
            painter,
            pictures,
            ears: Ears::focused(),
            parts: Vec::new(),
            textures: TexturesDelta::default(),
            points: 1.0,
            more: false,
            opened: 0,
            tidied: 0.0,
            closing: Vec::new(),
        })
    }

    /// Goes on with another card, after the old one was lost. The project does not notice.
    pub fn renew(&mut self, gpu: Arc<Gpu>) -> Result<(), Error> {
        let mut painter = Painter::new(&gpu)?;
        let (pictures, pictured) = Pictures::new(&gpu, &mut painter)?;
        self.textures.clear();
        (self.gpu, self.painter, self.pictures, self.context) = (gpu, painter, pictures, context());
        (self.app.host.pictures, self.parts) = (pictured, Vec::new());
        self.app.look_again();
        Ok(())
    }

    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }
    pub fn context(&self) -> &Context {
        &self.context
    }
    pub fn look(&self) -> Look {
        if self.app.host.prefs.ink { Look::INK } else { Look::PAPER }
    }

    /// Something is still on its way to the card.
    pub fn is_loading(&self) -> bool {
        self.more
    }

    /// Lets the card finish older frames, so that the next one knows the newest input.
    pub fn wait(&mut self) -> Result<(), Error> {
        self.pictures.wait(&self.gpu)?;
        Ok(self.painter.wait(&self.gpu)?)
    }

    /// Hears what has happened, and decides what the window looks like. `now` is in seconds. `paste` says what somebody
    /// has copied, in any program.
    pub fn think(
        &mut self,
        events: &[tool::Event],
        state: &State,
        now: f64,
        paste: impl Fn() -> Option<String>,
    ) -> Answer {
        let began = Instant::now();
        let scale = state.scale as f32 * self.context.zoom_factor();
        let input = self.input(events, state, now, scale, paste);
        if state.size.0 == 0 || state.size.1 == 0 {
            // Nobody sees the window. The world goes on without it.
            self.app.hear();
            self.leave();
            return Answer { wait: Duration::from_millis(500), ..Answer::default() };
        }
        let context = self.context.clone();
        let output = context.run_ui(input, |ui| self.app.frame(ui));
        self.times.panels = began.elapsed().as_secs_f32() * 1e3;
        let began = Instant::now();
        self.points = output.pixels_per_point;
        self.parts = context.tessellate(output.shapes, output.pixels_per_point);
        self.textures.append(output.textures_delta);
        self.times.shapes = began.elapsed().as_secs_f32() * 1e3;
        self.leave();
        if now - self.tidied > 5.0 {
            self.tidied = now;
            if let Some(work) = self.app.work_mut().filter(|work| !work.view.is_busy()) {
                work.tidy();
            }
        }

        let said = output.platform_output;
        let copied = said.commands.into_iter().find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text),
            _ => None,
        });
        let writing = said.ime.map(|ime| {
            let place = ime.cursor_rect;
            [place.left(), place.top(), place.width().max(1.0), place.height()].map(|v| f64::from(v * self.points))
        });
        let plays = self.app.play.as_ref().is_some_and(|play| play.holds);
        let mut wait = output.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        if self.app.is_moving() || self.more {
            wait = Duration::ZERO;
        }
        Answer {
            // The desk is tidied now and then, also if nobody touches anything.
            wait: wait.min(Duration::from_secs(5)),
            pointer: pointer(said.cursor_icon),
            copied,
            writing,
            hold: self.app.host.hold || plays,
        }
    }

    /// Paints what the last thought was.
    pub fn draw(&mut self, target: &Texture) -> Result<(), Error> {
        let began = Instant::now();
        let gpu = self.gpu.clone();
        let mut more = false;
        let App { host, page, play, opened, .. } = &mut self.app;
        if self.opened != *opened {
            self.opened = *opened;
            self.pictures.forget();
        }
        let here = play.as_ref().is_some_and(Play::is_here);
        host.pictures.print_on(!host.prefs.ink);
        if let Some((size, pixels)) = play.as_mut().and_then(Play::picture) {
            self.pictures.show(&gpu, &mut self.painter, size, &pixels)?;
        }
        if let Page::Work(work) = page {
            if !here {
                more |= self.pictures.draw(&gpu, &mut self.painter, work, self.points)?;
            }
            self.times.world = began.elapsed().as_secs_f32() * 1e3;
            if !work.view.is_busy() {
                let doc = &work.doc;
                more |= self.pictures.draw_small(&gpu, &mut self.painter, doc, &mut host.pictures)?;
            }
        }
        let began = Instant::now();
        let ground = self.look().ground;
        let textures = std::mem::take(&mut self.textures);
        self.painter.paint(&gpu, target, self.points, ground, &self.parts, textures)?;
        self.times.paint = began.elapsed().as_secs_f32() * 1e3;
        self.more = more;
        Ok(())
    }

    /// Brings a project that somebody has left to the disk, with a picture for the first page.
    fn leave(&mut self) {
        let Some((mut work, closed)) = self.app.leaving.take() else { return };
        let cover = self.pictures.cover(&self.gpu, &mut work, COVER_SIZE);
        let (trouble, wake) = (self.app.trouble.clone(), self.app.host.wake.clone());
        let thread = std::thread::spawn(move || {
            let root = work.doc.editor().root().to_owned();
            if let Some(cover) = cover {
                let _ = cover.save(&root.join(COVER));
            }
            if let Err(why) = work.doc.close() {
                let _ = trouble.send(format!("The last changes were not saved: {}", sentence(&why)));
            }
            // Whoever wants to open the same project again waits for this.
            drop(closed);
            wake();
        });
        self.closing.retain(|thread| !thread.is_finished());
        self.closing.push(thread);
    }

    /// Saves everything before the program ends. If that does not work, it says so and stays once.
    pub fn end(&mut self) -> bool {
        self.app.close();
        self.leave();
        for thread in self.closing.drain(..) {
            let _ = thread.join();
        }
        self.app.save_prefs();
        self.app.hear();
        self.app.host.notices.is_empty()
    }

    // --------------------------------------------------------------------------------------------- what happens

    fn input(
        &mut self,
        events: &[tool::Event],
        state: &State,
        now: f64,
        scale: f32,
        paste: impl Fn() -> Option<String>,
    ) -> RawInput {
        let mut input = RawInput {
            time: Some(now),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(state.size.0 as f32, state.size.1 as f32) / scale)),
            max_texture_side: Some(self.gpu.max_texture_side() as usize),
            ..RawInput::default()
        };
        let id = input.viewport_id;
        input.viewports.entry(id).or_default().native_pixels_per_point = Some(state.scale as f32);
        for event in events {
            if self.for_the_game(event) {
                continue;
            }
            match event {
                tool::Event::FilesAbove(n) => self.app.files_above = *n,
                tool::Event::Files(files) => {
                    self.app.files_above = 0;
                    self.app.import(files.clone());
                }
                tool::Event::Close => self.app.quits = true,
                _ => self.ears.hear(&self.context, event, scale, &paste, &mut input.events),
            }
        }
        input.focused = self.ears.focus;
        input
    }

    /// While somebody plays, the game gets the keys and the mouse. A few keys always belong to Studio.
    fn for_the_game(&mut self, event: &tool::Event) -> bool {
        let Some(play) = self.app.play.as_mut().filter(|play| play.holds) else { return false };
        match event {
            tool::Event::Key { label: Some(label), down, .. } => {
                if label == "Escape" {
                    if *down {
                        play.hold(false);
                    }
                    return true;
                }
                if label.starts_with('F') && label.len() > 1 {
                    return false;
                }
                play.hear(event);
                true
            }
            tool::Event::Focus(focus) => {
                if !focus {
                    play.hold(false);
                }
                false
            }
            tool::Event::Held(_) | tool::Event::Close | tool::Event::Files(_) | tool::Event::FilesAbove(_) => false,
            _ => {
                play.hear(event);
                true
            }
        }
    }
}
