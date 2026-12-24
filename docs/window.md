# The window: Rubrix Studio

Crate `studio`, program `rubrix-studio`. Decisions D-0014, D-0015, D-0033, D-0034. What the core does is in [the design](design.md), what the engine gives to tools in `engine/docs/tools.md`, and the signs and colours in `workspace/brand/README.md`.

## How it is put together

    window::Tool  ->  shell  ->  studio::Studio  ->  app  ->  panels, viewport
                                   |    ^               |
      harness (tests, pictures) ---+    |               +--> work: document, stage, choice
                                        |               +--> play: a game in processes of its own
                         pictures: renderer, panels::Painter

- `shell` is the only part that knows a window. `harness` takes its place in tests, for pictures and for measurements. Both hand the same events to `Studio::think` and get the picture from `Studio::draw`. So whatever is tested without a window is what people see, except for the window itself, its dialogs and the clipboard.
- `app` and the panels know neither a window nor a card. What only the shell can do, such as asking for a file, is an `Order`.
- `commands` is one list of everything that somebody can tell Studio to do. Menus, keys and the search read it, so a command is called the same everywhere. The search also has the operations of `kit::actions`, so nothing exists only for the command line or only for people.
- `actions` turns a command into edits of the authoring core and changes nothing itself.

## Three copies of the world, and who may change them

| What | Holds | Changes when |
|---|---|---|
| `Document` | the project, through `authoring::Editor` | a step is made, tried out, undone or redone |
| `Stage` | the scene as the renderer and the pointer need it, from the same code that cooks levels | the document says which records a step touched |
| `Play` | nothing of ours. It hands a cooked copy to a game | never |

`Stage` remembers for every picture of an object which record it belongs to, and which part of its template (`Target`). That is how a click on a roof finds the house, and a double click the roof.

## What happens while somebody drags

1. The press decides what the gesture is (`viewport::Doing`), and until the release nothing else can begin.
2. Every movement tries the edits out (`Editor::try_out`) and takes the last ones back. Only the picture changes: no step, no file, no other thread hears of it.
3. The release makes one step. Escape, a lost focus or a second button takes everything back, and the project is what it was, to the last byte.

Fields work the same way: a number that is dragged or a colour that is chosen shows its effect at once and becomes one step at the end.

The step goes to the `Keeper`, which writes it into the journal and saves the whole project a moment after the last one, on its own thread. The word beside the name of the project says what is safe: "Saved", "Saving" or what went wrong. See [saving](design.md#saving).

## Finding what lies under the pointer

The processor does it: a tree of boxes around all pieces, then the triangles of the finest level of detail (`pick`). The answer is there in the same frame, and it is exact. A test compares it with the colours in the picture at thousands of places, most of them beside an edge, at four display scales.

## Games

`play` starts the same programs as `dev play` and `dev run`. A game runs in its sandbox and sends finished pictures, which appear in place of the world. Keys and mouse go to the game only after a click into it, and Escape takes them back. Rooms and windows of their own are processes that Studio only watches. When a game ends, for whatever reason, the world is where it was. Rows of its tables are read, never written.

## Others at the same project

An agent or the command line saves, the keeper notices the new file, and Studio takes the change over as a step with its name. A bar says what has changed and offers to undo it. One Studio per project: a lock file refuses the second. See D-0034.

## Look

`look` has the two sets of colours, the sizes, the fields, buttons, menus and signs. egui lays out and tells us what was pressed. Nothing of its default appearance is visible. Its triangles are painted by `engine/crates/panels`.

- Red marks what somebody is working on: the chosen row, the tool in use, the beginning of a section. A mistake is rose and has a sign, so that red keeps its meaning.
- Rows and fields are 22 points high, text is 13. Everything has its place on whole pixels.
- Something that cannot be done now stays visible and is grey.
- No text without a purpose, and no sign without a name in a tip.

## Trying it without a window

    cargo run --release -p studio --example act -- FILE

plays a text file such as `click "Pilot house 1"`, `key Ctrl+D`, `picture out.png`, and can record a film through ffmpeg. Its first lines explain it. `rubrix-studio --away 1280x720 --frames 60 --settings FOLDER` uses the real window outside of every monitor.
