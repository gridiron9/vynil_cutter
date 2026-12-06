# plotview (Light-Paper Grid & Rulers UI + Plain-Function Edition)

Cross-platform vinyl-cutter HPGL previewer and chunked stream simulator combining a **Rust core library** (`core/`) with a **Qt 6 / C++17 desktop frontend** (`app/`) over a zero-copy C-ABI FFI bridge (`core/src/ffi.rs` + `core/include/plotview_ffi.h`).

## Included Features & Fixes

- **Light Paper Canvas (`#F8FAFC`) with Adaptive `1-2-5 x 10^n` mm Grid & Rulers (`#E2E8F0`):**
  - Clean blueprint-style paper previewer with top/left millimeter rulers, origin axes, dashed amber travel lines (`#D97706`), live cursor `(X, Y) mm` readout, and offscreen HiDPI `QPixmap` caching for 60+ FPS performance on 50,000+ segment files.
- **Always-Visible Progress Bar & Inline Error Banner (`app/MainWindow.cpp`):**
  - Styled dark-slate bottom bar with an always-visible `QProgressBar` showing live byte/percentage streaming progress, plus a dismissible inline error banner for malformed HPGL files.
- **Zero Lambdas / Plain Named Functions:**
  - Every callback, worker thread entry point, and slot across Rust (`ffi.rs`, `sender.rs`, `parser.rs`) and C++ (`MainWindow.cpp`) uses plain named functions.
- **Atomic `PUx,y;` / `PDx,y;` Normalization & `<= 256`-Byte Command-Aligned Packets (`core/src/sender.rs`).**
- **Windows `synchronization` Linker Library (`CMakeLists.txt`).**

## Building & Running (Windows x64 Native Tools Command Prompt)

```bat
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="C:/Qt/6.8.3/msvc2022_64"
cmake --build build
C:\Qt.8.3\msvc2022_64in\windeployqt.exe build\plotview.exe
build\plotview.exe samples\sample_star.plt
```
