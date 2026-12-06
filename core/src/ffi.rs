//! C-ABI Foreign Function Interface (FFI) bridge between Rust (`plotview_core`)
//! and the C++17 / Qt 6 frontend (`app/`).
//!
//! # Zero-Lambda / Plain-Function Design
//! Every helper and callback bridge in this module is written as a standard named `fn`
//! rather than an inline closure/lambda:
//! - [`convert_cut_paths`] and [`convert_travel_moves`] convert parsed geometry into
//!   contiguous `#[repr(C)]` vectors for Qt.
//! - [`forward_progress_to_c`] and [`poll_cancel_from_c`] are ordinary Rust functions
//!   passed directly into [`send_job`] to bridge chunk events back to C++.
//! - [`write_error_to_c_buffer`] writes null-terminated error strings into caller-owned
//!   C buffers.

use std::ffi::{c_char, c_void, CStr};
use std::fs::File;
use std::io::BufWriter;
use std::ptr;
use std::slice;
use std::time::Duration;

use crate::parser::{parse_hpgl, PlotJob, PointMm, PolylineMm, SegmentMm};
use crate::sender::{send_job, SendOutcome};

// ============================================================================
// 1. C-Compatible Data Structures (`#[repr(C)]`)
// ============================================================================

/// A 2D coordinate in millimeters (`mm`), binary-identical to `struct PlotPointMm` in C.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PlotPointMm {
    pub x: f64,
    pub y: f64,
}

impl From<PointMm> for PlotPointMm {
    fn from(pt: PointMm) -> Self {
        Self { x: pt.x, y: pt.y }
    }
}

/// A straight travel segment between two millimeter points, binary-identical to
/// `struct PlotSegmentMm` in C.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PlotSegmentMm {
    pub start: PlotPointMm,
    pub end: PlotPointMm,
}

impl From<SegmentMm> for PlotSegmentMm {
    fn from(seg: SegmentMm) -> Self {
        Self {
            start: PlotPointMm::from(seg.start),
            end: PlotPointMm::from(seg.end),
        }
    }
}

/// A non-owning, zero-copy view of a single blade-down cut polyline returned by
/// [`plotview_job_cut_path`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PlotPolylineView {
    /// 1-based HPGL pen number (`SP<n>`).
    pub pen: i32,
    /// Raw pointer to the first `PlotPointMm` in the polyline (or `null` if empty/invalid).
    pub points: *const PlotPointMm,
    /// Number of `PlotPointMm` elements accessible starting at `points`.
    pub point_count: usize,
}

/// Axis-aligned bounding box of all cut strokes in millimeters, returned by value
/// from [`plotview_job_bounding_box`].
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PlotBoundingBoxMm {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub width: f64,
    pub height: f64,
    pub has_cuts: bool,
}

/// Heap-allocated opaque handle owning both the internal Rust [`PlotJob`] (needed by
/// [`send_job`]) and pre-converted `#[repr(C)]` vectors (read zero-copy by Qt).
pub struct FfiPlotJob {
    /// Original parsed Rust job used when streaming HPGL commands in `sender.rs`.
    pub inner: PlotJob,
    /// Pre-converted cut strokes `(pen_id, contiguous C-layout points)` for `PlotCanvas`.
    pub cut_paths_c: Vec<(i32, Vec<PlotPointMm>)>,
    /// Pre-converted blade-up travel segments in contiguous C layout for `PlotCanvas`.
    pub travel_moves_c: Vec<PlotSegmentMm>,
}

/// Return value of [`plotview_parse`], passed back to C++ by value.
#[repr(C)]
pub struct PlotParseResult {
    pub job: *mut FfiPlotJob,
    pub error_offset: usize,
    pub error_message: [c_char; 256],
}

// ============================================================================
// 2. C Callback Function Pointer Types & Bridge Helpers
// ============================================================================

/// Optional C callback invoked **after each `<= 256`-byte chunk** is written during
/// [`plotview_send_to_file`].
pub type PlotProgressCallback = Option<unsafe extern "C" fn(usize, usize, *mut c_void)>;

/// Optional C callback polled **before each `<= 256`-byte chunk** during
/// [`plotview_send_to_file`] to check if the user requested cancellation.
pub type PlotCancelCheckCallback = Option<unsafe extern "C" fn(*mut c_void) -> bool>;

/// Context struct holding the C callback pointers and opaque `user_data` pointer
/// passed into [`send_job`] so [`forward_progress_to_c`] and [`poll_cancel_from_c`]
/// can be ordinary named Rust functions instead of closures.
struct FfiCallbackContext {
    on_progress: PlotProgressCallback,
    is_cancelled: PlotCancelCheckCallback,
    user_data: *mut c_void,
}

/// Normal Rust function passed to [`send_job`] as `on_progress`.
///
/// Called by `send_job` **after every `<= 256`-byte chunk** to forward `(sent, total)`
/// and `user_data` to the C++ progress callback (`MainWindow::onRustSendProgress`).
fn forward_progress_to_c(sent: usize, total: usize, ctx: &mut FfiCallbackContext) {
    if let Some(cb) = ctx.on_progress {
        unsafe { cb(sent, total, ctx.user_data) };
    }
}

/// Normal Rust function passed to [`send_job`] as `is_cancelled`.
///
/// Polled by `send_job` **before every `<= 256`-byte chunk** to query the C++
/// cancellation flag (`MainWindow::onRustSendCancelCheck`).
fn poll_cancel_from_c(ctx: &mut FfiCallbackContext) -> bool {
    match ctx.is_cancelled {
        Some(cb) => unsafe { cb(ctx.user_data) },
        None => false,
    }
}

/// Converts internal Rust cut polylines into contiguous `#[repr(C)]` point arrays.
fn convert_cut_paths(cut_paths: &[PolylineMm]) -> Vec<(i32, Vec<PlotPointMm>)> {
    let mut result = Vec::with_capacity(cut_paths.len());
    for poly in cut_paths {
        let mut c_points = Vec::with_capacity(poly.points.len());
        for &pt in &poly.points {
            c_points.push(PlotPointMm::from(pt));
        }
        result.push((poly.pen, c_points));
    }
    result
}

/// Converts internal Rust travel segments into a contiguous `#[repr(C)]` segment array.
fn convert_travel_moves(travel_moves: &[SegmentMm]) -> Vec<PlotSegmentMm> {
    let mut result = Vec::with_capacity(travel_moves.len());
    for &seg in travel_moves {
        result.push(PlotSegmentMm::from(seg));
    }
    result
}

// ============================================================================
// 3. Parsing & Lifecycle Functions (`plotview_parse`, `plotview_job_free`)
// ============================================================================

/// Parses a raw HPGL byte buffer provided by C++ and returns a [`PlotParseResult`].
///
/// # Safety
/// - If `len > 0`, `data` must point to at least `len` valid, readable bytes for the
///   duration of this call.
/// - If `result.job` is non-null on return, the caller must eventually pass it to
///   [`plotview_job_free`] exactly once to avoid leaking heap memory.
#[no_mangle]
pub unsafe extern "C" fn plotview_parse(data: *const u8, len: usize) -> PlotParseResult {
    let mut result = PlotParseResult {
        job: ptr::null_mut(),
        error_offset: 0,
        error_message: [0; 256],
    };

    // Build a borrowed `&[u8]` slice pointing directly at C++'s buffer without copying.
    // `len == 0` is checked first because C++ containers can return `nullptr` when empty,
    // whereas `slice::from_raw_parts` requires a non-null pointer even for `len == 0`.
    let input: &[u8] = if len == 0 {
        &[]
    } else if data.is_null() {
        write_c_error(&mut result.error_message, "null input buffer");
        return result;
    } else {
        unsafe { slice::from_raw_parts(data, len) }
    };

    match parse_hpgl(input) {
        Ok(job) => {
            let cut_paths_c = convert_cut_paths(&job.cut_paths);
            let travel_moves_c = convert_travel_moves(&job.travel_moves);

            // Allocate on the Rust heap (`Box::new`) and release ownership to C++ (`Box::into_raw`).
            let boxed = Box::new(FfiPlotJob {
                inner: job,
                cut_paths_c,
                travel_moves_c,
            });
            result.job = Box::into_raw(boxed);
        }
        Err(err) => {
            result.error_offset = err.offset;
            write_c_error(&mut result.error_message, &err.to_string());
        }
    }

    result
}

/// Frees an [`FfiPlotJob`] previously allocated by [`plotview_parse`].
/// Passing `null` (`nullptr`) is a safe no-op.
///
/// # Safety
/// `job` must be `null` or a live pointer returned by [`plotview_parse`] not yet freed.
#[no_mangle]
pub unsafe extern "C" fn plotview_job_free(job: *mut FfiPlotJob) {
    if !job.is_null() {
        unsafe {
            // Reclaim ownership via `Box::from_raw` and immediately run Rust destructors.
            drop(Box::from_raw(job));
        }
    }
}

// ============================================================================
// 4. Zero-Copy Geometry Getters
// ============================================================================

/// Returns the number of blade-down cut polylines in `job` (or `0` if `job` is `null`).
///
/// # Safety
/// `job` must be `null` or a valid, live pointer from [`plotview_parse`].
#[no_mangle]
pub unsafe extern "C" fn plotview_job_cut_path_count(job: *const FfiPlotJob) -> usize {
    if job.is_null() {
        return 0;
    }
    unsafe { (*job).cut_paths_c.len() }
}

/// Returns a zero-copy [`PlotPolylineView`] for the cut polyline at `index`.
///
/// # Safety
/// `job` must be `null` or a valid, live pointer from [`plotview_parse`].
#[no_mangle]
pub unsafe extern "C" fn plotview_job_cut_path(
    job: *const FfiPlotJob,
    index: usize,
) -> PlotPolylineView {
    if job.is_null() {
        return PlotPolylineView {
            pen: 0,
            points: ptr::null(),
            point_count: 0,
        };
    }

    let job_ref = unsafe { &*job };
    match job_ref.cut_paths_c.get(index) {
        Some((pen, pts)) => PlotPolylineView {
            pen: *pen,
            points: pts.as_ptr(),
            point_count: pts.len(),
        },
        None => PlotPolylineView {
            pen: 0,
            points: ptr::null(),
            point_count: 0,
        },
    }
}

/// Returns the number of blade-up travel segments in `job` (or `0` if `job` is `null`).
///
/// # Safety
/// `job` must be `null` or a valid, live pointer from [`plotview_parse`].
#[no_mangle]
pub unsafe extern "C" fn plotview_job_travel_count(job: *const FfiPlotJob) -> usize {
    if job.is_null() {
        return 0;
    }
    unsafe { (*job).travel_moves_c.len() }
}

/// Returns a direct pointer to the contiguous array of [`PlotSegmentMm`] travel moves.
///
/// # Safety
/// `job` must be `null` or a valid, live pointer from [`plotview_parse`].
#[no_mangle]
pub unsafe extern "C" fn plotview_job_travel_moves(
    job: *const FfiPlotJob,
) -> *const PlotSegmentMm {
    if job.is_null() {
        return ptr::null();
    }
    let job_ref = unsafe { &*job };
    if job_ref.travel_moves_c.is_empty() {
        ptr::null()
    } else {
        job_ref.travel_moves_c.as_ptr()
    }
}

/// Returns a copy of the job's axis-aligned [`PlotBoundingBoxMm`] in millimeters.
///
/// # Safety
/// `job` must be `null` or a valid, live pointer from [`plotview_parse`].
#[no_mangle]
pub unsafe extern "C" fn plotview_job_bounding_box(job: *const FfiPlotJob) -> PlotBoundingBoxMm {
    if job.is_null() {
        return PlotBoundingBoxMm::default();
    }
    let bb = unsafe { (*job).inner.bounding_box };
    PlotBoundingBoxMm {
        min_x: bb.min_x,
        min_y: bb.min_y,
        max_x: bb.max_x,
        max_y: bb.max_y,
        width: bb.width,
        height: bb.height,
        has_cuts: bb.has_cuts,
    }
}

// ============================================================================
// 5. Chunked Transmission Bridge (`plotview_send_to_file`)
// ============================================================================

/// Streams `job` to `output_path` in command-aligned `<= 256`-byte packets, invoking
/// C++ callbacks after each packet for progress updates and before each packet for
/// cooperative cancellation.
///
/// # Return Codes
/// - `0`: Completed all chunks successfully (`SendOutcome::Completed`).
/// - `1`: Cancelled mid-stream by `is_cancelled` (`SendOutcome::Cancelled`; `PU;` sent).
/// - `-1`: Error (details written into `error_buf`).
///
/// # Safety
/// - `job` must remain valid until this function returns.
/// - `output_path` must be a valid null-terminated C string.
/// - Callbacks and `user_data` must be safe to call from the worker thread.
#[no_mangle]
pub unsafe extern "C" fn plotview_send_to_file(
    job: *const FfiPlotJob,
    output_path: *const c_char,
    chunk_delay_ms: u32,
    on_progress: PlotProgressCallback,
    is_cancelled: PlotCancelCheckCallback,
    user_data: *mut c_void,
    error_buf: *mut c_char,
    error_buf_len: usize,
) -> i32 {
    if job.is_null() || output_path.is_null() {
        write_error_to_c_buffer(error_buf, error_buf_len, "null job or output_path");
        return -1;
    }

    let path_str = match unsafe { CStr::from_ptr(output_path) }.to_str() {
        Ok(s) => s,
        Err(_) => {
            write_error_to_c_buffer(error_buf, error_buf_len, "output_path is not valid UTF-8");
            return -1;
        }
    };

    let file = match File::create(path_str) {
        Ok(f) => f,
        Err(e) => {
            write_error_to_c_buffer(
                error_buf,
                error_buf_len,
                &format!("failed to open output file: {}", e),
            );
            return -1;
        }
    };
    let mut writer = BufWriter::new(file);

    let job_ref = unsafe { &(*job).inner };
    let delay = Duration::from_millis(chunk_delay_ms as u64);

    // Bundle the C callback pointers and `user_data` into `FfiCallbackContext` and pass
    // normal named functions (`forward_progress_to_c`, `poll_cancel_from_c`) into `send_job`.
    let mut callback_ctx = FfiCallbackContext {
        on_progress,
        is_cancelled,
        user_data,
    };

    let result = send_job(
        job_ref,
        &mut writer,
        delay,
        forward_progress_to_c,
        poll_cancel_from_c,
        &mut callback_ctx,
    );

    match result {
        Ok(SendOutcome::Completed) => 0,
        Ok(SendOutcome::Cancelled) => 1,
        Err(e) => {
            write_error_to_c_buffer(error_buf, error_buf_len, &format!("write failed: {}", e));
            -1
        }
    }
}

/// Helper function that validates a raw C `error_buf` pointer and writes a null-terminated
/// error message into it.
fn write_error_to_c_buffer(error_buf: *mut c_char, error_buf_len: usize, msg: &str) {
    if !error_buf.is_null() && error_buf_len > 0 {
        let slice = unsafe { slice::from_raw_parts_mut(error_buf, error_buf_len) };
        write_c_error(slice, msg);
    }
}

/// Copies up to `buf.len() - 1` bytes of `msg` into `buf` and always writes a trailing ` `.
fn write_c_error(buf: &mut [c_char], msg: &str) {
    if buf.is_empty() {
        return;
    }
    let bytes = msg.as_bytes();
    let copy_len = bytes.len().min(buf.len() - 1);
    for (dst, &src) in buf[..copy_len].iter_mut().zip(&bytes[..copy_len]) {
        *dst = src as c_char;
    }
    buf[copy_len] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn ffi_parse_getters_and_free_roundtrip() {
        let hpgl = b"IN;SP2;PU0,0;PD400,0,400,800;PU0,0;";
        let res = unsafe { plotview_parse(hpgl.as_ptr(), hpgl.len()) };
        assert!(!res.job.is_null());

        unsafe {
            assert_eq!(plotview_job_cut_path_count(res.job), 1);
            let poly = plotview_job_cut_path(res.job, 0);
            assert_eq!(poly.pen, 2);
            assert_eq!(poly.point_count, 3);
            assert!(!poly.points.is_null());

            let pts = slice::from_raw_parts(poly.points, poly.point_count);
            assert!((pts[1].x - 10.0).abs() < 1e-9);
            assert!((pts[2].y - 20.0).abs() < 1e-9);

            assert_eq!(plotview_job_travel_count(res.job), 1);
            assert!(!plotview_job_travel_moves(res.job).is_null());

            let bb = plotview_job_bounding_box(res.job);
            assert!(bb.has_cuts);
            assert!((bb.width - 10.0).abs() < 1e-9);
            assert!((bb.height - 20.0).abs() < 1e-9);

            plotview_job_free(res.job);
        }
    }

    #[test]
    fn ffi_send_to_file_invokes_callbacks() {
        let hpgl = b"IN;SP1;PU0,0;PD400,400;";
        let res = unsafe { plotview_parse(hpgl.as_ptr(), hpgl.len()) };
        assert!(!res.job.is_null());

        let out_path = std::env::temp_dir().join("plotview_ffi_test.plt");
        let c_path = CString::new(out_path.to_str().unwrap()).unwrap();

        extern "C" fn on_prog(sent: usize, total: usize, user_data: *mut c_void) {
            let calls = unsafe { &mut *(user_data as *mut usize) };
            *calls += 1;
            assert!(sent <= total);
        }

        let mut progress_calls: usize = 0;
        let mut err_buf = [0 as c_char; 128];

        let code = unsafe {
            plotview_send_to_file(
                res.job,
                c_path.as_ptr(),
                0,
                Some(on_prog),
                None,
                &mut progress_calls as *mut usize as *mut c_void,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };

        assert_eq!(code, 0);
        assert!(progress_calls >= 1);

        let _ = std::fs::remove_file(out_path);
        unsafe { plotview_job_free(res.job) };
    }
}
