//! The real window. It hands everything that happens to the core, and shows what the core draws. While nothing moves it
//! sleeps, and the computer has nothing to do.

use crate::brand;
use crate::look::Look;
use crate::play::Rules;
use crate::prefs::Prefs;
use crate::studio::{Answer, Studio};
use crate::work::{Order, Question, sentence};
use gpu::{Backend, Format, Gpu, Screen, Settings};
use renderer::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use window::tool::{Ask, Dress, Event, Tool};
use window::{Kind, Place};

/// How somebody starts Studio.
#[derive(Clone, Debug, Default)]
pub struct Begin {
    /// This project opens at once.
    pub project: Option<PathBuf>,
    /// Which way to the graphics card. Without it, the first one that works.
    pub backend: Option<Backend>,
    /// Where the settings of this person are. Without it, nothing is kept.
    pub folder: Option<PathBuf>,
    /// For tests: a window far away from everything that people see. It closes after so many pictures.
    pub away: Option<((u32, u32), u32)>,
}

fn open_card(wanted: Option<Backend>) -> Result<Arc<Gpu>, gpu::Error> {
    let first = wanted.unwrap_or(if cfg!(windows) { Backend::Dx12 } else { Backend::Vulkan });
    let other = if wanted.is_none() && cfg!(windows) { Some(Backend::Vulkan) } else { None };
    let found = Gpu::open(&Settings::new(first));
    let found = match (found, other) {
        (Err(why), Some(other)) => Gpu::open(&Settings::new(other)).map_err(|_| why),
        (found, _) => found,
    };
    found.map(Arc::new)
}

fn place_of(window: (i32, i32, u32, u32, bool)) -> Place {
    let (x, y, width, height, large) = window;
    Place { x, y, width, height, large, whole: false }
}

/// Everything until somebody closes the window.
pub fn run(begin: Begin) -> Result<(), String> {
    let prefs = Prefs::load(begin.folder.as_deref());
    let printed = |ink: bool| if ink { Look::INK } else { Look::PAPER };
    let dress = Dress {
        title: "Rubrix Studio".into(),
        bar: printed(prefs.ink).title_bar(),
        icons: brand::icons(),
        least: (960, 560),
    };
    let kind = match begin.away {
        Some(((width, height), _)) => Kind::Away(width, height),
        None => Kind::Visible(prefs.window.map(place_of)),
    };
    let tool = Tool::open(dress, kind)?;
    let waker = tool.waker();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || waker.wake());
    let card = |why: gpu::Error| format!("Studio needs a graphics card with DirectX 12 or Vulkan. {why}");
    let mut gpu = open_card(begin.backend).map_err(card)?;
    let backend = match gpu.backend() {
        Backend::Dx12 => "dx12",
        Backend::Vulkan => "vulkan",
        Backend::Warp => "warp",
    };
    let rules = Rules { backend: backend.into(), quiet: begin.away.is_some(), ..Rules::default() };
    let whatever = |why: Error| why.to_string();
    let mut screen = Screen::with(&gpu, tool.handle(), tool.state().size, Format::Plain).map_err(card)?;
    let mut studio = Studio::new(gpu.clone(), prefs, begin.folder.clone(), rules, wake.clone()).map_err(whatever)?;
    if let Some(project) = &begin.project {
        studio.app.open(project);
    }

    let began = Instant::now();
    let (tell, answers) = channel::<(Question, Result<Vec<PathBuf>, String>)>();
    let mut events: Vec<Event> = Vec::new();
    let mut wait = Duration::ZERO;
    let mut shown = 0;
    // What the window was told the last time.
    let (mut title, mut ink, mut writing) = (String::new(), studio.app.host.prefs.ink, None);
    let mut lost: Vec<Instant> = Vec::new();
    loop {
        events.clear();
        tool.events(wait, &mut events);
        while let Ok((question, answer)) = answers.try_recv() {
            match answer {
                Ok(paths) => studio.app.answer(question, paths),
                Err(why) => studio.app.host.complain(why),
            }
        }
        // First the screen, and then whatever has happened until it was ready. So the picture knows the newest input.
        let mut step = || -> Result<Answer, Error> {
            screen.resize(tool.state().size);
            let next = screen.next(&gpu)?;
            studio.wait()?;
            let state = tool.events(Duration::ZERO, &mut events);
            let answer = studio.think(&events, &state, began.elapsed().as_secs_f64(), || tool.copied());
            if let Some(next) = next {
                studio.draw(next.texture())?;
                next.show(&gpu)?;
            }
            Ok(answer)
        };
        let answer = match step() {
            Ok(answer) => answer,
            Err(Error::Card(why @ (gpu::Error::Lost(_) | gpu::Error::Timeout))) => {
                // Drivers are updated, and cards are taken away. The project does not live on the card.
                lost.retain(|at| at.elapsed() < Duration::from_secs(60));
                lost.push(Instant::now());
                if lost.len() > 3 {
                    studio.end();
                    return Err(format!("{why}. Your project is saved"));
                }
                std::thread::sleep(Duration::from_millis(400));
                gpu = open_card(begin.backend).map_err(card)?;
                screen = Screen::with(&gpu, tool.handle(), tool.state().size, Format::Plain).map_err(card)?;
                studio.renew(gpu.clone()).map_err(whatever)?;
                studio.app.host.tell("The graphics card was started again");
                wait = Duration::ZERO;
                continue;
            }
            Err(why) => {
                studio.end();
                return Err(format!("{why}. Your project is saved"));
            }
        };
        // A test wants its pictures now, and people want a quiet computer.
        wait = if begin.away.is_some() { Duration::ZERO } else { answer.wait };
        if shown == 0 {
            // A window that appears with its first picture never flashes.
            tool.show();
        }
        shown += 1;

        tool.set_pointer(answer.pointer);
        tool.hold_mouse(answer.hold);
        if writing != answer.writing {
            writing = answer.writing;
            tool.set_writing(writing);
        }
        if let Some(text) = &answer.copied
            && let Err(why) = tool.copy(text)
        {
            studio.app.host.complain(why);
        }
        if title != studio.app.title() {
            title = studio.app.title();
            tool.set_title(&title);
        }
        if ink != studio.app.host.prefs.ink {
            ink = studio.app.host.prefs.ink;
            tool.set_bar(printed(ink).title_bar());
        }
        let place = tool.state().place;
        if begin.away.is_none() && place.width > 0 && !place.whole {
            let window = (place.x, place.y, place.width, place.height, place.large);
            studio.app.host.prefs.window = Some(window);
        }

        for order in std::mem::take(&mut studio.app.host.orders) {
            match order {
                Order::Ask(question) => match tool.ask(&ask(question)) {
                    Ok(asking) => {
                        let (tell, wake) = (tell.clone(), wake.clone());
                        std::thread::spawn(move || {
                            let _ = tell.send((question, asking.wait()));
                            wake();
                        });
                    }
                    Err(why) => studio.app.host.complain(why),
                },
                Order::Show(folder) => {
                    if let Err(why) = show_folder(&folder) {
                        studio.app.host.complain(why);
                    }
                }
                Order::Quit => studio.app.quits = true,
            }
        }
        if begin.away.is_some_and(|(_, most)| shown >= most) {
            studio.app.quits = true;
        }
        if std::mem::take(&mut studio.app.quits) {
            if studio.end() || begin.away.is_some() {
                return Ok(());
            }
            // Something was not saved. Whoever closes the window again has read it.
            wait = Duration::ZERO;
        }
    }
}

fn ask(question: Question) -> Ask {
    let ending = |name: &str, all: &[&str]| (name.to_owned(), all.iter().map(|e| (*e).to_owned()).collect());
    match question {
        Question::Open => Ask::Folder { title: "Open the folder of a project".into() },
        Question::New => Ask::Folder { title: "Where should the new project be?".into() },
        Question::Import => Ask::Files {
            title: "Import models and images".into(),
            filters: vec![
                ending("Models and images", &["glb", "gltf", "png", "jpg", "jpeg"]),
                ending("Models", &["glb", "gltf"]),
                ending("Images", &["png", "jpg", "jpeg"]),
            ],
            several: true,
        },
    }
}

/// Opens a folder in the program that the system has for that. The project has no say in which program this is.
fn show_folder(folder: &Path) -> Result<(), String> {
    let program = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    let folder = folder.canonicalize().map_err(|why| why.to_string())?;
    // The file manager does not know the long form of paths.
    let text = folder.display().to_string();
    let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
    std::process::Command::new(program).arg(plain).spawn().map(|_| ()).map_err(|why| why.to_string())
}

/// Says that Studio cannot go on. There may be no window any more to say it in.
pub fn give_up(why: &str, seen: bool) {
    eprintln!("{why}");
    if seen {
        window::tool::alarm("Rubrix Studio", &sentence(why));
    }
}
