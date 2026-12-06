# plotview — HPGL Vinyl Cutter Previewer & Chunked Stream Simulator

Cross-platform desktop application combining a **Rust core engine** (`core/`) with a **Qt 6 / C++17 GUI** (`app/`) over a zero-copy C-ABI FFI bridge (`core/src/ffi.rs` + `core/include/plotview_ffi.h`).

## Features

- **HPGL Parser (`core/src/parser.rs`):** Converts `IN`, `SP`, `PU`, `PD`, `PA`, `PR`, `VS`, `PG`, `WU`, and `PW` commands from 40 units/mm into millimeter cut polylines, travel moves, and bounding boxes, reporting exact per-token byte offsets on syntax errors.
- **Atomic Chunked Streamer (`core/src/sender.rs`):** Decomposes multi-coordinate strokes into atomic `PUx,y;` / `PDx,y;` commands packed into `<= 256`-byte packets ending strictly on `;` boundaries, with cooperative cancellation (`PU;` pen lift) and live progress callbacks.
- **60+ FPS Light-Paper Vector Canvas (`app/PlotCanvas.cpp`):** Renders on a `#F8FAFC` paper surface with adaptive `1-2-5 x 10^n` mm grid lines, dynamic millimeter rulers (`#E2E8F0`), dashed amber travel moves, and an offscreen HiDPI `QPixmap` cache with instant affine pan/zoom transforms.

## Building & Running (Windows x64 Native Tools Command Prompt)

```bat
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="C:/Qt/6.8.3/msvc2022_64"
cmake --build build
```

*(On Windows, CMake automatically runs `windeployqt.exe` after linking `plotview.exe`.)*

## Sample Files & Stress Generator

Generate the 52,500-segment stress file (`samples/big.plt`):

```bat
python samples/generate_big.py
```

Run any of the included test files:

- `build\plotview.exe samples\square.plt` — `100.0 x 100.0 mm` square (`1` cut path, `0` travel moves).
- `build\plotview.exe samples	wo-shapes.plt` — Two multi-pen shapes (`2` cut paths, `7` segments, `3` travel moves, `115.0 x 50.0 mm`).
- `build\plotview.exe samplesroken.plt` — Odd coordinate count syntax error with exact byte offset banner.
- `build\plotview.exe samplesroken_cmd.plt` — Unknown HPGL command (`ZZ`) error banner.
- `build\plotview.exe samplesig.plt` — 500 circles (`52,500` cut segments) for 60 FPS pan/zoom and chunked progress/cancel testing.
