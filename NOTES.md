# Architecture & Implementation Notes

## 1. Zero-Copy FFI Ownership & Lifetime
- `plotview_parse(data, len)` borrows C++'s `QByteArray` buffer without copying, parses the HPGL stream into `FfiPlotJob` on the Rust heap (`Box::into_raw`), and returns an opaque `FfiPlotJob*`.
- `MainWindow` stores the handle in a `std::unique_ptr<FfiPlotJob, decltype(&plotview_job_free)>` so `plotview_job_free` is guaranteed to run on reload or window teardown after any active worker thread has joined.
- `PlotCanvas` reads contiguous `PlotPointMm` and `PlotSegmentMm` slices directly from Rust's heap vectors via `plotview_job_cut_path` and `plotview_job_travel_moves`.

## 2. Atomic Command Normalization & `<= 256`-Byte Packet Alignment
- `serialize_commands` decomposes long multi-point `PDx1,y1,x2,y2,...;` commands into individual single-coordinate `PUx,y;` and `PDx,y;` commands.
- `pack_command_chunks` packs complete commands up to `256` bytes per packet so every write ends cleanly on `;` and never overflows a 256-byte cutter FIFO.

## 3. 60+ FPS Pan & Zoom Pipeline
- `PlotCanvas` rasterizes the `#F8FAFC` paper grid, travel lines, and cut polylines into an offscreen HiDPI `QPixmap`.
- During active wheel zooming and left-button drag panning, `paintEvent` applies an affine transform (`ratio`, `dx`, `dy`) to the cached pixmap in `< 1 ms` while keeping the `26 px` millimeter rulers crisp at 1:1 screen scale.
- Once the mouse button is released or `110 ms` elapses after wheel scrolling stops, `rebuildCache()` re-rasterizes the vector geometry at the new zoom level.
