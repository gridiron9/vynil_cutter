//! HPGL (Hewlett-Packard Graphics Language) parser.
//!
//! Converts raw ASCII HPGL byte streams into millimeter-space cut polylines,
//! blade-up travel moves, and an overall bounding box.
//!
//! # HPGL Coordinate Scale
//! Standard HPGL plotter units operate at **40 units per millimeter**
//! (`1 plotter unit = 0.025 mm`). All parsed coordinates are scaled into
//! millimeters immediately so the Qt canvas and bounding-box metrics work in
//! physical units.

use std::fmt;

/// Standard HPGL resolution: 40 plotter units = 1.0 millimeter.
pub const HPGL_UNITS_PER_MM: f64 = 40.0;

/// A 2D point in physical millimeters (`mm`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointMm {
    pub x: f64,
    pub y: f64,
}

/// A straight line segment between two millimeter points (used for blade-up travel moves).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentMm {
    pub start: PointMm,
    pub end: PointMm,
}

/// A continuous blade-down cut stroke associated with a specific plotter pen number.
#[derive(Debug, Clone, PartialEq)]
pub struct PolylineMm {
    /// 1-based HPGL pen index selected via `SP<n>;` (defaults to `1`).
    pub pen: i32,
    /// Ordered sequence of vertices traced while the blade is down (`PD`).
    pub points: Vec<PointMm>,
}

/// Axis-aligned bounding box covering all cut paths in a [`PlotJob`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoundingBoxMm {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub width: f64,
    pub height: f64,
    /// `true` if the job contains at least one cut vertex; `false` for empty/travel-only jobs.
    pub has_cuts: bool,
}

/// Complete parsed representation of an HPGL `.plt` file.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotJob {
    /// Continuous blade-down cut strokes (`PD`).
    pub cut_paths: Vec<PolylineMm>,
    /// Rapid blade-up positioning moves (`PU`) between cut strokes.
    pub travel_moves: Vec<SegmentMm>,
    /// Physical bounding box of all cut geometry.
    pub bounding_box: BoundingBoxMm,
}

/// Error returned when [`parse_hpgl`] encounters malformed commands or invalid coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Exact 0-based byte index in the input buffer where the offending command or token begins.
    pub offset: usize,
    /// Human-readable description of the syntax error.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HPGL parse error at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for ParseError {}

/// A parsed numeric parameter paired with its exact 0-based starting byte offset in the input.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ParsedNumber {
    value: f64,
    offset: usize,
}

/// Parses an HPGL byte slice into a [`PlotJob`].
///
/// # Supported Commands
/// - `IN`: Initialize plotter state (resets position to `(0, 0)`, pen up, pen 1).
/// - `SP<n>`: Select active pen number `n` (flushes any active cut polyline).
/// - `PU[x,y,...]`: Pen Up — lifts the blade and records rapid travel moves if coordinates follow.
/// - `PD[x,y,...]`: Pen Down — lowers the blade and appends vertices to the active cut polyline.
/// - `PA[x,y,...]`: Plot Absolute — moves in absolute coordinates using current pen up/down state.
/// - `PR[x,y,...]`: Plot Relative — moves by `(dx, dy)` offsets relative to the current position.
/// - `VS<v>` / `PG` / `WU` / `PW`: Velocity, page feed, and pen width commands.
pub fn parse_hpgl(input: &[u8]) -> Result<PlotJob, ParseError> {
    let mut cut_paths: Vec<PolylineMm> = Vec::new();
    let mut travel_moves: Vec<SegmentMm> = Vec::new();

    // Current plotter head state.
    let mut current_pos = PointMm { x: 0.0, y: 0.0 };
    let mut pen_down = false;
    let mut active_pen: i32 = 1;
    let mut active_polyline: Option<PolylineMm> = None;

    let mut idx = 0;
    let len = input.len();

    while idx < len {
        // Skip whitespace and command delimiters (`;` or control characters).
        while idx < len && (input[idx].is_ascii_whitespace() || input[idx] == b';') {
            idx += 1;
        }
        if idx >= len {
            break;
        }

        let cmd_offset = idx;

        // Every HPGL command begins with a 2-letter ASCII mnemonic (e.g., `PU`, `PD`, `SP`).
        if idx + 1 >= len || !input[idx].is_ascii_alphabetic() || !input[idx + 1].is_ascii_alphabetic()
        {
            return Err(ParseError {
                offset: cmd_offset,
                message: format!(
                    "expected 2-letter HPGL command, found '{}'",
                    input[idx] as char
                ),
            });
        }

        let cmd = [
            input[idx].to_ascii_uppercase(),
            input[idx + 1].to_ascii_uppercase(),
        ];
        idx += 2;

        // Collect the parameter slice up to the next `;` or next alphabetic command mnemonic.
        let param_start = idx;
        while idx < len && input[idx] != b';' && !input[idx].is_ascii_alphabetic() {
            idx += 1;
        }
        let param_bytes = &input[param_start..idx];

        // Consume trailing `;` delimiter if present.
        if idx < len && input[idx] == b';' {
            idx += 1;
        }

        match &cmd {
            b"IN" => {
                flush_polyline(&mut active_polyline, &mut cut_paths);
                current_pos = PointMm { x: 0.0, y: 0.0 };
                pen_down = false;
                active_pen = 1;
            }
            b"SP" => {
                flush_polyline(&mut active_polyline, &mut cut_paths);
                let nums = parse_number_list(param_bytes, param_start)?;
                if let Some(&pen_param) = nums.first() {
                    active_pen = pen_param.value.round() as i32;
                }
            }
            b"PU" => {
                flush_polyline(&mut active_polyline, &mut cut_paths);
                pen_down = false;
                let nums = parse_number_list(param_bytes, param_start)?;
                apply_coordinate_pairs(
                    &nums,
                    param_start,
                    false, // absolute coordinates
                    false, // pen is up -> record travel moves
                    active_pen,
                    &mut current_pos,
                    &mut active_polyline,
                    &mut travel_moves,
                )?;
            }
            b"PD" => {
                pen_down = true;
                if active_polyline.is_none() {
                    active_polyline = Some(PolylineMm {
                        pen: active_pen,
                        points: vec![current_pos],
                    });
                }
                let nums = parse_number_list(param_bytes, param_start)?;
                apply_coordinate_pairs(
                    &nums,
                    param_start,
                    false, // absolute coordinates
                    true,  // pen is down -> append to cut polyline
                    active_pen,
                    &mut current_pos,
                    &mut active_polyline,
                    &mut travel_moves,
                )?;
            }
            b"PA" => {
                if pen_down && active_polyline.is_none() {
                    active_polyline = Some(PolylineMm {
                        pen: active_pen,
                        points: vec![current_pos],
                    });
                }
                let nums = parse_number_list(param_bytes, param_start)?;
                apply_coordinate_pairs(
                    &nums,
                    param_start,
                    false, // absolute coordinates
                    pen_down,
                    active_pen,
                    &mut current_pos,
                    &mut active_polyline,
                    &mut travel_moves,
                )?;
            }
            b"PR" => {
                if pen_down && active_polyline.is_none() {
                    active_polyline = Some(PolylineMm {
                        pen: active_pen,
                        points: vec![current_pos],
                    });
                }
                let nums = parse_number_list(param_bytes, param_start)?;
                apply_coordinate_pairs(
                    &nums,
                    param_start,
                    true, // relative delta coordinates
                    pen_down,
                    active_pen,
                    &mut current_pos,
                    &mut active_polyline,
                    &mut travel_moves,
                )?;
            }
            b"VS" | b"PG" | b"WU" | b"PW" => {
                let _ = parse_number_list(param_bytes, param_start)?;
            }
            _ => {
                return Err(ParseError {
                    offset: cmd_offset,
                    message: format!(
                        "unsupported HPGL command '{}{}'",
                        cmd[0] as char, cmd[1] as char
                    ),
                });
            }
        }
    }

    // Flush any remaining active cut stroke at EOF.
    flush_polyline(&mut active_polyline, &mut cut_paths);

    let bounding_box = compute_bounding_box(&cut_paths);

    Ok(PlotJob {
        cut_paths,
        travel_moves,
        bounding_box,
    })
}

/// Finalizes the currently open polyline if it contains at least two points (a non-zero stroke).
fn flush_polyline(active: &mut Option<PolylineMm>, cut_paths: &mut Vec<PolylineMm>) {
    if let Some(poly) = active.take() {
        if poly.points.len() >= 2 {
            cut_paths.push(poly);
        }
    }
}

/// Returns `true` if `b` separates numeric parameters in an HPGL argument list.
fn is_hpgl_separator_byte(b: u8) -> bool {
    b == b',' || b.is_ascii_whitespace()
}

/// Parses comma- or whitespace-separated numeric parameters into [`ParsedNumber`] entries,
/// recording each token's exact 0-based byte offset in the input stream.
fn parse_number_list(bytes: &[u8], base_offset: usize) -> Result<Vec<ParsedNumber>, ParseError> {
    let mut values = Vec::new();
    let mut i = 0;
    let len = bytes.len();

    while i < len {
        while i < len && is_hpgl_separator_byte(bytes[i]) {
            i += 1;
        }
        if i >= len {
            break;
        }

        let token_start = i;
        while i < len && !is_hpgl_separator_byte(bytes[i]) {
            i += 1;
        }
        let token_bytes = &bytes[token_start..i];
        let token_offset = base_offset + token_start;

        let token_str = match std::str::from_utf8(token_bytes) {
            Ok(s) => s,
            Err(_) => {
                return Err(ParseError {
                    offset: token_offset,
                    message: "non-UTF-8 characters in HPGL parameter list".to_string(),
                });
            }
        };

        let val = match token_str.parse::<f64>() {
            Ok(v) => v,
            Err(_) => {
                return Err(ParseError {
                    offset: token_offset,
                    message: format!("invalid numeric parameter '{}'", token_str),
                });
            }
        };

        values.push(ParsedNumber {
            value: val,
            offset: token_offset,
        });
    }

    Ok(values)
}

/// Steps through `(x, y)` coordinate pairs, converting plotter units to millimeters
/// and recording either cut vertices or travel segments.
#[allow(clippy::too_many_arguments)]
fn apply_coordinate_pairs(
    nums: &[ParsedNumber],
    base_offset: usize,
    relative: bool,
    pen_down: bool,
    active_pen: i32,
    current_pos: &mut PointMm,
    active_polyline: &mut Option<PolylineMm>,
    travel_moves: &mut Vec<SegmentMm>,
) -> Result<(), ParseError> {
    if nums.len() % 2 != 0 {
        let dangling_offset = nums.last().map_or(base_offset, |n| n.offset);
        return Err(ParseError {
            offset: dangling_offset,
            message: format!(
                "odd number of coordinate values ({}): expected X,Y pairs",
                nums.len()
            ),
        });
    }

    for pair in nums.chunks_exact(2) {
        let raw_x_mm = pair[0].value / HPGL_UNITS_PER_MM;
        let raw_y_mm = pair[1].value / HPGL_UNITS_PER_MM;

        let next_pos = if relative {
            PointMm {
                x: current_pos.x + raw_x_mm,
                y: current_pos.y + raw_y_mm,
            }
        } else {
            PointMm {
                x: raw_x_mm,
                y: raw_y_mm,
            }
        };

        if pen_down {
            if active_polyline.is_none() {
                *active_polyline = Some(PolylineMm {
                    pen: active_pen,
                    points: vec![*current_pos],
                });
            }
            if let Some(poly) = active_polyline.as_mut() {
                poly.points.push(next_pos);
            }
        } else if next_pos != *current_pos {
            travel_moves.push(SegmentMm {
                start: *current_pos,
                end: next_pos,
            });
        }

        *current_pos = next_pos;
    }

    Ok(())
}

/// Computes the axis-aligned bounding box across all cut paths.
fn compute_bounding_box(cut_paths: &[PolylineMm]) -> BoundingBoxMm {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut has_cuts = false;

    for poly in cut_paths {
        for pt in &poly.points {
            has_cuts = true;
            if pt.x < min_x {
                min_x = pt.x;
            }
            if pt.y < min_y {
                min_y = pt.y;
            }
            if pt.x > max_x {
                max_x = pt.x;
            }
            if pt.y > max_y {
                max_y = pt.y;
            }
        }
    }

    if !has_cuts {
        return BoundingBoxMm::default();
    }

    BoundingBoxMm {
        min_x,
        min_y,
        max_x,
        max_y,
        width: max_x - min_x,
        height: max_y - min_y,
        has_cuts: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_square_and_bounding_box() {
        let hpgl = b"IN;SP1;PU0,0;PD4000,0,4000,4000,0,4000,0,0;PU;";
        let job = parse_hpgl(hpgl).expect("valid HPGL should parse");

        assert_eq!(job.cut_paths.len(), 1);
        assert_eq!(job.cut_paths[0].pen, 1);
        assert_eq!(job.cut_paths[0].points.len(), 5);
        assert_eq!(job.travel_moves.len(), 0);
        assert!(job.bounding_box.has_cuts);
        assert!((job.bounding_box.width - 100.0).abs() < 1e-9);
        assert!((job.bounding_box.height - 100.0).abs() < 1e-9);
    }

    #[test]
    fn reports_exact_error_offset_on_bad_command() {
        let hpgl = b"IN;SP1;PD0,0;ZZ12;";
        let err = parse_hpgl(hpgl).expect_err("ZZ should fail");
        assert_eq!(err.offset, 13);
    }

    #[test]
    fn reports_exact_error_offset_on_dangling_odd_coordinate() {
        let hpgl = b"IN;SP1;PU0,0;PD4000,0,4000;ZZ12;";
        let err = parse_hpgl(hpgl).expect_err("odd coordinate count should fail");
        // Byte 22 is the start of the dangling 3rd coordinate `4000`.
        assert_eq!(err.offset, 22);
    }
}
