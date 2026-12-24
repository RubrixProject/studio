//! Says how long Studio needs for a frame and for what somebody does, without a window. Every number comes from the
//! whole program: events go in, and a finished picture is on the card.
//!
//!     cargo run --release -p studio --example measure -- [--count 100000] [--pace 8] [--backend dx12] [--into FILE]
//!
//! The project is a field of blocks, each with a look and a body, in `build/phase6/measured`. `--project FOLDER` takes a
//! copy of another one. Nothing else may run on the computer meanwhile.

use authoring::{Batch, Editor, VERSION};
use egui::{Pos2, pos2, vec2};
use glam::{Vec3, vec3};
use gpu::{Backend, Gpu, Settings};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use studio::camera::{Eye, View};
use studio::document::Saving;
use studio::harness::Harness;
use studio::prefs::Prefs;
use studio::stage::Target;
use window::tool::{Button, Event};

type Outcome<T = ()> = Result<T, String>;

#[derive(Default)]
struct Samples {
    /// Everything that the processor does for a frame, in milliseconds.
    cpu: Vec<f32>,
    /// From the events until the card has finished the picture that knows them.
    answer: Vec<f32>,
}

struct Bench {
    hands: Harness,
    gpu: Arc<Gpu>,
    /// So much time from one frame to the next, as with a display. Zero is as fast as possible.
    pace: Duration,
    next: Instant,
    found: Vec<Value>,
}

/// The value that so many of all are below, by the nearest rank.
fn rank(values: &[f32], part: f32) -> f32 {
    let mut all = values.to_vec();
    all.sort_by(f32::total_cmp);
    all.get(((all.len() as f32 * part).ceil() as usize).clamp(1, all.len().max(1)) - 1).copied().unwrap_or(0.0)
}

impl Bench {
    fn frame(&mut self, into: &mut Samples) -> Outcome {
        self.gpu.wait_until_idle().map_err(|why| why.to_string())?;
        let now = Instant::now();
        std::thread::sleep(self.next.saturating_duration_since(now));
        self.next = self.next.max(now) + self.pace;
        let began = Instant::now();
        self.hands.frame()?;
        into.cpu.push(began.elapsed().as_secs_f32() * 1e3);
        self.gpu.wait_until_idle().map_err(|why| why.to_string())?;
        into.answer.push(began.elapsed().as_secs_f32() * 1e3);
        Ok(())
    }
    fn unmeasured(&mut self, frames: usize) -> Outcome {
        (0..frames).try_for_each(|_| self.frame(&mut Samples::default()))
    }

    fn say(&mut self, what: &str, s: &Samples) {
        let line = json!({
            "what": what, "frames": s.cpu.len(),
            "cpu": [rank(&s.cpu, 0.5), rank(&s.cpu, 0.99)], "answer": [rank(&s.answer, 0.5), rank(&s.answer, 0.99)],
        });
        let number = |of: &str, n: usize| line[of][n].as_f64().unwrap_or_default();
        println!(
            "{what:<44}{:>6}{:>10.3}{:>10.3}{:>12.2}{:>10.2}",
            s.cpu.len(),
            number("cpu", 0),
            number("cpu", 1),
            number("answer", 0),
            number("answer", 1)
        );
        self.found.push(line);
    }
    fn once(&mut self, what: &str, took: Duration) {
        println!("{what:<44}{:>16.1}", took.as_secs_f64() * 1e3);
        self.found.push(json!({ "what": what, "ms": took.as_secs_f64() * 1e3 }));
    }

    /// The same for many frames.
    fn during(&mut self, what: &str, frames: usize, mut act: impl FnMut(&mut Harness, usize)) -> Outcome {
        let mut all = Samples::default();
        for n in 0..frames {
            act(&mut self.hands, n);
            self.frame(&mut all)?;
        }
        self.say(what, &all);
        Ok(())
    }
    /// A key, many times. Only the frame counts that hears it.
    fn pressing(&mut self, what: &str, key: &str, ctrl: bool, times: usize) -> Outcome {
        let mut all = Samples::default();
        for _ in 0..times {
            self.hands.hold(false, ctrl, false).press(key, true);
            self.frame(&mut all)?;
            self.hands.press(key, false).hold(false, false, false);
            self.unmeasured(3)?;
        }
        self.say(what, &all);
        Ok(())
    }

    fn view(&mut self) -> View {
        let rect = self.hands.world();
        View { eye: self.hands.work().view.eye, rect }
    }
    /// Places where a click finds something, all over the world.
    fn places(&mut self, wanted: usize) -> Vec<(Pos2, Target)> {
        let view = self.view();
        let rect = view.rect.shrink(40.0);
        let stage = self.hands.work().stage();
        let at = |n: usize| {
            let [x, y] = [0.618_034, 0.754_878].map(|step: f32| (n as f32 * step).fract());
            pos2(rect.left() + rect.width() * x, rect.top() + rect.height() * y)
        };
        let hits = (1..wanted * 20).filter_map(|n| Some((at(n), stage.ray(view.ray(at(n)), |_| true)?.target)));
        hits.take(wanted).collect()
    }
    fn until_saved(&mut self) -> Outcome<Samples> {
        let mut all = Samples::default();
        for _ in 0..4000 {
            self.frame(&mut all)?;
            if self.hands.work().doc.saving == Saving::Saved {
                return Ok(all);
            }
        }
        Err("nothing was saved".into())
    }
}

fn batch(label: &str, edits: Value) -> Outcome<Batch> {
    let edits = serde_json::from_value(edits).map_err(|why| why.to_string())?;
    Ok(Batch { version: VERSION, label: label.into(), edits, preview: false, expected: None })
}

fn field(root: &Path, count: u32) -> Outcome {
    let wide = f64::from(count).sqrt().round().max(1.0) as u32;
    let deep = count.div_ceil(wide);
    let from = [-f64::from(wide), 0.5, -f64::from(deep)];
    let mut e = Editor::create(root, "Measured")?;
    e.apply(
        batch(
            "Begin",
            json!([
                {"op":"scene","name":"Field"},
                {"op":"grid","scene":"1","name":"Tile","transform":{"position":from},"counts":[wide,1,deep],"step":[2,0,2],
                 "parts":{"visual":{"colour":"#b8794a"},"body":{}}},
                {"op":"spawn","scene":"1","position":[0,1,0]},
            ]),
        )?,
        false,
    )?;
    e.save()?;
    println!("{} objects", e.project().records.len() - 1);
    Ok(())
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let (entry, to) = (entry?, to.to_owned());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &to.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn run() -> Outcome {
    let mut words = std::env::args().skip(1);
    let (mut count, mut pace, mut backend) = (100_000, 8, Backend::Dx12);
    let (mut project, mut into, mut models) = (None, None, None);
    while let Some(word) = words.next() {
        let value = words.next().ok_or(format!("{word} needs a value"))?;
        let number = || value.parse::<u32>().map_err(|_| format!("{word} needs a number"));
        match word.as_str() {
            "--count" => count = number()?,
            "--pace" => pace = number()?,
            "--backend" => backend = if value == "vulkan" { Backend::Vulkan } else { Backend::Dx12 },
            "--project" => project = Some(PathBuf::from(&value)),
            "--import" => models = Some(PathBuf::from(&value)),
            "--into" => into = Some(PathBuf::from(&value)),
            _ => return Err(format!("nobody knows {word}")),
        }
    }
    let root = PathBuf::from(format!("build/phase6/measured-{}", std::process::id()));
    match &project {
        Some(from) => copy(from, &root).map_err(|why| why.to_string())?,
        None => field(&root, count)?,
    }
    let done = measure(&root, pace, backend, models.as_deref());
    let gone = std::fs::remove_dir_all(&root);
    let found = json!({ "objects": count, "project": project, "pace": pace, "found": done? });
    gone.map_err(|why| format!("{}: {why}", root.display()))?;
    if let Some(into) = into {
        std::fs::write(into, format!("{found:#}\n")).map_err(|why| why.to_string())?;
    }
    Ok(())
}

fn measure(root: &Path, pace: u32, backend: Backend, models: Option<&Path>) -> Outcome<Vec<Value>> {
    let settings = Settings { texture_groups: 32, ..Settings::new(backend) };
    let gpu = Arc::new(Gpu::open(&settings).map_err(|why| why.to_string())?);
    println!("{backend}, 1920x1080, a frame every {pace} ms");
    let mut hands = Harness::new(gpu.clone(), (1920, 1080), 1.0, Prefs::default())?;
    hands.beat = f64::from(pace.max(4)) / 1e3;
    let mut b = Bench { hands, gpu, pace: Duration::from_millis(pace.into()), next: Instant::now(), found: Vec::new() };
    println!("{:<44}{:>6}{:>10}{:>10}{:>12}{:>10}", "", "frames", "cpu ms", "99 %", "answer ms", "99 %");

    let began = Instant::now();
    b.hands.studio.app.open(root);
    b.hands.until("the project", |studio| studio.app.work().is_some())?;
    b.once("open, until something can be done", began.elapsed());
    b.hands.settle()?;
    b.once("open, until everything is there", began.elapsed());

    // The rows of the list and the pictures of the library are found by name only now.
    let (list, everything) = (b.hands.place("Find in this scene")?, b.hands.place("Find")?);
    b.hands.names = false;
    let field = b.hands.work().doc.project().name == "Measured";
    if field {
        b.hands.work().view.jump(Eye::towards(vec3(30.0, 24.0, 44.0), Vec3::ZERO, 60.0));
    }
    let away = b.hands.world().left_top() + vec2(4.0, 4.0);
    b.hands.point(away);
    b.hands.settle()?;
    b.during("nothing happens", 400, |_, _| ())?;
    println!("{:<44}{:>16.0}", "  so long a window sleeps meanwhile", b.hands.answer.wait.as_secs_f64() * 1e3);

    let world = b.hands.world();
    let around = |n: usize, part: f32| {
        let angle = n as f32 * 0.021;
        world.center() + vec2(angle.cos() * world.width(), (angle * 1.7).sin() * world.height()) * part
    };
    b.during("the pointer moves over the world", 300, |hands, n| _ = hands.point(around(n, 0.4)))?;
    let eye = b.hands.work().view.eye;
    b.hands.point(world.center()).button(Button::Right, true);
    b.unmeasured(3)?;
    b.hands.press("W", true);
    b.during("flying", 300, |hands, n| _ = hands.motion(vec2((n as f32 * 0.05).sin() * 9.0, 0.5)))?;
    b.hands.press("W", false).button(Button::Right, false);
    b.hands.work().view.jump(eye);
    b.unmeasured(10)?;

    let places = b.places(120);
    let [mut chosen, mut others] = [Samples::default(), Samples::default()];
    for (at, _) in &places {
        b.hands.point(*at);
        b.frame(&mut others)?;
        b.hands.button(Button::Left, true);
        b.frame(&mut others)?;
        b.hands.button(Button::Left, false);
        b.frame(&mut chosen)?;
        // The panel shows it now for the first time.
        b.frame(&mut others)?;
    }
    b.say("something else is chosen", &chosen);
    b.say("  the frames around that", &others);

    b.hands.key("Escape")?;
    let (_, one) = places[0];
    for &many in if field { &[1, 1000][..] } else { &[1] } {
        // Whatever was dragged before is somewhere else now.
        let (at, first) = *b.places(1).first().ok_or("nothing is in view")?;
        let mut all = vec![first];
        if many > 1 {
            let project = b.hands.work().doc.project();
            let more =
                project.records.iter().filter(|(_, r)| matches!(r, authoring::Record::Object(n) if n.parent.is_none()));
            all = more.map(|(id, _)| Target::object(*id)).filter(|t| *t != first).take(many - 1).collect();
            all.push(first);
        }
        let name = if all.len() == 1 { "one object".to_owned() } else { format!("{} objects", all.len()) };
        let count = all.len();
        b.hands.work().choose(all);
        let before = b.hands.work().doc.editor().history().undo.len();
        b.hands.point(at);
        b.unmeasured(5)?;
        b.hands.button(Button::Left, true);
        b.unmeasured(1)?;
        b.during(&format!("dragging {name}"), 300, |hands, n| {
            _ = hands.point(at + vec2(n as f32 * 0.7, (n as f32 * 0.1).sin() * 40.0))
        })?;
        let mut end = Samples::default();
        b.hands.button(Button::Left, false);
        b.frame(&mut end)?;
        b.once("  letting go, which is a step", Duration::from_secs_f32(end.cpu[0] / 1e3));
        // A number is written into a field, relative to what is there.
        b.hands.names = true;
        b.unmeasured(2)?;
        let numbers = b.hands.place("Position")?;
        b.hands.names = false;
        let mut all = Samples::default();
        for _ in 0..40 {
            b.hands.click_at(numbers.left_center() + vec2(numbers.width() / 6.0, 0.0), Button::Left)?;
            b.hands.key("Ctrl+A")?;
            b.hands.write("+0.5")?;
            b.hands.press("Enter", true);
            b.frame(&mut all)?;
            b.hands.press("Enter", false);
            b.unmeasured(2)?;
        }
        b.say(&format!("a number for {name}"), &all);
        b.hands.point(at);
        let copies = if many == 1 { 40 } else { 10 };
        b.pressing("  a copy", "D", true, copies)?;
        let steps = b.hands.work().doc.editor().history().undo.len();
        let chosen = b.hands.work().doc.choice().objects.len();
        if steps - before != 41 + copies || chosen != count {
            return Err(format!("{} steps were made with {chosen} objects", steps - before));
        }
        b.pressing("  undo", "Z", true, 40)?;
        b.pressing("  redo", "Y", true, 40)?;
        if b.hands.work().doc.editor().history().undo.len() != steps {
            return Err("redo has not made the same steps".into());
        }
    }

    b.hands.point(pos2(list.center().x, list.bottom() + 60.0));
    b.during("rolling through the list", 300, |hands, n| _ = hands.wheel(if n < 200 { -3.0 } else { 3.0 }))?;
    let name: Vec<char> = b.hands.work().doc.name(one.object).chars().take(6).collect();
    for (what, field) in [("the search of the scene", list), ("the search for everything", everything)] {
        b.hands.click_at(field.center(), Button::Left)?;
        let mut all = Samples::default();
        for (n, letter) in name.iter().cycle().take(48).enumerate() {
            if n % name.len() == 0 {
                b.hands.key("Ctrl+A")?;
            }
            b.hands.event(Event::Text(letter.to_string()));
            b.frame(&mut all)?;
            b.unmeasured(2)?;
        }
        b.say(&format!("a letter in {what}"), &all);
        b.hands.key("Escape")?;
        b.hands.key("Escape")?;
    }
    b.hands.point(away);

    // What was changed so far gets to the disk, and one more change is saved while nothing else happens.
    b.until_saved()?;
    b.hands.work().choose(vec![one]);
    let mut saving = Samples::default();
    let mut took = Vec::new();
    for _ in 0..5 {
        let began = Instant::now();
        b.hands.key("Ctrl+D")?;
        if b.hands.work().doc.saving == Saving::Saved {
            return Err("there was nothing to save".into());
        }
        let frames = b.until_saved()?;
        saving.cpu.extend(frames.cpu);
        saving.answer.extend(frames.answer);
        took.push((b.hands.work().doc.save_time.as_secs_f32() * 1e3, began.elapsed().as_secs_f32() * 1e3));
    }
    b.say("frames until a change is on the disk", &saving);
    let [own, whole] =
        [0, 1].map(|n| rank(&took.iter().map(|t| if n == 0 { t.0 } else { t.1 }).collect::<Vec<_>>(), 0.5));
    b.once("saving, on its own thread", Duration::from_secs_f32(own / 1e3));
    b.once("from a change to a saved project", Duration::from_secs_f32(whole / 1e3));

    for (name, key, ctrl) in
        [("everything is chosen", "A", true), ("  all of it deleted", "Delete", false), ("  and back", "Z", true)]
    {
        let mut frame = Samples::default();
        b.hands.hold(false, ctrl, false).press(key, true);
        b.frame(&mut frame)?;
        b.once(name, Duration::from_secs_f32(frame.cpu[0] / 1e3));
        b.hands.press(key, false).hold(false, false, false);
        b.unmeasured(3)?;
    }
    b.hands.key("Escape")?;
    b.until_saved()?;

    if let Some(folder) = models {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(folder).map_err(|why| why.to_string())?.flatten().map(|f| f.path()).collect();
        files.retain(|f| matches!(f.extension().and_then(|e| e.to_str()), Some("glb" | "png")));
        let assets = |b: &mut Bench| {
            b.hands
                .work()
                .doc
                .project()
                .records
                .values()
                .filter(|r| matches!(r, authoring::Record::Asset { .. }))
                .count()
        };
        for file in files {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            // As if somebody brings the same file under another name.
            let own = std::env::temp_dir().join(format!("measured-{}-{name}", std::process::id()));
            std::fs::copy(&file, &own).map_err(|why| why.to_string())?;
            let before = assets(&mut b);
            let mut frames = Samples::default();
            b.hands.event(Event::Files(vec![own.clone()]));
            let began = Instant::now();
            while assets(&mut b) == before {
                b.frame(&mut frames)?;
                if began.elapsed() > Duration::from_secs(20) {
                    let said: Vec<_> = b.hands.studio.app.host.notices.iter().map(|n| n.text.clone()).collect();
                    return Err(format!("{name} was not imported: {}", said.join(". ")));
                }
            }
            b.once(&format!("importing {name}"), began.elapsed());
            b.once("  the longest frame meanwhile", Duration::from_secs_f32(rank(&frames.cpu, 1.0) / 1e3));
            std::fs::remove_file(own).map_err(|why| why.to_string())?;
        }
    }
    if !b.hands.studio.end() {
        return Err("the end was not saved".into());
    }
    Ok(b.found)
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
