//! A project can select a portable module, never a native executable. Run
//! trusted tools installed beside kit, with a separate non-project code cache.
use crate::actions::{Answer, Input};
use authoring::{Build, Editor, Id, Result, storage};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The folder with all the programs, which is also the one of this program.
fn bin() -> Result<PathBuf> {
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(own.parent().map(beside).ok_or("cannot find kit folder")?.to_owned())
}
/// Cargo puts tests and examples deeper than the programs: into `deps`, `examples` or `build/<package>/<number>/out`.
fn beside(own: &Path) -> &Path {
    let above = |n| own.ancestors().nth(n);
    let deeper = if own.ends_with("deps") || own.ends_with("examples") {
        above(1)
    } else if own.ends_with("out") && above(3).is_some_and(|p| p.ends_with("build")) {
        above(4)
    } else {
        None
    };
    deeper.unwrap_or(own)
}
/// One of the programs of the engine. They lie beside this one, and a project never chooses them.
pub fn helper(name: &str) -> Result<PathBuf> {
    let path = bin()?.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        return Err(format!("missing {name} beside this program. Build the runtime with dev kit"));
    }
    Ok(path)
}
/// The same, ready to be started without a window of its own.
pub fn program(name: &str) -> Result<Command> {
    let mut cmd = Command::new(helper(name)?);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}
/// For machine code and copies of the programs, outside of every project.
pub fn work() -> Result<PathBuf> {
    let dir = bin()?.join("preview-run");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}
/// The game that a scene names, or the one for walking around.
pub fn module(root: &Path, level: &Build) -> Result<PathBuf> {
    if let Some(name) = &level.module {
        return storage::path(root, name);
    }
    let beside = bin()?.join("explorer.wasm");
    if beside.is_file() {
        return Ok(beside);
    }
    let built = bin()?.join("../wasm32-unknown-unknown/release/explorer.wasm");
    if !built.is_file() {
        return Err("missing explorer.wasm. Run dev kit to build it".into());
    }
    Ok(built)
}
/// What the game hears when it starts.
pub fn argument(b: &Build) -> String {
    if b.module.is_some() {
        return b.argument.clone().unwrap_or_default();
    }
    let [x, y, z] = b.spawn;
    format!("{x},{y},{z}")
}
fn output(cmd: &mut Command, deadline: u64) -> Result<Vec<Value>> {
    let mut child =
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("starting runtime: {e}"))?;
    let out = child.stdout.take().ok_or("no runtime output")?;
    let err = child.stderr.take().ok_or("no diagnostic channel")?;
    fn drain(mut r: impl Read) -> Vec<u8> {
        let mut bytes = Vec::new();
        let _ = r.by_ref().take(2 << 20).read_to_end(&mut bytes);
        let _ = std::io::copy(&mut r, &mut std::io::sink());
        bytes
    }
    let stdout = std::thread::spawn(move || drain(out));
    let stderr = std::thread::spawn(move || drain(err));
    let limit = Instant::now() + Duration::from_secs(deadline);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("runtime exceeded {deadline} seconds"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let bytes = stdout.join().map_err(|_| "runtime output failed")?;
    let errors = stderr.join().map_err(|_| "diagnostics failed")?;
    let text = String::from_utf8_lossy(&bytes);
    if !status.success() {
        return Err(format!(
            "runtime {status}: {} {}",
            String::from_utf8_lossy(&errors).chars().take(1200).collect::<String>(),
            text.chars().take(1000).collect::<String>()
        ));
    }
    let mut records = Vec::new();
    for line in text.lines() {
        if let Ok(mut item) = serde_json::from_str::<Value>(line)
            && let Some(o) = item.as_object_mut()
        {
            for name in ["invite", "pid", "files", "scene", "pictures"] {
                o.remove(name);
            }
            if !o.is_empty() {
                records.push(item);
            }
        }
    }
    if records.is_empty() {
        return Err("no structured result from engine".into());
    }
    Ok(records)
}
fn recording_header(argument: &str) -> String {
    let mut text = String::from("seed 1\n");
    if !argument.trim().is_empty() {
        text.push_str(&format!("argument {argument}\n"));
    }
    text.push_str("1 1 - 0 0 0 -0.18\n");
    text
}
fn recording(b: &Build, ticks: u32, inputs: Vec<Input>) -> Result<PathBuf> {
    if !(1..=3600).contains(&ticks) || inputs.len() > 3600 {
        return Err("use 1..3600 game ticks and at most one input per tick".into());
    }
    let mut text = recording_header(&argument(b));
    let mut previous = 0;
    for input in inputs {
        let [x, y, a, v] = input.axes;
        if input.tick <= previous
            || input.tick > ticks
            || input.buttons >= 512
            || !input.axes.iter().all(|n| n.is_finite())
            || x * x + y * y > 1.001
            || v.abs() > 1.571
            || a.abs() > 6.284
        {
            return Err(format!("invalid or unordered input at tick {}", input.tick));
        }
        previous = input.tick;
        text.push_str(&format!("{previous} 1 {} {x} {y} {a} {v}\n", input.buttons));
    }
    let root = work()?;
    let file = format!("{}.input", storage::digest(text.as_bytes()));
    storage::write(&root, &file, text.as_bytes())?;
    Ok(root.join(file))
}
pub fn render(
    editor: &Editor,
    scene: Id,
    camera: Option<Id>,
    size: Option<[u32; 2]>,
    frames: Option<u32>,
    backend: Option<String>,
    game: Option<(u32, Vec<Input>)>,
) -> Result<Answer> {
    let [w, h] = size.unwrap_or([960, 540]);
    let frames = frames.unwrap_or(4);
    let backend = backend.as_deref().unwrap_or("dx12");
    if !(64..=3840).contains(&w)
        || !(64..=2160).contains(&h)
        || !(1..=240).contains(&frames)
        || !matches!(backend, "dx12" | "warp" | "vulkan")
    {
        return Err("expected 64..3840 x 64..2160 pixels, 1..240 frames and dx12, warp or vulkan".into());
    }
    let level = editor.build(scene)?;
    let input = game.map(|(ticks, inputs)| module(editor.root(), &level).map(|p| (ticks, inputs, p))).transpose()?;
    draw(editor.root(), &level, camera, [w, h], frames, backend, input)
}
pub(crate) fn draw(
    root: &Path,
    level: &Build,
    camera: Option<Id>,
    [w, h]: [u32; 2],
    frames: u32,
    backend: &str,
    game: Option<(u32, Vec<Input>, PathBuf)>,
) -> Result<Answer> {
    let mut cmd = program("render")?;
    let mut suffix = camera.map_or("view".to_string(), |id| format!("camera-{id}"));
    if let Some((ticks, inputs, path)) = game {
        let tape = recording(level, ticks, inputs)?;
        suffix = format!("game-{ticks}");
        cmd.arg(path)
            .arg("--level")
            .arg(&level.file)
            .arg("--input")
            .arg(tape)
            .arg("--ticks")
            .arg(ticks.to_string())
            .arg("--folder")
            .arg(work()?);
    } else {
        cmd.arg(&level.file);
        if let Some(id) = camera {
            cmd.arg("--camera").arg(id.to_string());
        }
    }
    let file = format!(".studio-cache/{}-{suffix}.png", level.hash);
    let tmp = work()?.join(format!("shot-{}.png", std::process::id()));
    cmd.args(["--backend", backend, "--size", &format!("{w}x{h}"), "--frames", &frames.to_string(), "--json", "--out"])
        .arg(&tmp);
    let facts = output(&mut cmd, 90)?.pop().ok_or("missing frame timings")?;
    let image = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(tmp);
    if !image.starts_with(b"\x89PNG") || image.len() > 40 << 20 {
        return Err("invalid rendered PNG".into());
    }
    storage::write(root, &file, &image)?;
    Ok(Answer {
        info: json!({"file":file,"width":w,"height":h,"hash":storage::digest(&image),"build":level.report(),"timings":facts}),
        image: Some(image),
    })
}
pub fn simulate(editor: &Editor, scene: Id, ticks: u32, inputs: Vec<Input>) -> Result<Value> {
    let b = editor.build(scene)?;
    simulate_build(&b, &module(editor.root(), &b)?, ticks, inputs)
}
pub(crate) fn simulate_build(b: &Build, path: &Path, ticks: u32, inputs: Vec<Input>) -> Result<Value> {
    let mut cmd = program("run-game")?;
    cmd.arg(path)
        .arg("--level")
        .arg(&b.file)
        .arg("--input")
        .arg(recording(b, ticks, inputs)?)
        .arg("--folder")
        .arg(work()?)
        .args(["--ticks", &ticks.to_string(), "--fast", "--json"]);
    let events = output(&mut cmd, 90)?;
    let summary = events.iter().rev().find(|e| e["event"] == "summary").ok_or("game did not return a summary")?;
    let logs = events.iter().filter(|e| e["event"] == "log").rev().take(12).collect::<Vec<_>>();
    Ok(json!({"build":b.report(),"summary":summary,"recent_logs":logs}))
}
pub fn multiplayer(
    editor: &Editor,
    scene: Id,
    players: u32,
    ticks: u32,
    [lag, jitter, loss]: [u32; 3],
) -> Result<Value> {
    if !(1..=16).contains(&players) || !(120..=1200).contains(&ticks) || lag > 500 || jitter > 100 || loss > 30 {
        return Err("use 1..16 clients, 120..1200 ticks, lag <=500, jitter <=100, loss <=30".into());
    }
    let b = editor.build(scene)?;
    let mut cmd = program("session")?;
    cmd.arg(module(editor.root(), &b)?).arg("--level").arg(&b.file).arg("--folder").arg(work()?).args([
        "--argument",
        &argument(&b),
        "--seed",
        "1",
        "--players",
        &players.to_string(),
        "--ticks",
        &ticks.to_string(),
        "--lag",
        &lag.to_string(),
        "--jitter",
        &jitter.to_string(),
        "--loss",
        &loss.to_string(),
    ]);
    let events = output(&mut cmd, 100)?;
    let room = events.iter().find(|ev| ev.get("tick_us").is_some()).ok_or("missing room timings")?;
    let clients = events.iter().filter(|e| e.get("client").is_some()).collect::<Vec<_>>();
    if room["players"] != players
        || clients.len() != players as usize
        || clients.iter().any(|e| e["last_state"].as_u64().unwrap_or(0) == 0)
    {
        return Err("clients did not all receive game state. Try a longer session".into());
    }
    Ok(json!({"build":b.report(),"room":room,"clients":clients}))
}
pub fn play(editor: &Editor, scene: Id, players: u32) -> Result<Value> {
    if players > 15 {
        return Err("up to 15 simulated visitors".into());
    }
    let b = editor.build(scene)?;
    let mut cmd = program(if players == 0 { "run-game" } else { "session" })?;
    cmd.arg(module(editor.root(), &b)?).arg("--level").arg(&b.file).arg("--folder").arg(work()?).args([
        "--argument",
        &argument(&b),
        "--window",
        "--ticks",
        "36000",
    ]);
    if players > 0 {
        cmd.arg("--players").arg(players.to_string());
    } else {
        cmd.arg("--json");
    }
    let events = output(&mut cmd, 1850)?;
    Ok(json!({"finished":true,"events":events.iter().rev().take(3).collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_without_arguments_has_no_empty_directive() {
        assert_eq!(recording_header(""), "seed 1\n1 1 - 0 0 0 -0.18\n");
        assert_eq!(recording_header("  "), recording_header(""));
        assert!(recording_header("laps=3").contains("\nargument laps=3\n"));
    }

    #[test]
    fn programs_lie_beside_this_one() {
        for (own, wanted) in [
            ("/opt/rubrix", "/opt/rubrix"),
            ("/cargo/debug/deps", "/cargo/debug"),
            ("/cargo/release/examples", "/cargo/release"),
            ("/cargo/debug/build/studio/0c685b43af04ef16/out", "/cargo/debug"),
            // Only the folders of Cargo count, and nobody looks through all the folders above.
            ("/srv/build/studio/out", "/srv/build/studio/out"),
            ("/srv/games/out", "/srv/games/out"),
        ] {
            assert_eq!(beside(Path::new(own)), Path::new(wanted));
        }
    }
}
