//! Real stdio exchange with the compiled server and the same batch via the CLI and Rust API.
#![allow(clippy::unwrap_used)]
use authoring::{Editor, Id};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

#[test]
fn three_paths_one_file() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "interfaces-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let edit = json!({"version":0,"label":"Jetty","edits":[
        {"op":"scene","name":"One"},{"op":"create","scene":"1","name":"Dock","parts":{"visual":{"shape":"wedge"}}},
        {"op":"translate","ids":["2"],"offset":[4,0,-1]}
    ]});
    let mut lib = Editor::create(&root.join("library"), "Harbour").unwrap();
    lib.apply(serde_json::from_value(edit.clone()).unwrap(), false).unwrap();
    lib.save().unwrap();
    let expected = lib.bytes().unwrap();
    let cli = root.join("cli");
    for args in [["init", "Harbour"], ["run", &edit.to_string()]] {
        let result = Command::new(env!("CARGO_BIN_EXE_kit")).arg(&cli).args(args).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
    assert_eq!(expected, std::fs::read(cli.join("project.json")).unwrap());
    let path = root.join("agent");
    let mut server = Command::new(env!("CARGO_BIN_EXE_kit"))
        .arg(&path)
        .args(["mcp", "--allow", "edit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let out = server.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(std::result::Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut ask = |id: u32, method: &str, params: Value| {
        let mut req = json!({"jsonrpc":"2.0","method":method,"params":params});
        if id != 0 {
            req["id"] = json!(id);
        }
        writeln!(input, "{req}").unwrap();
        input.flush().unwrap();
        if id == 0 {
            return Value::Null;
        }
        let response = rx.recv_timeout(Duration::from_secs(8)).unwrap();
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["id"], id);
        response["result"].clone()
    };
    let init = ask(
        1,
        "initialize",
        json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"1"}}),
    );
    assert!(init["capabilities"]["tools"].is_object());
    ask(0, "notifications/initialized", json!({}));
    assert_eq!(ask(2, "tools/list", json!({}))["tools"].as_array().unwrap().len(), 3);
    let schema = ask(3, "tools/call", json!({"name":"describe","arguments":{"name":"create"}}));
    assert!(schema["structuredContent"]["schema"]["properties"]["scene"].is_object());
    let mut run = |id, v| ask(id, "tools/call", json!({"name":"run","arguments":{"request":v}}));
    run(4, json!({"op":"init","name":"Harbour"}));
    let mut preview = edit.clone();
    preview["preview"] = json!(true);
    assert_eq!(run(5, preview)["structuredContent"]["changed"], 2);
    assert!(Editor::open(&path).unwrap().project().records.is_empty());
    assert_eq!(run(6, edit)["structuredContent"]["changed"], 2);
    assert_eq!(expected, std::fs::read(path.join("project.json")).unwrap());
    for (i, op) in [
        json!({"op":"import","name":"Bad","source":"bad.png"}),
        json!({"op":"simulate","scene":"1"}),
        json!({"op":"play","scene":"1"}),
        json!({"op":"export","scene":"1"}),
    ]
    .into_iter()
    .enumerate()
    {
        let reply = run(7 + i as u32, op);
        assert_eq!(reply["isError"], true);
        assert!(reply["structuredContent"]["error"].as_str().unwrap().contains("permission"));
    }
    assert_eq!(run(11, json!({"op":"undo"}))["structuredContent"]["changed"], 2);
    assert!(Editor::open(&path).unwrap().inspect(Id(2)).is_err());
    run(12, json!({"op":"redo"}));
    assert_eq!(expected, std::fs::read(path.join("project.json")).unwrap());
    drop(input);
    assert!(server.wait().unwrap().success());
    std::fs::remove_dir_all(root).unwrap();
}
