# Status of studio

## Works today

- **Rubrix Studio** (`crates/studio`), the editor with a window, on Windows. World with handles, explorer, library, properties, search for everything, history, problems, and games in the same view or in windows of their own. It uses the same operations as the command line and agents, and all of them can work on a project at the same time. See [the window](docs/window.md).
- [Headless authoring](README.md). The Rust editor owns typed changes, undo/redo, validation, hierarchy, templates, imports, queries and builds. Source and local history are separate.
- The core checks only what a change can have made wrong, keeps the history in memory and on disk, notes each step in a journal, and saves in the background (`authoring::Keeper`). Several editors share one history, and a list of steps knows their names without reading them. See [saving](docs/design.md#saving).
- `kit` offers the same workflow through a CLI and three local MCP tools. Static rendering, sandboxed game screenshots, recorded input and loopback multiplayer use the engine helpers.
- [Sunbell Quay](examples/sunbell.py) builds a playable island through the public tools. Tests compare Rust, CLI, MCP and Studio bytes, 1,000 reversible edits, bad graphs, stale saves and import recovery.
- Tests use Studio without a window (`studio::harness`): real mouse and key events, real files, real games in the sandbox, and pictures on DX12, Vulkan and WARP.

- File → Export game, `kit export` and MCP share one checked, signed .rbix export with a rendered cover. Hash-named folders are available for static websites. See [the creator guide](README.md#share-a-game).

## In progress

The first Windows developer preview includes pinned standalone builds and CI. A custom game with an empty argument now previews and exports through kit. Studio displays the approved core licence in About. Run `python prepare.py --check` from a fresh clone.

The owner reviewed export, creator keys and the MCP permission boundary on 24 December 2026. Phase 6 is built. Its results and what misses the budget are in `workspace/handbook/phases/phase-6.md`.

## Next

The session with a person: `workspace/handbook/phases/phase-6-session.md`.

## Known problems

- Full source saves still scale with project size. They happen on another thread. Files of old changes have no automatic collection. No nested template instances or embedded template cameras.
- Studio tells screen readers nothing. egui offers it, and our window does not pass it on yet.
- Rows of running tables are shown only for a game in Studio's own view. Rooms and own windows report their output and connections.
- The CLI and MCP tests ran on one Windows PC. No interactive third-party agent session was required or tried.
- `cc`, `libc`, `rustix` and `smallvec` have older versions here than in `engine`, because Cargo refuses versions younger than 7 days. `dev check` says how to bring them together, from 2026-12-30 on.

Standalone builds preserve development line tables for game diagnostics and apply the same dependency profile to nested Cargo runs. The standalone formatter checks all local workspace members without following other repositories’ test dependencies.
