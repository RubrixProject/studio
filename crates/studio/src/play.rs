//! Trying out the game. It never runs inside of Studio: the same sandboxed process as everywhere else runs and draws
//! it. Studio shows its pictures, hands over what the player does, and reads what the game says.
//!
//! A game gets a copy of the scene. So nothing that happens in it changes the project, and nothing that somebody
//! changes in the project disturbs the game.

use crate::work::Level;
use authoring::{Build, Id};
use game_interface::description::{Description, Kind as Holds, Table};
use kit::runtime;
use seat::{Opening, PLAYER, Screen};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use supervisor::{Event, Inbox, Input, Rows, Running, Setup, Start, Supervisor};
use window::controls::{Controls, KEYS, MICE, MOUSE};
use window::tool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In the place of the world.
    Here,
    /// In a window of its own, the way players see it.
    Window,
    /// A room on this computer, and a window for each player.
    Together,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// The scene becomes a level.
    Building,
    Starting,
    Running,
    Failed(String),
}

/// How games are started. Tests change it.
#[derive(Clone, Debug)]
pub struct Rules {
    pub backend: String,
    /// Windows are outside of every monitor, and nobody hears anything.
    pub quiet: bool,
    pub players: usize,
}
impl Default for Rules {
    fn default() -> Rules {
        Rules { backend: "dx12".into(), quiet: false, players: 2 }
    }
}

/// What the game does, once a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulse {
    pub tick: u64,
    pub hz: u32,
    /// Milliseconds of one tick: usually, and the longest one.
    pub tick_ms: [f32; 2],
    /// Pictures in a second.
    pub pictures: f32,
    /// Bytes of the whole process.
    pub memory: u64,
}

/// What a room and the players in it report about their connection, once a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub name: Arc<str>,
    /// Names and values, for people.
    pub facts: Vec<(&'static str, String)>,
    pub gone: bool,
}

/// One page of a table of the running game.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub table: usize,
    pub first: u32,
    pub rows: Rows,
}

/// Something that the background has to say.
enum News {
    Says {
        from: Arc<str>,
        level: Level,
        text: String,
        tick: Option<u64>,
    },
    /// The room is open, and this is how to get there.
    Open(String),
    Runs(Option<Arc<Description>>),
    Pulse(Pulse),
    Counts(Vec<u32>),
    Page(Page),
    Facts(Line),
    Failed(String),
    Ended(String),
}

/// Whoever hears it sends it on, and wakes the window.
#[derive(Clone)]
struct Voice {
    send: SyncSender<News>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Voice {
    /// Returns whether somebody still listens.
    fn tell(&self, news: News) -> bool {
        let there = self.send.send(news).is_ok();
        (self.wake)();
        there
    }
    /// A line that may get lost if there are too many. A game that writes without end must not stop anything.
    fn say(&self, from: &Arc<str>, level: Level, text: impl Into<String>, tick: Option<u64>) {
        let news = News::Says { from: from.clone(), level, text: text.into(), tick };
        if !matches!(self.send.try_send(news), Err(TrySendError::Full(_))) {
            (self.wake)();
        }
    }
}

/// So long, a room may take until it is open.
const PATIENCE: Duration = Duration::from_secs(30);

/// So many lines and facts wait for the window at most.
const WAITING: usize = 4000;

/// A picture of the game: size, and four bytes for each pixel.
pub type Shown = ((u32, u32), Vec<u8>);

/// What the window and the game leave for each other.
struct Desk {
    stop: AtomicBool,
    pause: AtomicBool,
    /// So many single ticks while the game is paused.
    steps: AtomicU32,
    controls: Mutex<Controls>,
    size: Mutex<(u32, u32)>,
    /// The newest picture, until the window takes it. Only then, the game draws another one.
    picture: Mutex<Option<Shown>>,
    taken: Condvar,
    /// The table and the first row that somebody looks at.
    asked: Mutex<Option<(usize, u32)>>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program of the engine with a window or a room.
struct Program {
    name: Arc<str>,
    child: Child,
    /// It ends when this closes, also if Studio itself has ended.
    _attached: Option<ChildStdin>,
}

/// Something under way: from the wish to play until somebody is back at the project.
pub struct Play {
    pub kind: Kind,
    pub state: State,
    pub scene: Id,
    /// The state of the project that the game was made of.
    pub version: u64,
    pub since: Instant,
    pub pulse: Pulse,
    pub lines: Vec<Line>,
    /// The tables of the game. Nobody knows them if it runs in its own window.
    pub tables: Option<Arc<Description>>,
    pub counts: Vec<u32>,
    pub page: Page,
    /// The mouse and the keys belong to the game.
    pub holds: bool,
    pub held_since: Instant,
    /// How often it has failed and gone on.
    pub failures: u32,
    /// There was a picture already.
    pub seen: bool,
    rules: Rules,
    desk: Option<Arc<Desk>>,
    programs: Vec<Program>,
    /// Players who wait until their room is open.
    visitors: Vec<std::process::Command>,
    voice: Voice,
    news: Option<Receiver<News>>,
}

impl Play {
    pub fn new(kind: Kind, scene: Id, version: u64, rules: Rules, wake: Arc<dyn Fn() + Send + Sync>) -> Play {
        let (send, news) = sync_channel(WAITING);
        Play {
            kind,
            state: State::Building,
            scene,
            version,
            since: Instant::now(),
            pulse: Pulse::default(),
            lines: Vec::new(),
            tables: None,
            counts: Vec::new(),
            page: Page::default(),
            holds: false,
            held_since: Instant::now(),
            failures: 0,
            seen: false,
            rules,
            desk: None,
            programs: Vec::new(),
            visitors: Vec::new(),
            voice: Voice { send, wake },
            news: Some(news),
        }
    }

    pub fn is_here(&self) -> bool {
        self.kind == Kind::Here
    }
    pub fn fail(&mut self, why: impl Into<String>) {
        self.end();
        self.state = State::Failed(why.into());
    }

    /// The level is ready, so the game can begin. `size` is the place for its pictures in pixels.
    pub fn start(&mut self, title: &str, root: &Path, build: &Build, size: (u32, u32)) {
        self.state = State::Starting;
        let begun = match self.kind {
            Kind::Here => self.start_here(title, root, build, size),
            Kind::Window => self.start_window(root, build),
            Kind::Together => self.start_room(root, build),
        };
        if let Err(why) = begun {
            self.fail(why);
        }
    }

    fn start_here(&mut self, title: &str, root: &Path, build: &Build, size: (u32, u32)) -> Result<(), String> {
        let module = runtime::module(root, build)?;
        let name: Arc<str> = module.file_stem().unwrap_or_default().to_string_lossy().into();
        let module = std::fs::read(&module).map_err(|e| format!("cannot read {}: {e}", module.display()))?;
        let mut setup = Setup::new(runtime::helper("player")?, runtime::work()?);
        setup.level = std::fs::read(&build.file).map_err(|e| format!("cannot read the level: {e}"))?;
        // Drawing needs more than the game itself.
        setup.besides = 1 << 30;
        setup.prepare = (self.rules.backend != "warp").then(|| self.rules.backend.clone().into_bytes());
        let size = fair(size);
        let opening = Opening {
            sound: !self.rules.quiet,
            look: [0.0, -0.18],
            ..Opening::new(title, &self.rules.backend, Screen::Asked(size.0, size.1))
        };
        let mut controls = Controls::new(Instant::now());
        controls.look_to(opening.look);
        let desk = Arc::new(Desk {
            stop: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            steps: AtomicU32::new(0),
            controls: Mutex::new(controls),
            size: Mutex::new(size),
            picture: Mutex::new(None),
            taken: Condvar::new(),
            asked: Mutex::new(None),
        });
        self.desk = Some(desk.clone());
        let start = Start { seed: 1, argument: runtime::argument(build), scenery: None };
        let voice = self.voice.clone();
        let work = move || {
            if let Err(why) = run(&desk, setup, opening, &name, module, start, &voice) {
                voice.tell(News::Failed(why));
            }
        };
        // Nobody waits for its end. While a game compiles it cannot stop, and the window has to go on.
        std::thread::Builder::new()
            .name("game".into())
            .spawn(work)
            .map_err(|e| format!("cannot start a thread: {e}"))?;
        Ok(())
    }

    /// Everything that both programs with windows understand.
    fn program(&self, program: &str, root: &Path, build: &Build) -> Result<std::process::Command, String> {
        let mut command = runtime::program(program)?;
        command
            .arg(runtime::module(root, build)?)
            .arg("--level")
            .arg(&build.file)
            .arg("--folder")
            .arg(runtime::work()?);
        command.args(["--argument", &runtime::argument(build), "--seed", "1", "--ticks", "0", "--attached"]);
        Ok(command)
    }
    fn windowed(&self, command: &mut std::process::Command) {
        command.args(["--backend", &self.rules.backend]);
        match self.rules.quiet {
            true => command.args(["--away", "640x360", "--silent"]),
            false => command.arg("--window"),
        };
    }

    fn start_window(&mut self, root: &Path, build: &Build) -> Result<(), String> {
        let mut command = self.program("run-game", root, build)?;
        command.arg("--json");
        self.windowed(&mut command);
        self.launch("Game", command, |voice, name, line| {
            let text = line["text"].as_str().unwrap_or_default();
            let tick = line["tick"].as_u64();
            match line["event"].as_str().unwrap_or_default() {
                "ready" => {
                    voice.tell(News::Runs(None));
                    voice.say(name, Level::Good, text, tick);
                }
                "log" => {
                    // The text begins with a word for the level, for people who read a terminal.
                    let level = line["level"].as_str().unwrap_or_default();
                    voice.say(name, level_of(level), text.get(8..).unwrap_or(text), tick);
                }
                "restarted" => voice.say(name, Level::Bad, text, tick),
                "gave up" | "failed" => drop(voice.tell(News::Failed(text.into()))),
                "ended" => voice.say(name, Level::Plain, text, tick),
                "summary" => {}
                _ => voice.say(name, Level::Warning, text, tick),
            }
        })
    }

    fn start_room(&mut self, root: &Path, build: &Build) -> Result<(), String> {
        let mut room = self.program("session", root, build)?;
        room.args(["--listen", "127.0.0.1:0", "--follow"]);
        for _ in 0..self.rules.players {
            let mut visitor = self.program("session", root, build)?;
            visitor.arg("--follow");
            self.windowed(&mut visitor);
            self.visitors.push(visitor);
        }
        self.launch("Room", room, |voice, name, line| match line["invite"].as_str() {
            Some(invite) => drop(voice.tell(News::Open(invite.to_owned()))),
            None => session_line(voice, name, line),
        })
    }
    fn let_visitors_in(&mut self, invite: &str) -> Result<(), String> {
        for (n, mut visitor) in std::mem::take(&mut self.visitors).into_iter().enumerate() {
            visitor.args(["--join", invite]);
            self.launch(&format!("Player {}", n + 1), visitor, |voice, name, line| {
                if line.get("joined").is_some() {
                    voice.tell(News::Runs(None));
                }
                session_line(voice, name, line);
            })?;
        }
        Ok(())
    }

    fn launch(
        &mut self,
        name: &str,
        mut command: std::process::Command,
        hear: impl Fn(&Voice, &Arc<str>, &Value) + Send + 'static,
    ) -> Result<(), String> {
        let name: Arc<str> = name.into();
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start the program of the engine: {e}"))?;
        let attached = child.stdin.take();
        if let Some(out) = child.stdout.take() {
            let (voice, name) = (self.voice.clone(), name.clone());
            std::thread::spawn(move || {
                each_line(out, |line| {
                    if let Ok(line) = serde_json::from_str::<Value>(line) {
                        hear(&voice, &name, &line);
                    }
                });
            });
        }
        if let Some(out) = child.stderr.take() {
            let (voice, name) = (self.voice.clone(), name.clone());
            std::thread::spawn(move || each_line(out, |line| voice.say(&name, Level::Bad, line, None)));
        }
        self.programs.push(Program { name, child, _attached: attached });
        Ok(())
    }

    /// Hears what has happened. `write` takes lines for the output. Returns whether the game is over, and why.
    pub fn think(&mut self, mut write: impl FnMut(&str, Level, String, Option<u64>)) -> Option<String> {
        let mut over = None;
        let news: Vec<News> =
            self.news.as_ref().map(|news| news.try_iter().take(WAITING).collect()).unwrap_or_default();
        for news in news {
            match news {
                News::Says { from, level, text, tick } => write(&from, level, text, tick),
                News::Open(invite) => {
                    if let Err(why) = self.let_visitors_in(&invite) {
                        write("Studio", Level::Bad, why.clone(), None);
                        self.fail(why);
                    }
                }
                News::Runs(tables) => {
                    self.tables = tables.or(self.tables.take());
                    if self.state == State::Starting {
                        self.state = State::Running;
                    }
                }
                News::Pulse(pulse) => self.pulse = pulse,
                News::Counts(counts) => self.counts = counts,
                News::Page(page) => self.page = page,
                News::Facts(line) => match self.lines.iter_mut().find(|l| l.name == line.name) {
                    Some(old) => *old = line,
                    None => self.lines.push(line),
                },
                News::Failed(why) => {
                    write("Studio", Level::Bad, why.clone(), None);
                    self.failures += 1;
                    self.state = State::Failed(why);
                    self.holds = false;
                }
                News::Ended(why) => over = Some(why),
            }
        }
        if !self.visitors.is_empty() && self.since.elapsed() > PATIENCE {
            self.fail("The room did not open. The output may say why");
        }
        // Somebody may have closed a window.
        let mut gone = Vec::new();
        self.programs.retain_mut(|program| match program.child.try_wait() {
            Ok(None) => true,
            ended => {
                gone.push((program.name.clone(), ended.ok().flatten().is_some_and(|status| status.success())));
                false
            }
        });
        for (name, well) in gone {
            if let Some(line) = self.lines.iter_mut().find(|l| l.name == name) {
                line.gone = true;
            }
            let failed = matches!(self.state, State::Failed(_));
            if !well && !failed && self.kind != Kind::Window {
                write("Studio", Level::Bad, format!("{name} has stopped. The lines above may say why"), None);
            }
            // Without its last visitor, or without its room, a game is over.
            let visitors = self.programs.iter().any(|p| &*p.name != "Room");
            if !visitors || &*name == "Room" {
                if self.state == State::Starting {
                    self.fail(format!("{name} has stopped before the game began"));
                } else if !failed {
                    over = Some("The game has ended".into());
                }
            }
        }
        over
    }

    // ------------------------------------------------------------------------------------------ what the player does

    /// Hands something to the game that happened in the window.
    pub fn hear(&mut self, event: &tool::Event) {
        let Some(desk) = self.desk.as_ref().filter(|_| self.holds) else { return };
        let mut controls = lock(&desk.controls);
        let now = Instant::now();
        let (source, down) = match event {
            tool::Event::Motion(right, down) => return controls.turn(right * MOUSE, down * MOUSE),
            tool::Event::Focus(false) => {
                controls.release_all(now);
                return;
            }
            tool::Event::Key { place: Some(place), down, .. } => {
                (KEYS.iter().position(|(name, _)| name == place), *down)
            }
            tool::Event::Button { button, down } => {
                let n = match button {
                    tool::Button::Left => 0,
                    tool::Button::Right => 1,
                    _ => return,
                };
                (Some(KEYS.len() + n), *down)
            }
            _ => return,
        };
        let Some(source) = source else { return };
        match KEYS.iter().map(|k| k.1).chain(MICE).nth(source) {
            Some(means) if down => controls.press(source, means, now),
            _ => controls.release(source),
        }
    }
    /// The game gets the mouse and the keys, or gives them back.
    pub fn hold(&mut self, hold: bool) {
        self.holds = hold && self.state == State::Running && self.desk.is_some();
        if self.holds {
            self.held_since = Instant::now();
        }
        if let Some(desk) = self.desk.as_ref().filter(|_| !self.holds) {
            lock(&desk.controls).release_all(Instant::now());
        }
    }

    pub fn is_paused(&self) -> bool {
        self.desk.as_ref().is_some_and(|desk| desk.pause.load(Relaxed))
    }
    pub fn pause(&self, pause: bool) {
        if let Some(desk) = &self.desk {
            desk.pause.store(pause, Relaxed);
            desk.taken.notify_all();
        }
    }
    /// One tick more while the game is paused.
    pub fn step(&self) {
        if let Some(desk) = &self.desk {
            desk.steps.fetch_add(1, Relaxed);
            desk.taken.notify_all();
        }
    }

    // --------------------------------------------------------------------------------------------- what can be seen

    pub fn resize(&self, size: (u32, u32)) {
        if let Some(desk) = &self.desk {
            *lock(&desk.size) = fair(size);
        }
    }
    /// The newest picture, if nobody has seen it yet.
    pub fn picture(&mut self) -> Option<Shown> {
        let desk = self.desk.as_ref()?;
        let picture = lock(&desk.picture).take()?;
        desk.taken.notify_all();
        self.seen = true;
        Some(picture)
    }
    /// From now on, the rows from `first` on are read a few times in a second.
    pub fn look_at(&self, rows: Option<(usize, u32)>) {
        if let Some(desk) = &self.desk {
            *lock(&desk.asked) = rows;
        }
    }

    /// Ends everything that runs. Programs get a moment to close their windows.
    pub fn end(&mut self) {
        self.holds = false;
        // Whoever has something to say must not wait for us.
        self.news = None;
        if let Some(desk) = self.desk.take() {
            desk.stop.store(true, Relaxed);
            desk.taken.notify_all();
        }
        self.visitors.clear();
        let programs = std::mem::take(&mut self.programs);
        let mut children: Vec<Child> = programs.into_iter().map(|program| program.child).collect();
        if !children.is_empty() {
            let wait = move || {
                let limit = Instant::now() + Duration::from_secs(3);
                for child in &mut children {
                    while matches!(child.try_wait(), Ok(None)) {
                        if Instant::now() > limit {
                            let _ = child.kill();
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
            };
            std::thread::spawn(wait);
        }
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        self.end();
    }
}

/// A picture has at least one pixel, and not more than the process of a game would draw.
fn fair((width, height): (u32, u32)) -> (u32, u32) {
    let (width, height) = (width.clamp(64, 3840), height.clamp(36, 3840));
    if width * height > 3840 * 2160 { (3840, 2160) } else { (width, height) }
}

fn level_of(name: &str) -> Level {
    match name {
        "error" => Level::Bad,
        "warning" => Level::Warning,
        "debug" => Level::Debug,
        _ => Level::Plain,
    }
}

/// Reads line by line. Very long ones are cut, because nobody knows what is in them.
fn each_line(from: impl Read, mut hear: impl FnMut(&str)) {
    const LONGEST: u64 = 64 << 10;
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match from.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end();
                if !text.is_empty() {
                    hear(text);
                }
            }
        }
    }
}

/// What `session --follow` writes, for the room as for the players.
fn session_line(voice: &Voice, name: &Arc<str>, line: &Value) {
    if let Some(text) = line["log"].as_str() {
        voice.say(name, level_of(line["level"].as_str().unwrap_or_default()), text, line["tick"].as_u64());
        return;
    }
    if let Some(reason) = line["reason"].as_str() {
        voice.say(name, Level::Bad, format!("The room failed and goes on: {reason}"), line["restored"].as_u64());
        return;
    }
    let now = &line["now"];
    let number = |what: &str| now[what].as_f64().unwrap_or(0.0);
    let whole = |what: &str| (number(what) as u64).to_string();
    let facts = if now.get("client").is_some() {
        vec![
            ("Delay", format!("{} ms", number("delay_ms"))),
            ("Rows", whole("rows")),
            ("Corrections", whole("corrections")),
            ("Rejoined", whole("rejoins")),
            ("Tick", whole("tick")),
        ]
    } else if now.get("online").is_some() {
        vec![
            ("Online", whole("online")),
            ("One tick", format!("{:.2} ms", number("ms"))),
            ("Restarts", whole("restarts")),
            ("Tick", whole("tick")),
        ]
    } else {
        return;
    };
    voice.tell(News::Facts(Line { name: name.clone(), facts, gone: false }));
}

/// Runs a game and draws it for the window, until somebody has enough of it.
fn run(
    desk: &Desk,
    setup: Setup,
    mut opening: Opening,
    name: &Arc<str>,
    module: Vec<u8>,
    start: Start,
    voice: &Voice,
) -> Result<(), String> {
    let setup = Setup { opening: opening.to_bytes(), ..setup };
    let supervisor = Supervisor::new(setup).map_err(|e| e.to_string())?;
    let mut game = supervisor.start(name, module, start).map_err(|e| {
        told(voice, name, None, &e.log);
        format!("The game does not start: {e}")
    })?;
    voice.tell(News::Runs(Some(Arc::new(game.description().clone()))));
    told(voice, name, Some(0), &game.loading().log);
    let hz = game.ticks_per_second().max(1);
    let period = Duration::from_secs(1) / hz;
    let mut next = Instant::now();
    let mut last = next;
    let Screen::Asked(width, height) = opening.screen else { return Err("no place for pictures".into()) };
    let mut size = (width, height);
    let mut seen = Watch::new();
    while !desk.stop.load(Relaxed) {
        let now = Instant::now();
        let paused = desk.pause.load(Relaxed);
        let step = paused && desk.steps.load(Relaxed) > 0;
        if step {
            desk.steps.fetch_sub(1, Relaxed);
        }
        if now >= next && !paused || step {
            let actions = lock(&desk.controls).take(now);
            let mut inbox = Inbox::new();
            inbox.input(Input { player: PLAYER, buttons: actions.buttons, axes: actions.axes });
            match game.tick(&inbox) {
                Ok(Event::Ticked(done)) => {
                    seen.tick(done.micros + done.physics);
                    told(voice, name, Some(done.tick), &done.log);
                    for why in &done.refusals {
                        voice.say(name, Level::Warning, format!("A command was refused: {why}"), Some(done.tick));
                    }
                    if let Some(code) = done.ended {
                        let words = if code == 0 { String::new() } else { format!(" with code {code}") };
                        voice.tell(News::Ended(format!("The game has ended itself{words}")));
                        return Ok(());
                    }
                }
                Ok(Event::Restarted { why, tick }) => {
                    told(voice, name, None, &why.log);
                    voice.say(
                        name,
                        Level::Bad,
                        format!("The game failed and goes on after tick {tick}: {why}"),
                        Some(tick),
                    );
                }
                Err(gave_up) => {
                    told(voice, name, None, &gave_up.last.log);
                    return Err(format!("The game failed {} times in a row. {}", gave_up.failures, gave_up.last));
                }
            }
            // Whoever is late does not hurry to catch up.
            next = if next + period > now { next + period } else { now + period };
            last = now;
        }
        if lock(&desk.picture).is_none() {
            let wanted = *lock(&desk.size);
            if wanted != size {
                opening.screen = Screen::Asked(wanted.0, wanted.1);
                game.set_opening(opening.to_bytes());
                if seat::resize(&mut game, wanted).is_ok() {
                    size = wanted;
                }
            }
            let look = lock(&desk.controls).look(Instant::now());
            let blend = if paused { 1.0 } else { (last.elapsed().as_secs_f32() / period.as_secs_f32()).min(1.0) };
            // After an error, the next tick starts the game again.
            let drawn = seat::draw(&mut game, blend, look).and_then(|_| seat::picture(&mut game, size));
            match drawn {
                Ok(pixels) => {
                    seen.pictures += 1;
                    *lock(&desk.picture) = Some((size, pixels));
                    (voice.wake)();
                }
                Err(_) => next = Instant::now(),
            }
        }
        seen.report(desk, &mut game, hz, voice);
        let rest = if paused { Duration::from_millis(50) } else { next.saturating_duration_since(Instant::now()) };
        let picture = lock(&desk.picture);
        if !rest.is_zero() && picture.is_some() && !desk.stop.load(Relaxed) {
            // Until the window wants another picture, or until the next tick.
            drop(desk.taken.wait_timeout(picture, rest));
        }
    }
    Ok(())
}

fn told(voice: &Voice, name: &Arc<str>, tick: Option<u64>, log: &supervisor::Log) {
    for (level, text) in &log.lines {
        let level = match level {
            supervisor::Level::Error => Level::Bad,
            supervisor::Level::Warning => Level::Warning,
            supervisor::Level::Info => Level::Plain,
            supervisor::Level::Debug => Level::Debug,
        };
        voice.say(name, level, text.as_str(), tick);
    }
    if log.dropped > 0 {
        voice.say(name, Level::Warning, format!("{} more lines were too many", log.dropped), tick);
    }
}

/// Measures a running game, and reads the rows that somebody looks at.
struct Watch {
    pictures: u32,
    ticks: Vec<u32>,
    second: Instant,
    read: Instant,
}
impl Watch {
    fn new() -> Watch {
        let now = Instant::now();
        Watch { pictures: 0, ticks: Vec::with_capacity(256), second: now, read: now }
    }
    fn tick(&mut self, micros: u32) {
        if self.ticks.len() < self.ticks.capacity() {
            self.ticks.push(micros);
        }
    }
    fn report(&mut self, desk: &Desk, game: &mut Running, hz: u32, voice: &Voice) {
        let asked = *lock(&desk.asked);
        if let Some((table, first)) = asked.filter(|_| self.read.elapsed() > Duration::from_millis(180)) {
            self.read = Instant::now();
            let tables = game.description().tables.len();
            let counts: Option<Vec<u32>> = (0..tables).map(|t| game.rows(t, 0, 0).ok().map(|rows| rows.all)).collect();
            if let Some(counts) = counts {
                voice.tell(News::Counts(counts));
            }
            if let Ok(rows) = game.rows(table, first, Rows::MOST) {
                voice.tell(News::Page(Page { table, first, rows }));
            }
        }
        let seconds = self.second.elapsed().as_secs_f32();
        if seconds >= 1.0 {
            self.ticks.sort_unstable();
            let ms = |micros: Option<&u32>| micros.map_or(0.0, |us| *us as f32 / 1000.0);
            voice.tell(News::Pulse(Pulse {
                tick: game.current_tick(),
                hz,
                tick_ms: [ms(self.ticks.get(self.ticks.len() / 2)), ms(self.ticks.last())],
                pictures: self.pictures as f32 / seconds,
                memory: game.memory().map_or(0, |m| m.resident),
            }));
            self.ticks.clear();
            (self.pictures, self.second) = (0, Instant::now());
        }
    }
}

// ---------------------------------------------------------------------------------------------- values of a running game

/// The values of one row as text, in the order of the columns. They come from a game, so only their sizes are sure.
pub fn values(table: &Table, rows: &Rows, row: usize) -> Vec<String> {
    let size: usize = table.columns.iter().map(|c| usize::from(c.size)).sum();
    let mut rest = rows.values.get(row * size..(row + 1) * size).unwrap_or_default();
    let mut all = Vec::with_capacity(table.columns.len());
    for column in &table.columns {
        let (own, after) = rest.split_at(usize::from(column.size).min(rest.len()));
        rest = after;
        all.push(value(column.kind, own));
    }
    all
}

/// A row as games write it themselves, so that a line of the output and a row of a table can be compared.
pub fn row_name(id: u64) -> String {
    let id = game_interface::RowId(id);
    if id.is_none() { "\u{2013}".into() } else { format!("{}#{}", id.slot(), id.generation()) }
}

fn value(kind: Holds, bytes: &[u8]) -> String {
    fn number<const N: usize>(bytes: &[u8]) -> [u8; N] {
        let mut all = [0; N];
        let n = bytes.len().min(N);
        all[..n].copy_from_slice(&bytes[..n]);
        all
    }
    let floats = || {
        let (all, _) = bytes.as_chunks();
        let all = all.iter().map(|b| crate::look::fields::short(f64::from(f32::from_le_bytes(*b)), 3));
        all.collect::<Vec<_>>().join("  ")
    };
    match kind {
        Holds::Bool => if bytes.first() == Some(&0) { "no" } else { "yes" }.into(),
        Holds::U8 | Holds::U16 | Holds::U32 | Holds::U64 => u64::from_le_bytes(number(bytes)).to_string(),
        Holds::I8 => i8::from_le_bytes(number(bytes)).to_string(),
        Holds::I16 => i16::from_le_bytes(number(bytes)).to_string(),
        Holds::I32 => i32::from_le_bytes(number(bytes)).to_string(),
        Holds::I64 => i64::from_le_bytes(number(bytes)).to_string(),
        Holds::F32 | Holds::Vec2 | Holds::Vec3 | Holds::Quat => floats(),
        Holds::F64 => crate::look::fields::short(f64::from_le_bytes(number(bytes)), 4),
        Holds::Row => row_name(u64::from_le_bytes(number(bytes))),
        Holds::Asset => match u64::from_le_bytes(number(bytes)) {
            0 => "\u{2013}".into(),
            id => format!("#{id}"),
        },
        Holds::Bytes => bytes.iter().take(16).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
        Holds::Text => {
            let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
            game_interface::plain(&bytes[..end], 200)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn values_of_a_game_become_text() {
        assert_eq!(value(Holds::Bool, &[1]), "yes");
        assert_eq!(value(Holds::I16, &(-7i16).to_le_bytes()), "-7");
        assert_eq!(value(Holds::U64, &u64::MAX.to_le_bytes()), u64::MAX.to_string());
        assert_eq!(value(Holds::Vec3, &[1.5f32, -2.0, 0.1].map(f32::to_le_bytes).concat()), "1.5  -2  0.1");
        assert_eq!(value(Holds::Row, &[0; 8]), "\u{2013}");
        assert_eq!(value(Holds::Text, b"Ann\0\0\0"), "Ann");
        // Whatever a game puts there is shown, and never believed.
        assert!(!value(Holds::Text, b"a\x1b[2Jb").contains('\x1b'));
        assert_eq!(value(Holds::U32, &[]), "0");
    }

    #[test]
    fn lines_without_an_end_are_cut() {
        let mut all = Vec::new();
        let long = [b"one\n\ntwo\r\n".to_vec(), vec![b'x'; 200_000]].concat();
        each_line(&long[..], |line| all.push(line.len()));
        assert_eq!(all[..2], [3, 3]);
        assert!(all[2..].iter().all(|n| *n <= 64 << 10) && all[2..].iter().sum::<usize>() == 200_000);
    }

    #[test]
    fn pictures_of_a_game_have_a_fair_size() {
        assert_eq!(fair((0, 0)), (64, 36));
        assert_eq!(fair((1600, 900)), (1600, 900));
        assert_eq!(fair((9000, 9000)), (3840, 2160));
    }
}
