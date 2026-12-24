<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mark-dark.svg">
  <img src="docs/mark.svg" alt="Rubrix Studio" height="66">
</picture>

# Rubrix Studio

[![Verify](https://github.com/RubrixProject/studio/actions/workflows/verify.yml/badge.svg)](https://github.com/RubrixProject/studio/actions/workflows/verify.yml)

[Rubrix](https://github.com/RubrixProject/rubrix) · [Engine](https://github.com/RubrixProject/engine) · [Studio](https://github.com/RubrixProject/studio) · [Launcher](https://github.com/RubrixProject/launcher) · [SDK](https://github.com/RubrixProject/sdk) · [Contracts](https://github.com/RubrixProject/contracts) · [Games](https://github.com/RubrixProject/games)

Create scenes, try them in a running game and export portable releases. The editor, kit command line and local MCP server use the same Rust editing operations. An agent can preview a change, apply it as one edit and leave it in Studio’s undo history.

![Editing the Breakwater arena in Studio](docs/editor.png)

Unpack **Studio** or **Complete** from the [release channel](https://github.com/RubrixProject/rubrix/releases). Start rubrix-studio.exe and open Examples/Tideball. Select a stripe, change its colour, press F5 to test and F5 again to return. Follow the export instructions below. No build tools are required for scene edits.

[Editing model](docs/design.md) · [Window and shortcuts](docs/window.md) · [Example generator](examples/sunbell.py)

Studio uses contracts, Engine libraries and preview executables, and the SDK explorer sample. After a source check run `target/debug/kit.exe --json PATH summary` against a project. The integrated `dev` commands below run from the parent of the repositories.

## Share a game

Open your scene, wait for **Saved** and use **File → Export game**. Set the title, creator, description, a stable game ID and a positive release number. The automatic cover uses the first scene view or a sandboxed screenshot for a custom module. Enter a camera ID to use a specific view. **Show exports** opens the folder with the signed .rbix. Share only this file. Players can use a separate trusted copy of Rubrix Launcher.

    .\dev kit build/island export 1 1 "Harbour Studio"

The numbers are scene ID and release. A JSON request for `kit PROJECT run` or MCP can include all the fields below. The same file is produced by default. Change `folder` to true for a static website. MCP needs `--allow export,render,run`. Export never publishes anything.

    {"op":"export","scene":"1","title":"Island","slug":"island","creator":"Harbour Studio","description":"Explore the harbour.","version":1,"folder":false}

Keep the whole .studio-cache/exports subdirectory for a web release together. Host it over HTTPS and link to `rubrix://install/https://example.org/island/`. The URL needs its last slash. A direct .rbix link also works. Use simple URL characters and no redirects. Include the creator fingerprint separately so recipients can compare it.

The first export creates a private Ed25519 key in %LOCALAPPDATA%\Rubrix\Creator\signing.pk8. Back it up privately. It is an unencrypted file protected by your account. Set RUBRIX_SIGNING_DIR to a separate private folder before starting Studio for a different signing identity. Never put that folder inside a project. Updates need the same key and slug and a new release number. Losing the key loses the ability to update the same game.

Only the portable game, cooked level and assets, rendered cover and signed metadata travel. WebAssembly can be inspected and reverse engineered. Inspect custom modules for private strings and remove debug information and absolute paths at build time. Reproducibility requires the same module, cooking tools, rendered pixels, release settings and signing key. Different GPUs can produce different cover pixels.

For a trusted local native Windows test, use `dev native PROJECT --scene 1`. For your own Rust module also pass `--game-crate PATH --game-type TYPE` naming a trusted library and its public Game implementation. This compiles and runs native code without isolation. Never do this with a package or untrusted source. Native game redistribution is on hold pending review of the linking exception.

## Rubrix Studio

    .\dev studio                    the first page: new project, open one, or go on with one
    .\dev studio build/island       open a project

Works on Windows with DX12 or Vulkan. The first start builds the editor and the programs that run games, which takes some minutes.

| | |
|---|---|
| Look around | Hold the right button and move the mouse, and fly with W A S D Q E. The middle button moves sideways, the wheel goes nearer. Alt and the left button go around what is chosen |
| Choose | Click. Shift or Ctrl adds. A double click goes into a group or an instance. A frame that begins at an empty place chooses what lies in it |
| Change | Drag a thing over the ground, or W, E and R for handles that move, turn and resize. With Alt a copy moves. Escape while dragging takes everything back |
| Everything else | Ctrl+K finds commands, objects and things of the library. F1 shows all keys |
| Try it | F5, and F5 again to go back. Beside "Play" are a window of its own and rooms with several players |

Studio saves by itself. If the computer stops in the middle of the work, the steps since the last save are made again. Whatever an agent or the command line changes in an open project appears at once, with a bar that undoes it.

## Start with a playable scene from the command line

From the parent workspace in PowerShell, build once and use the creator tool directly. The first command builds the engine helpers and the default explorer game as well.

    .\dev kit
    $kit = (Resolve-Path .\build\cargo\release\kit.exe).Path
    $project = "build/island"
    & $kit $project init Island
    & $kit $project search
    & $kit $project describe create

Send one group through stdin or save its JSON and use `run '@deck.json'`. Choose a new project directory on each run.

    @'
    {"version":0,"label":"Build the deck","edits":[
      {"op":"scene","name":"Landing"},
      {"op":"create","scene":"1","name":"Deck","transform":{"position":[0,-0.5,0],"scale":[14,1,16]},"parts":{"visual":{"colour":"#de8848"},"body":{"friction":0.8}}},
      {"op":"create","scene":"1","name":"Lens","transform":{"position":[7,5,11]},"parts":{"camera":{"target":[0,0,0],"fov":53}}},
      {"op":"create","scene":"1","name":"Lamp","transform":{"position":[2,1.8,0]},"parts":{"lamp":{"light":[5,2,1],"reach":8}}},
      {"op":"spawn","scene":"1","position":[0,0.1,4]}
    ]}
    '@ | & $kit $project run -
    & $kit $project validate
    & $kit $project render 1 3
    & $kit $project screenshot 1
    & $kit $project simulate 1
    & $kit $project multiplayer 1 4
    & $kit $project changes
    & $kit $project undo
    & $kit $project redo

Only a person should run `& $kit $project play 1`. Add a final `3` for three automated companions. WASD moves, Shift runs, Space jumps and 1 returns to the start. Click to capture, Escape to release, close the window to stop. Networking is loopback-only here.

## Edit, automate and inspect

- Use `kit --json PROJECT COMMAND` for one JSON reply. Success exits 0. Failure exits 1 with an error. For a build-and-run shortcut use `dev kit --json PROJECT COMMAND`. The outer report puts the tool reply in `result`.
- IDs are quoted decimal strings. Read `summary` for the next id and source revision. Supply unused ids explicitly when later edits in the batch need them. Add `"preview":true` to a batch to inspect its difference. Then omit preview and pass `"expected"` with the revision. Every CLI or MCP edit saves automatically. A rejected edit leaves the source untouched.
- Use `inspect 2` for one record and its world pose. Use `find '{"text":"deck","limit":10}'` for a page. For the next page pass the last `after` value. Filters include scene, parent, roots, prefab, component, name text and property key. A multi-selection is an array of ids. Use `translate` or a batch.
- Source is `project.json` plus project-relative assets. Copy a source folder into the project, then register it with `run '{"op":"import","name":"Bell","source":"assets/bell.glb"}'`. Assign its id with `parts.visual.mesh`. Import PNG or JPEG with the same operation and use the id in a shared material's `paint.texture`. A material set on a model replaces its material slots. Film and gameplay lighting share the same environment.
- `validate` checks source dependencies, including external glTF buffers. After changes, run `reimport` with the asset id, or `refresh` for all assets. Run `refresh` on a fresh checkout to regenerate missing data. Studio does that by itself when it opens a project. Keep `.studio-cache` out of version control. Undo reverses asset registration and metadata. It cannot reverse edits made to external source bytes outside the tool.
- A prefab is a named hierarchy. Create it with `prefab`, create children with its id as `scene`, then `instantiate` into a real scene. `capture` copies a subtree into a template. An `override` selects one template child and replaces only the specified component or transform fields on that instance. `grid` creates many objects or instances in one operation. See [Sunbell Quay](examples/sunbell.py).
- For a custom game, copy a matching Wasm module into the project and run `{"op":"game","scene":"1","module":"games/race.wasm","argument":"laps=3"}`. The start argument goes to `World::argument()`. Authored properties and links are editor metadata in version 0. They are not injected into arbitrary gameplay tables.
- To drive the game without touching OS input, use `{"op":"simulate","scene":"1","ticks":180,"inputs":[{"tick":1,"axes":[0,1,0,-0.18]},{"tick":42,"buttons":1,"axes":[0,1,0,-0.18]}]}`. Actions hold until replaced. Button bits are in `contracts/docs/game-interface.md`. Change the op to `screenshot` for visual feedback. Static renders accept a camera id, backend, frame count and size. Results give project-relative paths and timings.

## Connect an agent

Use [Codex CLI](https://developers.openai.com/codex/mcp/) or [Claude Code](https://code.claude.com/docs/en/mcp). Choose the client you use. Run its registration command in the intended working environment. These commands are for the user and modify the respective client's settings.

    $kit = (Resolve-Path .\build\cargo\release\kit.exe).Path
    $project = (Resolve-Path .\build\island).Path
    codex mcp add rubrix -- $kit $project mcp --allow edit,import,render,run,loopback
    claude mcp add --transport stdio --scope local rubrix -- $kit $project mcp --allow edit,import,render,run,loopback

Register the executable directly so build messages never enter protocol stdout. Omit `--allow` for inspection only. The server uses the official Rust MCP SDK and local standard streams. No accounts, model provider, API key or Rubrix service are required by the server.

| Grant | Additional capability |
|---|---|
| read (default) | Summary, reload, search, inspect, validation, history |
| edit | Create and change the selected project, undo, redo, save |
| import | With edit, parse project-local source assets and regenerate caches |
| render | Cook and draw static scenes into the local cache |
| run | Execute portable game code in the existing sandbox. Screenshots also need render |
| export | With render and run, sign a local package. Does not publish it |
| loopback | With run, simulate a local multiplayer room. No remote address, publishing or arbitrary shell access |

Only three tools are exposed. Call `search` with `{"query":"prefab"}` or an empty query, `describe` with `{"name":"create"}` and `run` with `{"request":{"op":"summary"}}`. Batch requests go inside the same `request` field. Use `find` to narrow the selection, preview a batch, apply it, render, inspect and adjust. Use `changes` with offset and limit to review the last delta. `undo` reverses one group. `reload` reads changes saved by another editor. Responses use structured content and text, plus an inline PNG up to 2 MiB. Larger images remain files. No MCP operation can open a visible window.

## Reproduce the demonstration

    python studio/examples/sunbell.py $kit build/my-quay
    & $kit build/my-quay play 1

The example uses a new directory, generates original glTF, GLB and PNG source assets and uses CLI and real MCP stdio operations to make the level. It checks preview, save, reopen, exact undo and redo, image restoration, gameplay and four-client loopback play. Evidence goes in the project's `views` folder.


## Build and test independently

From an empty directory with Git, Python 3.11+, [rustup](https://rustup.rs) and a C++ toolchain, run the commands below. On Windows use the Visual Studio C++ build tools and Windows SDK.

    git clone https://github.com/RubrixProject/studio.git
    cd studio
    python prepare.py --check

The helper fetches pinned source dependencies beside the clone and installs the pinned Rust 1.100.0 toolchain with the Wasm target. It refuses to overwrite an existing checkout. For subsequent changes run `cargo build --locked --workspace` and `cargo test --locked --workspace`. Use `--local NAME` to opt into a local dependency or follow the [integrated guide](https://github.com/RubrixProject/rubrix/blob/main/handbook/engineering/develop.md).

Windows 11 x64 is the tested system. Game interface 0.4 and v0 formats may change. [Status and limitations](STATUS.md) · [Contributing](https://github.com/RubrixProject/.github/blob/main/CONTRIBUTING.md) · [Private security reports](https://github.com/RubrixProject/.github/blob/main/SECURITY.md) · [Licensing including AGPL-3.0-only](LICENSING.md)
