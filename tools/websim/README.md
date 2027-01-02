# prisme-websim — the simulator in a browser

The same launcher and apps as [`tools/sim`](../sim/README.md), built for WebAssembly
(`wasm32-unknown-unknown`) and run by a web page: <https://ancarsenat.github.io/prisme/sim/>.
The page's source is [`site/sim/`](../../site/sim/); the website's build puts both together
([`site/README.md`](../../site/README.md)).

```
rustup target add wasm32-unknown-unknown   # once (user-level, no sudo)
tools/websim/build.sh target/websim/pkg    # the .wasm and wasm-bindgen's JS glue
site/build.sh                              # or the whole website, simulator included
python3 -m http.server -d target/site/public 8000   # then open http://localhost:8000/sim/
```

`build.sh` uses `$WASM_BINDGEN`, else `wasm-bindgen` on the PATH if it is the pinned version, else
downloads the pinned release into `target/websim/tools` and checks its SHA-256 first. The
version is pinned twice and must match exactly: `wasm-bindgen = "=X"` in `Cargo.toml`, and
`WASM_BINDGEN_VERSION` in `build.sh` (the script refuses to run otherwise). To move to a new
release, change both and the SHA-256 (the release asset's digest).

Size: about 1.5 MB of WebAssembly, about 0.5 MB as served compressed.

## How it works

- **No waiting.** Code in a page must return to the browser between events, so the launcher's
  blocking loop (`prisme_launcher::run_logged`) cannot run as is. It is split into
  `prisme_launcher::Session` (`frame`, then `handle` per event); the desktop and the device
  still run the same loop around it, and the page calls `Simulator::step` at each input and
  when the wait the launcher asked for is over (`setTimeout`, `requestAnimationFrame`).
- **The platform** (`src/core.rs`) is a `prisme_hal::Platform`: a framebuffer turned into RGBA
  for the canvas (dimmed by the backlight as on the desktop), a queue of events, the page's
  clocks. Off and screen off (Shift+On, On) set it asleep: the screen goes dark and the next key
  or touch only wakes it, as in the desktop simulator. It is a RAM boot, battery 87 %, and
  Settings > Power shows the desktop simulator's made-up readout (`prisme_hal::power::Fake`).
- **Keys**: the same table as the desktop simulator (`tools/sim/src/pckeys.rs`, shared as a
  file), from the page's `KeyboardEvent.key`. The on-screen keypad (`src/keypad.rs`) lays out
  all 51 G2 keys in HP's order, with the Shift legends Pr1sme gives them and the Alpha letters.
  Its keys are tapped, except Shift and Alpha: they go down and up with the pointer, so a finger
  held on Alpha gives its letter to every key tapped with another (`prisme_ui::held`).
- **Files**: one in-memory filesystem, saved as a text snapshot (`src/files.rs`) in the
  browser's `localStorage` when it changes, and read back at the next visit (a damaged snapshot
  is ignored: the example files). The page's *Erase saved files* button removes it.
- **Exam mode** is the launcher's, unchanged: what it blocks, hides and restores is the same as
  in the desktop simulator, on the browser's files.
- **Stops**: Settings > Restart to HP OS or USB loading mode stop the simulator with a message
  (there is neither in a browser); *Start Pr1sme again* restarts it on the same files.

## Not in the browser yet

- **The CAS** (Giac, C++) and **Python** (MicroPython or `python3`, started as a child process)
  are not in this build: their apps say so; Calc, Graph and the rest are Rust and run. The
  Program app edits programs but cannot run them. The Shell is the built-in one (no real shell).
- **Custom apps** are native programs: none here.

The way to add Giac and MicroPython later: build them for the web with Emscripten
(`wasm32-unknown-emscripten`; emsdk, pinned and checked like the other downloads) — either the
whole simulator on that target, with Emscripten's libc++ for Giac, or each engine as a separate
WebAssembly module the page loads on first use (Giac is several megabytes: better loaded only
when the CAS opens), reached from Rust through a small JavaScript interface implementing
`prisme_cas::Cas` and `prisme_python::Python`. MicroPython has an official web port
(`ports/webassembly`) to start from.
