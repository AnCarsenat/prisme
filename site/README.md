# The website

Source of <https://ancarsenat.github.io/prisme/>, built and deployed by
`.github/workflows/pages.yml` on every push to `main` that touches `docs/`, `site/`,
`README.md`, or the code the browser simulator is built from (pull requests build and check it
without deploying).

| Served at | From |
|---|---|
| `/` | `index.html`, `style.css`, `assets/` (a hand-written page: no JavaScript, no external requests) |
| `/docs/` | `docs/**/*.md` as an [mdBook](https://rust-lang.github.io/mdBook/), with `book/` (configuration, table of contents, the docs' home page, the accent colour) |
| `/sim/` | `sim/` (the page, its style and script) and `sim/pkg/`, the launcher and apps built to WebAssembly by [`tools/websim/build.sh`](../tools/websim/README.md) |

```
site/build.sh                       # into target/site/public; downloads the pinned mdBook
python3 -m http.server -d target/site/public 8000   # then open http://localhost:8000/
```

The simulator needs the `wasm32-unknown-unknown` Rust target (`rustup target add
wasm32-unknown-unknown`); `tools/websim/build.sh` downloads the pinned wasm-bindgen the same way
as mdBook (or uses `$WASM_BINDGEN`).

`build.sh` uses `$MDBOOK`, else `mdbook` on the PATH if it is the pinned version, else downloads
the pinned release into `target/site/tools` and checks its SHA-256 first. Nothing is installed on
the system.

- **A new page in `docs/`** must be added to `book/SUMMARY.md`: the build fails otherwise.
- **Links**: write them as on GitHub, relative (`[Apps](APPS.md#settings)`). Links between docs
  stay links between pages; a link out of `docs/` (`../tools/sim/README.md`) becomes a link to
  the file on GitHub, and an image there is copied into the site (`stage.py`). `check_links.py`
  then fails the build on any link to a missing page or `#anchor`.
- **Screenshots** in `assets/screens/` are golden test images scaled 2× with nearest-neighbour
  (`magick IN.png -filter point -resize 200% OUT.png`), shown at 320×240 CSS pixels (and at
  640×480 in the hero), so they stay sharp. The README uses the same files.
