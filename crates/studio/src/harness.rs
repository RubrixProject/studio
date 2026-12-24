//! Studio without a window. It gets the same events as a window would send, and gives back the same picture. So every
//! test, every screenshot and every measurement goes through the whole program, and nobody's desktop is disturbed.

use crate::app::Page;
use crate::look::places;
use crate::play::Rules;
use crate::prefs::Prefs;
use crate::studio::{Answer, Studio, Times};
use crate::work::Work;
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use gpu::{Format, Gpu, Texture, TextureSpec};
use renderer::Error;
use scenes::Picture;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use window::Place;
use window::tool::{Button, Event, Held, State};

pub struct Harness {
    pub studio: Studio,
    pub answer: Answer,
    state: State,
    target: Texture,
    /// Everything until the next frame.
    events: Vec<Event>,
    held: Held,
    /// Where the pointer is, in points.
    at: Pos2,
    now: f64,
    /// So much time passes between two frames.
    pub beat: f64,
    wakes: Arc<AtomicBool>,
    /// What the frames so far took.
    pub log: Vec<Times>,
    /// Whether everything can be found by its name. Measurements do without, because a window does so too.
    pub names: bool,
    /// Nobody looks at the picture, so there is none. Everything else goes on as always.
    pub blind: bool,
    pub copied: Option<String>,
}

type Outcome<T = ()> = Result<T, String>;
fn words(why: Error) -> String {
    format!("{why}")
}

impl Harness {
    /// A window of `size` pixels on a screen where everything is `scale` times as large.
    pub fn new(gpu: Arc<Gpu>, size: (u32, u32), scale: f64, prefs: Prefs) -> Outcome<Harness> {
        places::watch();
        let wakes = Arc::new(AtomicBool::new(false));
        let wake = wakes.clone();
        let rules = Rules { quiet: true, ..Rules::default() };
        let studio =
            Studio::new(gpu.clone(), prefs, None, rules, Arc::new(move || wake.store(true, Ordering::Release)));
        let studio = studio.map_err(words)?;
        let place = Place { x: 0, y: 0, width: size.0, height: size.1, large: false, whole: false };
        Ok(Harness {
            studio,
            answer: Answer::default(),
            state: State { size, scale, place, focus: true, holds_mouse: false },
            target: target(&gpu, size)?,
            events: Vec::new(),
            held: Held::default(),
            at: Pos2::ZERO,
            now: 0.0,
            beat: 1.0 / 60.0,
            wakes,
            log: Vec::new(),
            names: true,
            blind: false,
            copied: None,
        })
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f64) -> Outcome {
        (self.state.size, self.state.scale) = (size, scale);
        self.target = target(self.studio.gpu(), size)?;
        Ok(())
    }
    pub fn now(&self) -> f64 {
        self.now
    }
    /// Pixels for each point.
    pub fn points(&self) -> f32 {
        self.studio.context().pixels_per_point()
    }

    // ------------------------------------------------------------------------------------------------- frames

    /// One frame, exactly as the window does it.
    pub fn frame(&mut self) -> Outcome {
        let events = std::mem::take(&mut self.events);
        self.wakes.store(false, Ordering::Release);
        self.studio.wait().map_err(words)?;
        self.now += self.beat;
        let pasted = self.copied.clone();
        if self.names {
            places::watch()
        } else {
            places::stop()
        }
        self.answer = self.studio.think(&events, &self.state, self.now, || pasted.clone());
        if self.answer.copied.is_some() {
            self.copied = self.answer.copied.clone();
        }
        if !self.blind {
            self.studio.draw(&self.target).map_err(words)?;
        }
        self.log.push(self.studio.times);
        Ok(())
    }
    pub fn frames(&mut self, n: usize) -> Outcome {
        (0..n).try_for_each(|_| self.frame())
    }
    /// Until something is true. Threads and other programs need real time, so this waits for real.
    pub fn until(&mut self, what: &str, mut ready: impl FnMut(&mut Studio) -> bool) -> Outcome {
        let began = Instant::now();
        loop {
            self.frame()?;
            if ready(&mut self.studio) {
                return Ok(());
            }
            if began.elapsed() > Duration::from_secs(60) {
                return Err(format!("waited a minute for this: {what}"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// Until nobody asks for another frame any more: animations are over, and all pictures are there.
    pub fn settle(&mut self) -> Outcome {
        let mut quiet = 0;
        for _ in 0..2000 {
            self.frame()?;
            let busy = self.answer.wait < Duration::from_millis(250) || self.wakes.load(Ordering::Acquire);
            quiet = if busy { 0 } else { quiet + 1 };
            if quiet > 2 {
                return Ok(());
            }
            if quiet == 0 && self.studio.is_loading() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        Err("it never comes to rest".into())
    }

    /// What the window shows.
    pub fn picture(&mut self) -> Outcome<Picture> {
        let (width, height) = self.state.size;
        let pixels = self.studio.gpu().read_texture(&self.target).map_err(|why| why.to_string())?;
        Ok(Picture { width, height, pixels })
    }
    pub fn save(&mut self, path: &Path) -> Outcome {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|why| why.to_string())?;
        }
        self.picture()?.save(path).map_err(|why| why.to_string())
    }

    // ------------------------------------------------------------------------------------------------- projects

    pub fn open(&mut self, folder: &Path) -> Outcome {
        self.studio.app.open(folder);
        self.until("a project", |studio| !matches!(studio.app.page, Page::Opening { .. }))?;
        if self.studio.app.work().is_none() {
            let said: Vec<&str> = self.studio.app.host.notices.iter().map(|n| n.text.as_str()).collect();
            return Err(said.join(". "));
        }
        self.settle()
    }
    /// Only for tests that have opened a project.
    pub fn work(&mut self) -> &mut Work {
        match &mut self.studio.app.page {
            Page::Work(work) => work,
            _ => panic!("no project is open"),
        }
    }

    // ------------------------------------------------------------------------------------------------- hands

    /// Where something is that has a name: a button, a row or a tile.
    pub fn place(&self, name: &str) -> Outcome<Rect> {
        places::find(name).ok_or_else(|| {
            let mut all = places::names();
            all.sort();
            format!("nothing here is called {name}. There are: {}", all.join(", "))
        })
    }
    /// Where the world is.
    pub fn world(&self) -> Rect {
        self.studio.app.world
    }
    /// A place in the world, from 0 to 1 in both directions.
    pub fn spot(&self, x: f32, y: f32) -> Pos2 {
        let world = self.world();
        world.min + vec2(world.width() * x, world.height() * y)
    }

    pub fn point(&mut self, at: Pos2) -> &mut Harness {
        self.at = at;
        let pixels = at.to_vec2() * self.points();
        self.events.push(Event::Pointer(f64::from(pixels.x), f64::from(pixels.y)));
        self
    }
    pub fn at(&self) -> Pos2 {
        self.at
    }
    pub fn button(&mut self, button: Button, down: bool) -> &mut Harness {
        self.events.push(Event::Button { button, down });
        self
    }
    /// How the hand moves while the pointer is held.
    pub fn motion(&mut self, by: Vec2) -> &mut Harness {
        self.events.push(Event::Motion(f64::from(by.x), f64::from(by.y)));
        self
    }
    pub fn wheel(&mut self, lines: f64) -> &mut Harness {
        self.events.push(Event::Wheel { lines: true, by: (0.0, lines) });
        self
    }
    pub fn hold(&mut self, shift: bool, ctrl: bool, alt: bool) -> &mut Harness {
        self.held = Held { shift, ctrl, alt };
        self.events.push(Event::Held(self.held));
        self
    }
    pub fn event(&mut self, event: Event) -> &mut Harness {
        self.events.push(event);
        self
    }

    /// Points at something, and presses and releases a button there.
    pub fn click_at(&mut self, at: Pos2, button: Button) -> Outcome {
        self.point(at).frame()?;
        self.button(button, true).frame()?;
        self.button(button, false).frame()?;
        self.frame()
    }
    pub fn click(&mut self, name: &str) -> Outcome {
        let at = self.place(name)?.center();
        self.click_at(at, Button::Left)
    }
    pub fn right_click(&mut self, name: &str) -> Outcome {
        let at = self.place(name)?.center();
        self.click_at(at, Button::Right)
    }
    pub fn double_click(&mut self, name: &str) -> Outcome {
        let at = self.place(name)?.center();
        self.point(at).frame()?;
        for down in [true, false, true, false] {
            self.button(Button::Left, down).frame()?;
        }
        self.frame()
    }
    /// Moves the pointer in even steps, one for each frame.
    pub fn glide(&mut self, to: Pos2, steps: usize) -> Outcome {
        let from = self.at;
        for n in 1..=steps {
            self.point(from + (to - from) * (n as f32 / steps as f32)).frame()?;
        }
        Ok(())
    }
    /// Drags with the left button from one place to another.
    pub fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) -> Outcome {
        self.point(from).frame()?;
        self.button(Button::Left, true).frame()?;
        self.glide(to, steps)?;
        self.button(Button::Left, false).frame()?;
        self.frame()
    }

    /// Presses keys such as `Ctrl+D` or `Escape` and releases them again.
    pub fn key(&mut self, keys: &str) -> Outcome {
        let old = self.held;
        let mut held = old;
        let mut parts: Vec<&str> = keys.split('+').collect();
        let last = parts.pop().unwrap_or_default();
        for part in parts {
            match part {
                "Ctrl" => held.ctrl = true,
                "Shift" => held.shift = true,
                "Alt" => held.alt = true,
                _ => return Err(format!("{part} is no key that somebody holds")),
            }
        }
        self.hold(held.shift, held.ctrl, held.alt);
        self.press(last, true).frame()?;
        self.press(last, false).hold(old.shift, old.ctrl, old.alt).frame()
    }
    /// One key by what stands on it. It stays down until somebody releases it.
    pub fn press(&mut self, key: &str, down: bool) -> &mut Harness {
        let label = match key {
            "Comma" => ",",
            "Plus" => "+",
            "Minus" => "-",
            key => key,
        };
        let one = label.len() == 1;
        let label = if one { label.to_lowercase() } else { label.to_owned() };
        let place = one.then(|| format!("Key{}", label.to_uppercase()));
        self.events.push(Event::Key { label: Some(label), place, down, repeated: false });
        self
    }
    pub fn write(&mut self, text: &str) -> Outcome {
        for letter in text.chars() {
            self.events.push(Event::Text(letter.to_string()));
        }
        self.frame()
    }
    /// Clicks into a field, replaces what stands there, and is done with it.
    pub fn enter(&mut self, field: &str, text: &str) -> Outcome {
        self.enter_at(self.place(field)?.center(), text)
    }
    pub fn enter_at(&mut self, field: Pos2, text: &str) -> Outcome {
        self.click_at(field, Button::Left)?;
        self.key("Ctrl+A")?;
        self.write(text)?;
        self.key("Enter")
    }
}

fn target(gpu: &Gpu, (width, height): (u32, u32)) -> Outcome<Texture> {
    let spec = TextureSpec::new("window", Format::Plain, width.max(1), height.max(1)).target();
    gpu.texture(&spec).map_err(|why| why.to_string())
}

/// The middle of a rectangle, moved by so many of its own sizes.
pub fn inside(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(rect.left() + rect.width() * x, rect.top() + rect.height() * y)
}
