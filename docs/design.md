# Headless authoring and the Studio boundary

Decisions D-0014, D-0015 and D-0032. Contracts in `contracts/docs/projects.md`. Start with the [creator guide](../README.md).

    Rubrix Studio             CLI      MCP over stdio
     (window.md)               |        |
             |             kit::actions::App
             |                 |
             +-------- authoring::Editor -------- project.json
                           |         |
                      Change log     +-- import, compress, asset-cache
                           |         |
                      undo / redo    +-- compiled level -> engine helpers

## Editor ownership

A front end owns a single `Editor`. Its project is readable, mutation goes through `apply(Batch, allow_import)`. One call that is no preview makes one reversible `Change` with the previous and next record per changed id and the allocator state. Use those ids to invalidate affected rows, selection and viewport objects. `children(id)` is the hierarchy index. `world(project, id)` resolves parent transforms. `find` is paginated, `inspect` exposes one local and world view. Selection, hover, snapping, gizmo state and window layout belong to [the window](window.md).

The editor remembers the first value touched. A batch is checked by what it can have made wrong: the records themselves, everything below an object that moved, and whoever refers to something that is gone. That gives the same answer as checking everything (a test compares both on 30,000 random changes) and takes a time that depends on the change. Preview always rolls back. `try_out` and `take_back` do the same for a drag that somebody has not finished.

## Saving

The source is one document, so saving rewrites all of it. In the example with 100,000 objects this takes a third of a second. Three things keep that away from whoever is editing:

- **The history is in memory** and shared with the disk: a change is a file named by its BLAKE3, and the undo and redo stacks are keyed by the exact revision of the project. `Editor::save` writes and syncs these first, then atomically replaces the source. A writer lock plus a revision check protects somebody else's save. Up to 4,096 steps are kept.
- **A journal** (`.studio-cache/<revision>.journal`) names each step since the last save. `Editor::open` makes them again. So a program that ends in the middle of its work loses nothing.
- **A `Keeper`** has a second copy of the project on another thread. It hears of every step, notes it in the journal, and saves a while after the last one. An editor with a window never waits for the disk.

Everybody who works with a project meets at its source file: Studio, the command line, agents through MCP. Each of them reads the revision that the others have saved, and all share one history. When somebody else has saved, `Editor::catch_up` takes that over and puts steps on top that they did not know. If both changed the same thing, the version of the open editor stays, as one step that can be taken back. `kit` saves every batch at once. Before each request it reads the source again if somebody has saved it, or if Studio has noted a step since then, so an agent knows what a person did a moment ago.

Studio says what another program has done, for as long as it is part of the project: what it was called, a way to look at it, and a way to take it back. The history is one line, so the button says when newer steps of the person go along.

Deleting the ignored cache forgets history and requires an asset refresh. Studio imports what is missing by itself, in the background, and changes nothing in the project for it. An editor removes its own old lists of steps beyond 16. Change files have no garbage collection yet.

## Adapters

The library has no GPU, window or audio dependency. `kit::actions` exposes discovery, schema descriptions and execution for automation. The Rust binary adds command parsing and the local rmcp server. One locked document serialises MCP calls. Introspection uses the same typed variants as deserialisation. Only schemas reachable from one selected operation are returned. The server never accepts a new project root, grant list, native program, remote address or arbitrary output path in a request.

Studio keeps one editor in memory and a scene beside it that follows each change. A gesture is one checked transaction when it ends. No motion of the mouse reaches the disk or MCP. A command line that renders cooks the whole scene each time.

## Runtime boundary

The source asset files stay project-local. A file from elsewhere is copied into `assets/` with everything that it names, if it can be read (`storage::import_from`). The existing engine importer checks glTF dependencies, generates detail levels and compresses textures. The tool records the dependency fingerprints and stores a separate checked blob by hash. Each build flattens one scene and references the used blobs once. Static colliders include form, size, offset, friction and bounce. Dynamic state belongs to the portable game. Template nesting, animated models, general custom component bindings, affine shear and independent per-scene concurrent saves are outside v0.

Preview helpers are resolved beside the installed tool. Machine code lives in their own runtime cache outside the project. Games receive cooked data on the supervisor pipe. The player decodes visual resources and the headless room uses collision geometry. Play changes never write back into the authored project. Studio reads rows of the running game and marks them as such. Taking a value from there into the project would be an explicit operation, which does not exist yet.

## Export

The export operation in kit has separate export, run and render permissions. It validates sources, cooks the chosen scene, checks the module with a short supervised simulation and renders the cover. The last field of a v0 level is its list of assets. Export verifies each serialized asset against that exact tail before splitting. A player concatenates the pieces, preserving all the bytes of the cooked level. The headless server sees the same physics as Studio.

The sheet runs this operation on a worker against the saved revision. A stale revision must be reopened. Names under .studio-cache/exports use the checked slug, release and a manifest hash prefix. An MCP request cannot name the output directory or signing key. See the [creator guide](../README.md#share-a-game) and `contracts/docs/packages.md`.
