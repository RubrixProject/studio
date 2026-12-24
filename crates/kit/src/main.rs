//! Rubrix creator tool. Stdio protocol output is never mixed with CLI text.
mod mcp;
use authoring::Result;
use kit::actions::{self, App, Rights};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = r#"Rubrix Studio · headless authoring
  kit [--json] PROJECT init NAME
  kit PROJECT search [keyword] | describe OP
  kit PROJECT run @batch.json | run - | run '{"op":"summary"}'
  kit PROJECT summary | inspect ID | find [FILTER_JSON] | changes
  kit PROJECT validate | refresh | save | undo | redo
  kit PROJECT build SCENE | render SCENE [CAMERA] | screenshot SCENE | simulate SCENE
  kit PROJECT multiplayer SCENE [PLAYERS] | play SCENE [BOTS]
  kit PROJECT export SCENE [VERSION] [CREATOR]
  kit PROJECT mcp [--allow edit,import,render,run,loopback,export]

Every edit also works as a single JSON request. A transaction has version 0,
a label, edits, and optional preview and expected revision. Use decimal string
IDs. Generated levels, history and PNGs live in PROJECT/.studio-cache.
MCP defaults to read-only. Only play opens a window."#;

fn body(text: &str) -> Result<Value> {
    use std::io::Read;
    let mut bytes = Vec::new();
    if text == "-" {
        std::io::stdin().take(64 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    } else if let Some(path) = text.strip_prefix('@') {
        std::fs::File::open(path)
            .and_then(|f| f.take(64 << 20).read_to_end(&mut bytes))
            .map_err(|e| format!("reading {path}: {e}"))?;
    } else {
        bytes = text.as_bytes().to_vec();
    }
    if bytes.len() >= 64 << 20 {
        return Err("request exceeds 64 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("expected JSON: {e}"))
}
fn run(args: &[String]) -> Result<Option<Value>> {
    let [root, command, extra @ ..] = args else { return Err(HELP.into()) };
    let root = PathBuf::from(root);
    let at = |i: usize| extra.get(i).ok_or_else(|| format!("{command} needs another argument. Use kit --help"));
    let op = command.as_str();
    if op == "mcp" {
        let list = match extra {
            [] => "",
            [allow, list] if allow == "--allow" => list,
            _ => return Err("use mcp [--allow edit,import,render,run,loopback,export]".into()),
        };
        mcp::serve(App::new(root, Rights::parse(list)?))?;
        return Ok(None);
    }
    let max = match op {
        "find" | "describe" | "search" | "run" | "init" | "inspect" | "build" | "simulate" | "screenshot" => 1,
        "export" => 3,
        "play" | "render" | "multiplayer" => 2,
        _ => 0,
    };
    if extra.len() > max {
        return Err(format!("unexpected argument to {op}. Use kit --help"));
    }
    let rights = Rights::terminal();
    let number = |i: usize| -> Result<Option<u32>> {
        extra.get(i).map(|s| s.parse().map_err(|_| format!("{s} is not a number"))).transpose()
    };
    let request = match op {
        "search" => return Ok(Some(actions::search(extra.first().map_or("", String::as_str), rights))),
        "describe" => return actions::describe(at(0)?).map(Some),
        "run" => body(at(0)?)?,
        "init" => json!({"op":"init","name":at(0)?}),
        "inspect" => json!({"op":op,"id":at(0)?}),
        "find" => json!({"op":op,"filter":extra.first().map(|s|body(s)).transpose()?.unwrap_or(json!({}))}),
        "export" => {
            json!({"op":"export","scene":at(0)?,"version":number(1)?.unwrap_or(1),"creator":extra.get(2).map_or("Independent creator",String::as_str)})
        }
        "render" => json!({"op":op,"scene":at(0)?,"camera":extra.get(1)}),
        "build" | "simulate" | "screenshot" => json!({"op":op,"scene":at(0)?}),
        "multiplayer" => json!({"op":op,"scene":at(0)?,"players":number(1)?.unwrap_or(2)}),
        "play" => json!({"op":op,"scene":at(0)?,"players":number(1)?}),
        "summary" | "changes" | "undo" | "redo" | "validate" | "save" | "refresh" => json!({"op":op}),
        _ => return Err(format!("unknown command {op}. Use kit --help or kit PROJECT search")),
    };
    let mut app = App::new(root, rights);
    Ok(Some(app.execute(request)?.info))
}
fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let machine = args.first().is_some_and(|s| s == "--json");
    if machine {
        args.remove(0);
    }
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(Some(v)) => {
            if machine {
                println!("{v}");
            } else if let Some(list) = v.get("operations").and_then(Value::as_array) {
                for op in list {
                    println!("{:18} {}", op["op"].as_str().unwrap_or(""), op["purpose"].as_str().unwrap_or(""));
                }
            } else if let Some(count) = v.get("changed") {
                let label = v["label"].as_str().unwrap_or("Change");
                let mode = if v["preview"] == true { "Preview" } else { "Change" };
                println!("{mode} · {label} · {count} records");
                for row in v["entries"].as_array().into_iter().flatten() {
                    println!(
                        "  {:8}  {:8}  {}",
                        row["id"].as_str().unwrap_or(""),
                        row["change"].as_str().unwrap_or(""),
                        row["name"].as_str().unwrap_or("")
                    );
                }
                if v["next_offset"].is_number() {
                    println!("  More entries available through changes with offset {}", v["next_offset"]);
                }
            } else if let Some(file) = v.get("file").and_then(Value::as_str) {
                println!("Written to {file}");
                if let Some(n) = v.get("objects") {
                    println!("{n} objects, {} colliders, {} bytes", v["solids"], v["bytes"]);
                } else {
                    println!(
                        "{} × {} on {} in {:.1} ms",
                        v["width"],
                        v["height"],
                        v["timings"]["backend"].as_str().unwrap_or("GPU"),
                        v["elapsed_ms"].as_f64().unwrap_or_default()
                    );
                }
            } else if let Some(name) = v.get("name").and_then(Value::as_str) {
                println!("{name} · {} records · next id {}", v["records"], v["next_id"].as_str().unwrap_or(""));
                println!("{} undo steps and {} redo steps", v["undo"], v["redo"]);
            } else if let Some(items) = v.get("items").and_then(Value::as_array) {
                for item in items {
                    println!(
                        "  {:8}  {:10}  {}",
                        item["id"].as_str().unwrap_or(""),
                        item["kind"].as_str().unwrap_or(""),
                        item["name"].as_str().unwrap_or("")
                    );
                }
                if let Some(id) = v["after"].as_str() {
                    println!("Continue with after = {id}");
                }
            } else {
                println!("{v:#}");
            }
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            if machine {
                println!("{}", json!({"error":e}));
            } else {
                eprintln!("kit: {e}");
            }
            ExitCode::FAILURE
        }
    }
}
