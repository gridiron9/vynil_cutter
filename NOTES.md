# Development Notes

## What Is Finished

- **HPGL Parser & Error Reporting (`core/src/parser.rs`):** Parses `IN`, `SP`, `PU`, `PD`, `PA`, and `PR` commands (both absolute and relative coordinates), converts plotter units (`40 units = 1 mm`) to millimeters, computes bounding boxes, and reports the exact byte offset on malformed parameters, dangling odd coordinates, or unsupported commands without crashing.
- **256-Byte Chunked Cutter Streamer (`core/src/sender.rs`):** Normalizes multi-point strokes into atomic single-coordinate commands (`PUx,y;` and `PDx,y;`), packs them strictly on `;` command boundaries so no packet ever exceeds `256` bytes, paces output per chunk, and appends a safe pen-up (`PU0,0;`) on normal completion or mid-stream cancellation.
- **C++17 / Qt 6 Desktop UI (`app/`):** Features a light-paper blueprint canvas with zoom-adaptive millimeter grids, top/left millimeter rulers with live cursor tracking, toggleable dashed travel moves, an offscreen HiDPI `QPixmap` cache with affine transform preview during active drag/wheel interaction (60+ FPS on `52,500` segments), a background worker thread for non-blocking streaming, an always-visible progress bar, and a dismissible error banner.

## Rust / C++ Boundary & Rationale

I placed all parsing, geometry extraction, coordinate normalization, 256-byte packet framing, and file streaming inside the Rust `plotview_core` static library, exposed across a minimal `#[repr(C)]` C-ABI boundary (`core/include/plotview_ffi.h` and `core/src/ffi.rs`).

Keeping the parser and serializer in Rust eliminates out-of-bounds buffer reads and memory leaks when handling untrusted or malformed `.plt` input, and makes the core logic directly unit-testable with `cargo test` without needing a GUI harness. C++ and Qt stay strictly responsible for windowing, `QPainter` rendering, user input, and marshaling progress/cancel callbacks onto the Qt event loop.

## AI Tools Used & How an Error Was Caught

I used Claude / Gemini during development for scaffolding the CMake + Cargo build integration, reviewing Qt `QPainter` HiDPI caching patterns, and drafting initial test cases.

**Where AI output was wrong and how I caught it:**
1. **Unbounded `PD` line serialization:** The initial Rust serializer emitted an entire multi-vertex polyline as a single `PDx1,y1,x2,y2,...;` command. When testing `samples/big.plt`, a single circle's `PD` string exceeded `256` bytes, causing the chunker to violate the 256-byte cutter packet ceiling. I caught this by inspecting the generated `*_out.plt` chunk sizes and writing unit tests asserting `chunk.len() <= 256` and `chunk.ends_with(b";")`, then refactored the serializer to emit atomic single-coordinate `PUx,y;` and `PDx,y;` commands.
2. **Stale cache invalidation during pan/zoom & FFI signature drift:** An earlier pass invalidated the offscreen `QPixmap` on every `mouseMoveEvent` and `wheelEvent`, which still caused ~95 ms frame spikes on `big.plt`, and introduced a return-type typo in `ffi.rs` (`-> plotview_parse` instead of `-> PlotParseResult`) alongside an unescaped newline in `MainWindow.cpp`. Catching the compiler errors during `cmake --build` and profiling pan/zoom on `big.plt` led to keeping the cached pixmap transformed during active drag/scroll and deferring vector re-rasterization until release/settle.

## Future Work

With more time, I would extend `plotview` in three directions:
- **Serial / USB Cutter Transport:** Add a real serial-port backend (`serialport` crate) alongside file export, including hardware flow control (RTS/CTS or XON/XOFF) and configurable baud rates / chunk delays in the UI.
- **Broader HPGL & HPGL/2 Command Coverage:** Support `PU`/`PD` without arguments (pen state toggle), `CI` (circles), `AA`/`AR` (arcs), `LB` (label text), and pen-speed (`VS`) / pen-force (`FS`) metadata.
- **Cut-Time & Path-Length Estimator:** Display estimated cut time and total cut vs. travel distance in millimeters in the status bar based on configured feed rates, plus a step-through / animated cut-path preview slider.