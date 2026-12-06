#ifndef PLOTVIEW_FFI_H
#define PLOTVIEW_FFI_H

/**
 * @file plotview_ffi.h
 * @brief C-ABI header exposing Rust's `plotview_core` library to C++17 / Qt 6.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque handle to a heap-allocated Rust `FfiPlotJob`. */
typedef struct FfiPlotJob FfiPlotJob;

/** 2D point in physical millimeters (`mm`). */
typedef struct PlotPointMm {
    double x;
    double y;
} PlotPointMm;

/** Straight line segment in millimeters (used for blade-up travel jumps). */
typedef struct PlotSegmentMm {
    PlotPointMm start;
    PlotPointMm end;
} PlotSegmentMm;

/** Non-owning, zero-copy view of a single blade-down cut polyline. */
typedef struct PlotPolylineView {
    int32_t pen;
    const PlotPointMm* points;
    size_t point_count;
} PlotPolylineView;

/** Axis-aligned bounding box of all cut geometry in millimeters. */
typedef struct PlotBoundingBoxMm {
    double min_x;
    double min_y;
    double max_x;
    double max_y;
    double width;
    double height;
    bool has_cuts;
} PlotBoundingBoxMm;

/** Result returned by value from `plotview_parse()`. */
typedef struct PlotParseResult {
    FfiPlotJob* job;
    size_t error_offset;
    char error_message[256];
} PlotParseResult;

/** Invoked after each <= 256-byte command-aligned chunk during `plotview_send_to_file()`. */
typedef void (*PlotProgressCallback)(size_t bytes_sent, size_t total_bytes, void* user_data);

/** Polled before each chunk; return `true` to abort transmission. */
typedef bool (*PlotCancelCheckCallback)(void* user_data);

/** Parses `len` bytes of raw HPGL data into a heap-allocated `FfiPlotJob`. */
PlotParseResult plotview_parse(const uint8_t* data, size_t len);

/** Frees an `FfiPlotJob` allocated by `plotview_parse()`. Safe to call with `NULL`. */
void plotview_job_free(FfiPlotJob* job);

/** Returns the number of blade-down cut polylines in `job`. */
size_t plotview_job_cut_path_count(const FfiPlotJob* job);

/** Returns a zero-copy view of cut polyline `index`. */
PlotPolylineView plotview_job_cut_path(const FfiPlotJob* job, size_t index);

/** Returns the number of blade-up travel moves in `job`. */
size_t plotview_job_travel_count(const FfiPlotJob* job);

/** Returns a direct pointer to the contiguous array of travel segments. */
const PlotSegmentMm* plotview_job_travel_moves(const FfiPlotJob* job);

/** Returns the bounding box of all cut strokes in `job`. */
PlotBoundingBoxMm plotview_job_bounding_box(const FfiPlotJob* job);

/**
 * Streams `job` to `output_path` in <= 256-byte command-aligned chunks.
 * @return `0` on completion, `1` if cancelled, `-1` on error (details in `error_buf`).
 */
int32_t plotview_send_to_file(
    const FfiPlotJob* job,
    const char* output_path,
    uint32_t chunk_delay_ms,
    PlotProgressCallback on_progress,
    PlotCancelCheckCallback is_cancelled,
    void* user_data,
    char* error_buf,
    size_t error_buf_len
);

#ifdef __cplusplus
}
#endif

#endif // PLOTVIEW_FFI_H
