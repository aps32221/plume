# Plume

**English** | [繁體中文](README.zh-TW.md)

Plume is a browser rendering engine written from scratch in Rust. Give it HTML, CSS and JavaScript, and it gives you back pixels, a live DOM, or both.

It contains no code from Blink, Gecko or WebKit. The HTML parser, CSS cascade, layout, painting, SVG and Canvas 2D are all its own, in about 40,000 lines you can read and change.

![A page drawn by Plume: mixed scripts, emoji, flexbox, grid, a table, form controls and SVG](docs/sample.png)

*Drawn by Plume from [bench/pages/first.html](bench/pages/first.html).*

## Why Plume

- **Small.** The command line tool, with the engine, JavaScript and WebAssembly inside, is a single file of about 10 MB.
- **Easy to embed.** The core renders into a plain `&mut [u32]` buffer. It needs no window, no GPU and no network. Everything a page wants from outside goes through one trait, `Host`, so your program decides what a page may do.
- **Light on memory.** A browser built on Plume used 4 to 8 times less memory than Edge on five test pages. Elements that match the same rules share one style, fonts are memory-mapped, and the image and glyph caches have upper limits.
- **Measured in the open.** Results from the official web platform tests are listed below, weak areas included. The test versions are pinned, so you can repeat them.
- **Partly proved.** The Rust code for blending pixels, indexing pictures, reading MP4 boxes and limiting image memory is itself proved with Verus. Nine algorithms, most of them about memory and speed, have models proved in Lean 4: cache limits, style sharing, restyling, blurring, thread scheduling and more. Random tests compare the Rust code with most of them.
- **Free to use.** MIT or Apache-2.0, at your choice. Commercial use is fine.

It suits HTML-to-image rendering, app interfaces written in HTML, automated page checks, and learning how a browser works. It is version 0.1 and **not a replacement for Chrome or Firefox**: large modern sites may look wrong or miss features. See [What is missing](#what-is-missing).

## Quick start

You need [Rust](https://rustup.rs) and a C compiler (for QuickJS).

```sh
git clone https://github.com/aps32221/plume
cd plume
cargo build --release      # about 5 minutes; "--profile fast" builds sooner

# Turn a page into a picture (no scripts)
target/release/plume render page.html -o page.png --size 1280x800

# Load a page with its scripts and evaluate an expression
target/release/plume run page.html -e "document.title"
```

With `--profile fast` the program is in `target/fast` instead.

## Use it as a library

```toml
[dependencies]
plume = { git = "https://github.com/aps32221/plume" }
```

```rust
use plume::{css::media::MediaEnv, page::Page, paint::list::IRect, text::FontCx};
use std::rc::Rc;

fn main() {
    let env = MediaEnv { width: 800.0, height: 600.0, dppx: 1.0, dark: false };
    let html = b"<h1 style='color:teal'>Hello</h1>";
    let mut page = Page::from_bytes(
        html, "text/html;charset=utf-8", "about:blank".parse().unwrap(),
        Rc::new(FontCx::new()), env, false,
    );
    let mut pixels = vec![0u32; 800 * 600]; // 0x__RRGGBB
    page.render(&mut pixels, IRect::new(0, 0, 800, 600), 800, 1.0);
}
```

For scripts, input events and frames, use `View` and `Host` from `plume-js`.

| Crate | What it does |
|---|---|
| `crates/plume` | Parsing, style, layout and painting. No scripts, no network |
| `crates/plume-js` | DOM and Web APIs, events, iframes, WebAssembly, and the embedding interface |
| `crates/plume-media` | MP4 (H.264 and AAC) playback, using the decoders built into Windows |
| `crates/plume-cli` | The `plume` command: render, run scripts, run tests |

## What works

- **HTML and XML**: the full WHATWG tokenizer and tree construction, and legacy encodings
- **Layout**: block, inline, float, flexbox, grid, tables, positioning, right-to-left text
- **Painting**: gradients, shadows, filters, masks, blending, transforms, web fonts, colour emoji
- **Pictures**: PNG, JPEG, GIF, WebP, BMP, ICO and SVG, with animated GIF, PNG and WebP
- **Scripts**: DOM, events, `fetch`, WebSocket, Canvas 2D, custom elements, observers, streams, WebAssembly

Development and all the numbers here are on Windows. Font lookup has paths for Linux and macOS, but those systems have not been tested, and video and sound do not play there.

## Standards conformance

Measured on 25 December 2026 against web-platform-tests at a fixed commit, only in the directories listed in [tools/fetch-testdata.sh](tools/fetch-testdata.sh).

| Suite | Passed | Rate |
|---|---:|---:|
| HTML tokenizer (html5lib) | 7,042 / 7,042 | 100% |
| HTML tree construction | 3,898 / 3,898 | 100% |
| Layout: CSS 2 | 5,612 / 5,938 | 94.5% |
| Layout: newer CSS modules | 5,794 / 9,899 | 58.5% |
| Script: `url` | 9,553 / 10,690 | 89.4% |
| Script: `dom` | 9,591 / 12,138 | 79.0% |
| Script: `wasm/jsapi` | 843 / 1,079 | 78.1% |
| Script: `html/webappapis` | 754 / 1,448 | 52.1% |
| Script: `encoding` | 372,311 / 1,139,932 | 32.7% |
| Script: `domparsing` | 318 / 2,868 | 11.1% |

Layout tests compare the picture of a test with that of its reference. None of them crashed or hung; three `html/webappapis` files did crash. A further 2,925 layout tests were skipped, because they need scripts or their reference is missing, and are not in the rates. Among the newer modules, flexbox is at 79% and grid at 36%.

## Speed and memory

Plume uses far less memory than Edge. Building a page and restyling it take about as long, and changing the width or a single text is slower.

Measured against Edge 160 (Blink) on an Intel Core i5-9400F with Windows 11. Each cell is Plume / Edge, and lower is better.

| Page | Elements | Memory (MB) | Build (ms) | Restyle (ms) | New width (ms) | One text changed (ms) |
|---|---:|---:|---:|---:|---:|---:|
| Long text | 3,473 | **33** / 273 | **44** / 53 | **40** / 54 | 43 / **11** | 35 / **0.5** |
| Deep DOM | 35,161 | **75** / 321 | 176 / **164** | **154** / 163 | 159 / **58** | 72 / **<0.1** |
| Flexbox and grid | 16,507 | **47** / 298 | 108 / **101** | 99 / **80** | 98 / **29** | 75 / **2.6** |
| Large table | 18,008 | **51** / 357 | **106** / 140 | **94** / 125 | 97 / **63** | 67 / **57** |
| Wikipedia article | 9,595 | **41** / 259 | 132 / **94** | 86 / **64** | 93 / **24** | 38 / **<0.1** |

- On every page both engines produced the same number of elements and the same body height.
- Memory is the private memory of the whole browser with the page open. For Plume that is Petrel, a browser built on it that is not public yet. Edge runs headless and splits its work over several isolated processes, which costs memory and buys security.
- Edge is much faster at small updates because it redoes only the affected part of the layout. Plume limits which styles it recomputes, but lays out the whole page again.

To repeat the timing: `python bench/pages.py && python bench/compare.py`. The script runs on Windows, needs Python with `playwright` and the Firefox and WebKit builds from `playwright install`, because it compares those as well.

## What is missing

- Shadow DOM, CSS animations and transitions, subgrid, vertical writing
- Web Workers, WebGL, `contenteditable`, XPath, the SVG DOM
- WebM, documents inside `<object>`, blobs shared between documents

JavaScript runs in an interpreter without a JIT, so pages with heavy scripts are clearly slower than in V8.

## Proofs

There are two kinds. [proofs/README.md](proofs/README.md) says what each covers and what you still have to trust.

**The code itself.** [crates/plume-kernel](crates/plume-kernel/src/lib.rs) holds small functions the engine runs, with contracts that [Verus](https://github.com/verus-lang/verus) checks against their Rust source. The method is that of Anthropic's [Rattle](https://github.com/anthropics/rattle).

| Functions | Proved for every input they accept |
|---|---|
| Blending pixels | Fast arithmetic without divisions gives the exactly rounded result, and no channel overflows into another |
| Indexing pictures, splitting work | Every index lies inside the picture, and every row belongs to one thread's band |
| Finding numbers, boxes and samples in MP4 files | Any bytes at all are handled without a panic or a read outside the file |
| Limiting image memory | The budget holds unless the current frame alone needs more, the oldest pictures go first, and no more than necessary |

**Models.** [proofs/Plume.lean](proofs/Plume.lean) proves properties of **models** of nine algorithms, most of them about memory and speed. It contains no `sorry`.

**Memory**

| Theorem | Meaning |
|---|---|
| `Sharing.same`, `Sharing.fewest` | Sharing styles never changes a result, and stores one style per combination of rules and parent, which is the fewest possible |
| `Caches.ceiling` | The glyph and word caches never hold more than their limit plus one entry, however long the program runs |
| `Budget.ceiling`, `Budget.keeps` | Decoded pictures stay within the budget, unless the current frame alone needs more. Nothing the frame uses is thrown away |
| `Budget.oldest_first`, `Budget.lazy` | Pictures unused for longest go first, and no more of them than necessary |
| `Lines.must_remember` | One-pass line breaking has to remember the width used so far, so that state cannot be saved |

**Speed**

| Theorem | Meaning |
|---|---|
| `Restyle.same`, `Restyle.local_work` | Restyling after a change gives the same result as starting over, and computes no more styles than there are elements in the affected parts |
| `Restyle.stops` | If an element's new style looks the same to its children, the work stops there |
| `Blur.same`, `Blur.linear` | The running sum gives exactly the blur, with at most 2 additions per sample in each pass, whatever the radius |
| `Threads.even`, `Threads.twice` | Handing the next band to the next free thread takes at most twice as long as the best possible split |
| `Caches.rare` | A cache is emptied only after more than a full cache of new entries has arrived |
| `Lines.must_read` | Line breaking has to look at every item, so linear time cannot be beaten |

**Correctness**

| Theorem | Meaning |
|---|---|
| `Lines.fewest`, `Lines.valid` | Greedy line breaking always gives a valid result with the fewest lines |
| `Margins.collapse_spec`, `Margins.strut_eq` | Keeping two numbers gives the margin the CSS specification defines, at any nesting depth |
| `Bands.one_owner` | In multi-threaded painting, each row of pixels belongs to exactly one band |

What this does not say:

- Apart from `plume-kernel`, the Rust code itself is not proved. Random tests in [crates/plume/tests/model.rs](crates/plume/tests/model.rs) compare it with the models, except for the thread schedule and the amounts of work, which they do not measure.
- The models simplify. Blurring uses whole numbers instead of floating point, the thread model ignores the cost of starting threads, and `Restyle` assumes that the right styles were marked as out of date.
- There is no proof that the engine as a whole is the fastest or the smallest. For that, see the measurements above.

## Development

```sh
sh tools/fetch-testdata.sh                      # test data, about 1.5 GB
cargo test --profile fast                       # unit, model and html5lib tests
cargo build --profile fast -p plume-cli
target/fast/plume reftest testdata/wpt          # all layout tests
target/fast/plume wpt testdata/wpt dom          # script tests of one directory
bash tools/verify.sh                            # the proofs, with Verus and Lean 4
```

## Built with

Plume relies on these projects for the parts it does not write itself: [QuickJS-ng](https://github.com/quickjs-ng/quickjs) through `rquickjs` (JavaScript), `wasmi` (WebAssembly), `swash` (glyph outlines and shaping), and `unicode-bidi`, `encoding_rs`, `image`, `wuff`, `url` and `memmap2`.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option. You may use, change and redistribute Plume, including in commercial products, as long as you keep the copyright and license notice.

Unless you state otherwise, any contribution you submit is licensed under both, without additional terms.
