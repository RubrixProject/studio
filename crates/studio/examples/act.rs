//! Does in Studio what a file says, without a window, and keeps pictures of it. For looking at the interface while
//! working on it, and for films.
//!
//!     cargo run --release -p studio --example act -- FILE [--size 1600x900] [--scale 1.0] [--backend dx12]
//!
//! Every line is one step: a word and what it needs. Names are those that `look::places` knows. `@0.5,0.4` is a place
//! in the world, and `300,200` one in the window.

use gpu::{Backend, Gpu, Settings};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use studio::harness::Harness;
use studio::prefs::Prefs;
use studio::stage::Target;
use studio::work::Question;
use studio::{app::Page, commands};
use window::tool::{Button, Event};

type Outcome<T = ()> = Result<T, String>;

/// A film in the making. ffmpeg gets every frame.
struct Film {
    child: Child,
    size: (u32, u32),
    /// Every so many frames of the program become one of the film.
    every: usize,
    seen: usize,
}

struct Act {
    hands: Harness,
    film: Option<Film>,
    folder: PathBuf,
}

/// Words, with quotes around those that have spaces.
fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let (mut word, mut quoted, mut any) = (String::new(), false, false);
    for letter in line.chars() {
        match letter {
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            letter => {
                word.push(letter);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

fn two(text: &str) -> Option<egui::Pos2> {
    let (x, y) = text.split_once(',')?;
    Some(egui::pos2(x.parse().ok()?, y.parse().ok()?))
}

/// An arrow for films, because without a window there is none.
fn arrow(picture: &mut scenes::Picture, at: egui::Pos2, scale: f32) {
    const EDGE: [(f32, f32); 7] =
        [(0.0, 0.0), (0.0, 16.0), (3.8, 12.6), (6.4, 18.6), (8.9, 17.5), (6.3, 11.7), (11.4, 11.3)];
    let inside = |x: f32, y: f32| {
        let mut odd = false;
        for n in 0..EDGE.len() {
            let ((ax, ay), (bx, by)) = (EDGE[n], EDGE[(n + 1) % EDGE.len()]);
            if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
                odd = !odd;
            }
        }
        odd
    };
    let near = |x: f32, y: f32| {
        let around =
            [(-1.1, 0.0), (1.1, 0.0), (0.0, -1.1), (0.0, 1.1), (-0.8, -0.8), (0.8, 0.8), (0.8, -0.8), (-0.8, 0.8)];
        around.iter().any(|(dx, dy)| inside(x + dx, y + dy))
    };
    for row in -2..(21.0 * scale) as i32 {
        for column in -2..(14.0 * scale) as i32 {
            let (px, py) = (at.x as i32 + column, at.y as i32 + row);
            if px < 0 || py < 0 || px >= picture.width as i32 || py >= picture.height as i32 {
                continue;
            }
            let (x, y) = ((column as f32 + 0.5) / scale, (row as f32 + 0.5) / scale);
            let value = if inside(x, y) {
                20
            } else if near(x, y) {
                250
            } else {
                continue;
            };
            let start = (py as usize * picture.width as usize + px as usize) * 4;
            picture.pixels[start..start + 3].fill(value);
        }
    }
}

impl Act {
    fn frame(&mut self) -> Outcome {
        self.hands.frame()?;
        let Some(film) = &mut self.film else { return Ok(()) };
        film.seen += 1;
        if !film.seen.is_multiple_of(film.every) {
            return Ok(());
        }
        let mut picture = self.hands.picture()?;
        if (picture.width, picture.height) != film.size {
            return Err("a film cannot change its size".into());
        }
        if !self.hands.answer.hold {
            let points = self.hands.points();
            arrow(&mut picture, self.hands.at() * points, points);
        }
        let input = film.child.stdin.as_mut().ok_or("ffmpeg does not listen")?;
        input.write_all(&picture.pixels).map_err(|why| why.to_string())
    }
    fn frames(&mut self, n: usize) -> Outcome {
        (0..n).try_for_each(|_| self.frame())
    }

    fn place(&self, name: &str) -> Outcome<egui::Pos2> {
        if let Some(at) = name.strip_prefix('@').and_then(two) {
            return Ok(self.hands.spot(at.x, at.y));
        }
        // A point next to a name: `Move+40,0`.
        if let Some((name, by)) = name.split_once('+')
            && let Some(by) = two(by)
        {
            return Ok(self.hands.place(name)?.center() + by.to_vec2());
        }
        // A part of a place: `Position[0.2,0.5]`.
        if let Some((name, at)) = name.strip_suffix(']').and_then(|name| name.split_once('['))
            && let Some(at) = two(at)
        {
            return Ok(studio::harness::inside(self.hands.place(name)?, at.x, at.y));
        }
        if let Some(at) = two(name) {
            return Ok(at);
        }
        Ok(self.hands.place(name)?.center())
    }
    /// People need a moment to get somewhere, and a film shows it.
    fn go(&mut self, to: egui::Pos2) -> Outcome {
        let from = self.hands.at();
        let steps =
            if self.film.is_some() { ((to - from).length() / 26.0).ceil().clamp(8.0, 34.0) as usize } else { 1 };
        for n in 1..=steps {
            let t = n as f32 / steps as f32;
            let soft = t * t * (3.0 - 2.0 * t);
            self.hands.point(from + (to - from) * soft);
            self.frame()?;
        }
        Ok(())
    }
    fn press(&mut self, button: Button, times: usize) -> Outcome {
        let slow = if self.film.is_some() { 3 } else { 1 };
        for _ in 0..times {
            self.hands.button(button, true);
            self.frames(slow)?;
            self.hands.button(button, false);
            self.frames(slow)?;
        }
        self.frame()
    }

    fn step(&mut self, words: &[String]) -> Outcome {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let number = |text: &str| text.parse::<f32>().map_err(|_| format!("{text} is no number"));
        match words[..] {
            ["open", folder] => self.hands.open(Path::new(folder)),
            // Where a new project shall be. A person chooses it in a dialog.
            ["place", folder] => {
                self.hands.studio.app.answer(Question::New, vec![folder.into()]);
                self.hands.frames(2)
            }
            ["size", width, height, scale] => {
                let size = (number(width)? as u32, number(height)? as u32);
                self.hands.resize(size, f64::from(number(scale)?))?;
                self.hands.frames(2)
            }
            ["theme", name] => {
                self.hands.studio.app.host.prefs.ink = name == "ink";
                self.hands.frames(2)
            }
            ["zoom", by] => {
                self.hands.studio.app.host.prefs.zoom = number(by)?;
                self.hands.frames(2)
            }
            ["point", to] => {
                let to = self.place(to)?;
                self.go(to)
            }
            ["click" | "right" | "double" | "middle", at] => {
                let to = self.place(at)?;
                self.go(to)?;
                let button = match words[0] {
                    "right" => Button::Right,
                    "middle" => Button::Middle,
                    _ => Button::Left,
                };
                self.press(button, if words[0] == "double" { 2 } else { 1 })
            }
            ["drag", from, to] | ["drag", from, to, _] => {
                let from = self.place(from)?;
                self.go(from)?;
                // The end may be a way from the beginning: `by:40,-20`.
                let to = match to.strip_prefix("by:").and_then(two) {
                    Some(by) => from + by.to_vec2(),
                    None => self.place(to)?,
                };
                let steps = words.get(3).map_or(Ok(24.0), |n| number(n))?.max(1.0) as usize;
                self.hands.button(Button::Left, true);
                self.frame()?;
                for n in 1..=steps {
                    let t = n as f32 / steps as f32;
                    self.hands.point(from + (to - from) * (t * t * (3.0 - 2.0 * t)));
                    self.frame()?;
                }
                self.hands.button(Button::Left, false);
                self.frames(2)
            }
            ["down" | "up", button] => {
                let button = match button {
                    "right" => Button::Right,
                    "middle" => Button::Middle,
                    _ => Button::Left,
                };
                self.hands.button(button, words[0] == "down");
                self.frame()
            }
            ["motion", x, y, frames] => {
                let by = egui::vec2(number(x)?, number(y)?);
                for _ in 0..number(frames)? as usize {
                    self.hands.motion(by);
                    self.frame()?;
                }
                Ok(())
            }
            ["wheel", lines] => {
                self.hands.wheel(f64::from(number(lines)?));
                self.frame()
            }
            ["key", keys] => {
                self.hands.key(keys)?;
                self.frame()
            }
            ["press" | "release", key] => {
                self.hands.press(key, words[0] == "press");
                self.frame()
            }
            ["hold"] => {
                self.hands.hold(false, false, false);
                self.frame()
            }
            ["hold", keys] => {
                self.hands.hold(keys.contains("Shift"), keys.contains("Ctrl"), keys.contains("Alt"));
                self.frame()
            }
            ["write", text] => {
                for letter in text.chars() {
                    self.hands.write(&letter.to_string())?;
                    if self.film.is_some() {
                        self.frames(3)?;
                    }
                }
                Ok(())
            }
            ["enter", field, text] => {
                let to = self.place(field)?;
                self.go(to)?;
                self.hands.enter_at(to, text)
            }
            ["run", name] => {
                let spec =
                    commands::ALL.iter().find(|s| s.name == name).ok_or(format!("no command is called {name}"))?;
                self.hands.studio.app.host.command(spec.command);
                self.frames(2)
            }
            // Without looking for it. Several names choose several objects.
            ["choose", ref names @ ..] if !names.is_empty() => {
                let work = self.hands.work();
                let seen = work.seen();
                let mut found = Vec::new();
                for name in names {
                    let one = work.doc.project().records.iter().find(|(id, record)| {
                        record.name() == *name && work.doc.node(**id).is_some_and(|node| Some(node.scene) == seen)
                    });
                    found.push(Target::object(*one.ok_or(format!("no object is called {name}"))?.0));
                }
                work.choose(found);
                self.frames(2)
            }
            // Files from another program, above the window and then let go.
            ["above", n] => {
                self.hands.event(Event::FilesAbove(number(n)? as usize));
                self.frames(2)
            }
            ["bring", ref files @ ..] if !files.is_empty() => {
                let files = files.iter().map(PathBuf::from).collect();
                self.hands.event(Event::FilesAbove(0)).event(Event::Files(files));
                self.frames(2)
            }
            // Somebody else works on the open project: the command line runs the operations in a file.
            ["agent", file] => {
                let own = std::env::current_exe().map_err(|why| why.to_string())?;
                let kit = own.parent().and_then(Path::parent).map(|p| p.join("kit")).ok_or("where is kit?")?;
                let work = self.hands.work();
                let project = work.doc.editor().root().to_owned();
                let before = work.doc.editor().revision().map(str::to_owned);
                let done = Command::new(kit).arg(project).arg("run").arg(format!("@{file}")).output();
                let done = done.map_err(|why| format!("kit does not start: {why}"))?;
                if !done.status.success() {
                    return Err(String::from_utf8_lossy(&done.stderr).into_owned());
                }
                while self.hands.work().doc.editor().revision() == before.as_deref() {
                    self.frame()?;
                }
                Ok(())
            }
            ["frames", n] => self.frames(number(n)? as usize),
            ["settle"] => self.hands.settle(),
            // Games need real time.
            ["wait", seconds] => {
                let mut next = Instant::now();
                for _ in 0..(number(seconds)? * 60.0) as usize {
                    self.frame()?;
                    next += Duration::from_micros(16_667);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
                Ok(())
            }
            ["playing"] => self.hands.until("a game", |studio| {
                studio
                    .app
                    .play
                    .as_ref()
                    .is_none_or(|play| play.seen || matches!(play.state, studio::play::State::Failed(_)))
            }),
            ["names"] => {
                let mut all = studio::look::places::names();
                all.sort();
                println!("{}", all.join(" | "));
                Ok(())
            }
            ["say"] => {
                let app = &self.hands.studio.app;
                for notice in &app.host.notices {
                    println!("notice: {} {}", notice.text, notice.more);
                }
                if let Page::Work(work) = &app.page {
                    let undo = &work.doc.editor().history().undo;
                    let last = undo.last().and_then(|past| past.at_hand()).map(|change| change.label.clone());
                    let choice = work.doc.choice();
                    let names: Vec<&str> = choice.objects.iter().take(4).map(|t| work.doc.name(t.source())).collect();
                    let (all, item) = (choice.objects.len(), choice.item.map(|id| work.doc.name(id)));
                    println!("steps: {}, last {last:?}, chosen {all} {names:?} {item:?}", undo.len());
                }
                println!("times: {:?}, wait {:?}", self.hands.studio.times, self.hands.answer.wait);
                Ok(())
            }
            ["picture", name] => {
                let path = self.folder.join(name);
                self.hands.save(&path)
            }
            ["film", name] | ["film", name, _] => {
                let every = words.get(2).map_or(Ok(2.0), |n| number(n))?.max(1.0) as usize;
                let picture = self.hands.picture()?;
                let size = (picture.width, picture.height);
                let path = self.folder.join(name);
                let child = Command::new("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
                    .args(["-s", &format!("{}x{}", size.0, size.1), "-r", &(60 / every).to_string(), "-i", "-"])
                    .args(["-c:v", "libx264", "-preset", "slow", "-crf", "17", "-pix_fmt", "yuv420p"])
                    .args(["-movflags", "+faststart"])
                    .arg(path)
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|why| format!("ffmpeg does not start: {why}"))?;
                self.film = Some(Film { child, size, every, seen: 0 });
                Ok(())
            }
            ["cut"] => {
                let Some(mut film) = self.film.take() else { return Ok(()) };
                drop(film.child.stdin.take());
                film.child.wait().map(|_| ()).map_err(|why| why.to_string())
            }
            _ => Err("nobody knows this step".into()),
        }
    }
}

fn run() -> Outcome {
    let mut file = None;
    let (mut size, mut scale, mut backend, mut folder) = ((1600, 900), 1.0, Backend::Dx12, PathBuf::from("."));
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut next = || words.next().ok_or(format!("{word} needs something"));
        match word.as_str() {
            "--size" => {
                let text = next()?;
                let (x, y) = text.split_once('x').ok_or("a size looks like 1600x900")?;
                size = (x.parse().map_err(|_| "no width")?, y.parse().map_err(|_| "no height")?);
            }
            "--scale" => scale = next()?.parse().map_err(|_| "no scale")?,
            "--into" => folder = PathBuf::from(next()?),
            "--backend" => {
                backend = match next()?.as_str() {
                    "vulkan" => Backend::Vulkan,
                    "warp" => Backend::Warp,
                    _ => Backend::Dx12,
                }
            }
            _ => file = Some(PathBuf::from(word)),
        }
    }
    let file = file.ok_or("which file?")?;
    let text = std::fs::read_to_string(&file).map_err(|why| format!("{}: {why}", file.display()))?;
    let gpu = Arc::new(Gpu::open(&Settings::new(backend)).map_err(|why| why.to_string())?);
    let hands = Harness::new(gpu, size, scale, Prefs::default())?;
    let mut act = Act { hands, film: None, folder };
    act.hands.frames(2)?;
    for (n, line) in text.lines().enumerate() {
        let words = split(line.trim());
        if words.is_empty() || words[0].starts_with('#') {
            continue;
        }
        act.step(&words).map_err(|why| format!("line {}: {}: {why}", n + 1, line.trim()))?;
    }
    act.hands.studio.end();
    Ok(())
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
