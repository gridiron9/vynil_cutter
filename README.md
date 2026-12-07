# plotview

A desktop HPGL (`.plt`) viewer and chunked cutter-stream simulator built with a Rust core library (`plotview_core`) and a C++17 / Qt 6 frontend.

## Prerequisites

- **Rust toolchain** (1.75+ with `cargo`)
- **CMake** (3.20+) and **Ninja** (or Visual Studio / Make)
- **C++17 compiler** matching your Qt kit ABI (MSVC on Windows, GCC/Clang on Linux/macOS)
- **Qt 6** (`Core`, `Gui`, `Widgets`)
- **Python 3** (optional, only needed to regenerate `samples/big.plt`)

## Build

### Windows (x64 Native Tools Command Prompt for VS)

Make sure your Qt kit path (`CMAKE_PREFIX_PATH`) matches your installed Qt version and MSVC architecture:

```bat
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="C:/Qt/6.8.3/msvc2022_64"
cmake --build build
```

CMake automatically builds the Rust static library (`plotview_core.lib`), links the Qt executable (`build\plotview.exe`), and runs `windeployqt.exe` to copy the required Qt 6 runtime DLLs next to the binary.

### Linux / macOS

```bash
cmake -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build
```

*(On macOS with Homebrew Qt, pass `-DCMAKE_PREFIX_PATH="$(brew --prefix qt)"`.)*

## Run

Launch the GUI directly or pass an initial `.plt` file on the command line:

```bash
# Windows
build\plotview.exe samples\square.plt

# Linux / macOS
./build/plotview samples/square.plt
```

### Included Samples

- `samples/square.plt` — 100 × 100 mm square (`1` cut path, `0` travel moves).
- `samples/two-shapes.plt` — Two polygons connected by pen-up travel moves (`115 × 50 mm`).
- `samples/broken.plt` — Malformed HPGL with an odd coordinate count (triggers the inline syntax error banner with byte offset).
- `samples/broken_cmd.plt` — Unsupported HPGL mnemonic (`ZZ12;`) to test unknown-command error reporting.
- `samples/big.plt` — Stress-test file (`500` circles × `105` segments = `52,500` cut segments). You can regenerate it deterministically with:
  ```bash
  python samples/generate_big.py
  ```

### Controls

- **Open .plt:** Load any `.plt` file from disk.
- **Fit View / Mouse Wheel / Left-Drag:** Zoom toward cursor, pan across the sheet, or reset the view to fit the artwork.
- **Show Travel Moves:** Toggle dashed amber (`PU`) rapid-travel paths on or off.
- **Send / Export Stream...:** Stream normalized HPGL commands in strict `<= 256`-byte chunks to an output file (defaults to `<name>_out.plt`) with live progress and mid-stream **Cancel** support.

## Test

Run the Rust unit and FFI integration tests (covering HPGL parsing, byte-offset error reporting, atomic `PU`/`PD` normalization, 256-byte chunk alignment, cancellation, and C-ABI memory cleanup):

```bash
cargo test --manifest-path core/Cargo.toml
```