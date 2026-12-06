//! Atomic HPGL job serializer and command-aligned chunked transmission engine.
//!
//! # Why Atomic Single-Point Normalization & Command-Boundary Chunking Matter
//! Complex `.plt` files (such as `big.plt`) often pack hundreds of coordinates into a
//! single multi-point command (`PDx1,y1,x2,y2,...,x500,y500;`) that spans several kilobytes.
//! If a serial chunker packs or splits those long commands naively:
//! - A single command can exceed the 256-byte hardware buffer limit of USB-serial vinyl
//!   cutters, overflowing the cutter FIFO.
//! - Arbitrary byte slicing can split a coordinate mid-number across packets.
//!
//! [`serialize_commands`] and [`send_job`] solve both issues:
//! 1. **Atomic Normalization:** Multi-coordinate strokes are decomposed into individual
//!    single-coordinate HPGL commands (`PUx,y;` and `PDx,y;`), so every command is
//!    self-contained (~10–24 bytes) and ends with `;`.
//! 2. **Strict `<= 256`-Byte Command-Aligned Packets:** [`send_job`] packs as many complete
//!    atomic commands as fit within [`SEND_CHUNK_SIZE`] (`256` bytes) per packet—guaranteeing
//!    that **every packet is `<= 256` bytes AND ends cleanly on a `;` command boundary**.
//!
//! # Plain Function Pointers (No Closures/Lambdas)
//! Instead of generic closure types (`FnMut`), [`send_job`] accepts ordinary Rust function
//! pointers ([`ProgressFn`] and [`CancelCheckFn`]) along with a mutable context reference
//! (`&mut Ctx`), making the call chain explicit and easy to follow across files.

use std::io::{self, Write};
use std::thread;
use std::time::Duration;

use crate::parser::{PlotJob, HPGL_UNITS_PER_MM};

/// Maximum transmission packet size (in bytes) per write iteration.
pub const SEND_CHUNK_SIZE: usize = 256;

/// Plain function pointer type invoked **after each `<= 256`-byte chunk** is written.
///
/// Arguments: `(bytes_sent, total_bytes, context)`.
pub type ProgressFn<Ctx> = fn(usize, usize, &mut Ctx);

/// Plain function pointer type polled **before each `<= 256`-byte chunk** to check
/// whether the caller requested cancellation.
///
/// Argument: `(context)` -> returns `true` to abort transmission, `false` to continue.
pub type CancelCheckFn<Ctx> = fn(&mut Ctx) -> bool;

/// Final outcome returned once [`send_job`] finishes streaming or aborts early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    /// All chunks were written and flushed to the output stream.
    Completed,
    /// Transmission was aborted mid-stream because `is_cancelled(ctx)` returned `true`.
    /// A safety `PU;` (Pen Up) command was written before returning.
    Cancelled,
}

/// Decomposes a parsed [`PlotJob`] into a sequence of atomic, semicolon-terminated
/// single-coordinate HPGL commands (`IN;`, `SP<n>;`, `PUx,y;`, `PDx,y;`, `PU0,0;`).
pub fn serialize_commands(job: &PlotJob) -> Vec<String> {
    let mut commands = vec!["IN;".to_string()];
    let mut current_pen: Option<i32> = None;

    for poly in &job.cut_paths {
        if poly.points.is_empty() {
            continue;
        }

        // Emit pen selection command only when switching pens.
        if current_pen != Some(poly.pen) {
            commands.push(format!("SP{};", poly.pen));
            current_pen = Some(poly.pen);
        }

        // Rapid blade-up move to the first vertex of the polyline.
        let start = poly.points[0];
        commands.push(format!(
            "PU{},{};",
            (start.x * HPGL_UNITS_PER_MM).round() as i64,
            (start.y * HPGL_UNITS_PER_MM).round() as i64,
        ));

        // Emit each subsequent cut vertex as its own atomic `PDx,y;` command
        // rather than packing hundreds of coordinates into one huge `PD...;` string.
        for pt in poly.points.iter().skip(1) {
            commands.push(format!(
                "PD{},{};",
                (pt.x * HPGL_UNITS_PER_MM).round() as i64,
                (pt.y * HPGL_UNITS_PER_MM).round() as i64,
            ));
        }
    }

    // Lift blade and park carriage at origin upon completion.
    commands.push("PU0,0;".to_string());
    commands
}

/// Serializes a [`PlotJob`] into a contiguous byte buffer of atomic HPGL commands.
pub fn serialize_job(job: &PlotJob) -> Vec<u8> {
    serialize_commands(job).concat().into_bytes()
}

/// Packs atomic HPGL commands into packets where each packet is strictly
/// `<= max_chunk_bytes` (256 bytes) and ends on a complete `;` command boundary.
fn pack_command_chunks(commands: &[String], max_chunk_bytes: usize) -> Vec<Vec<u8>> {
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut current_chunk: Vec<u8> = Vec::with_capacity(max_chunk_bytes);

    for cmd in commands {
        let cmd_bytes = cmd.as_bytes();

        // If appending this atomic command would exceed the 256-byte packet ceiling,
        // flush the current packet first so every chunk stays <= 256 bytes and ends on `;`.
        if !current_chunk.is_empty() && current_chunk.len() + cmd_bytes.len() > max_chunk_bytes {
            chunks.push(std::mem::take(&mut current_chunk));
            current_chunk.reserve(max_chunk_bytes);
        }

        if cmd_bytes.len() <= max_chunk_bytes {
            current_chunk.extend_from_slice(cmd_bytes);
        } else {
            for slice in cmd_bytes.chunks(max_chunk_bytes) {
                chunks.push(slice.to_vec());
            }
        }
    }

    if !current_chunk.is_empty() {
        chunks.push(current_chunk);
    }

    chunks
}

/// Streams a [`PlotJob`] to `writer` in command-aligned packets (`<= 256` bytes each)
/// with inter-chunk pacing, progress updates, and cooperative cancellation.
///
/// # Arguments
/// - `job`: Borrowed [`PlotJob`] containing the geometry to serialize and send.
/// - `writer`: Any destination implementing [`std::io::Write`] (e.g., `BufWriter<File>`,
///   serial device node, or an in-memory `Vec<u8>` in unit tests).
/// - `chunk_delay`: Sleep duration inserted between chunks to pace serial throughput.
/// - `on_progress`: Normal function pointer called **after every chunk** with
///   `(bytes_sent, total_bytes, ctx)`.
/// - `is_cancelled`: Normal function pointer polled **before every chunk** with `ctx`;
///   returning `true` lifts the blade (`PU;`) and stops transmission immediately.
/// - `ctx`: Mutable state object forwarded to `on_progress` and `is_cancelled`.
pub fn send_job<W: Write, Ctx>(
    job: &PlotJob,
    writer: &mut W,
    chunk_delay: Duration,
    on_progress: ProgressFn<Ctx>,
    is_cancelled: CancelCheckFn<Ctx>,
    ctx: &mut Ctx,
) -> io::Result<SendOutcome> {
    // Normalize into atomic `PUx,y;` / `PDx,y;` commands and pack into <=256-byte chunks
    // aligned strictly on `;` command boundaries.
    let commands = serialize_commands(job);
    let chunks = pack_command_chunks(&commands, SEND_CHUNK_SIZE);
    let mut total: usize = 0;
    for chunk in &chunks {
        total += chunk.len();
    }
    let mut sent = 0;

    // Iterate over every <=256-byte packet. On every iteration:
    //   1. Poll `is_cancelled(ctx)` before writing.
    //   2. Write and flush the packet.
    //   3. Report cumulative progress via `on_progress(sent, total, ctx)`.
    //   4. Sleep `chunk_delay` (if non-zero and more packets remain).
    for chunk in &chunks {
        if is_cancelled(ctx) {
            writer.write_all(b"PU;")?;
            writer.flush()?;
            return Ok(SendOutcome::Cancelled);
        }

        writer.write_all(chunk)?;
        writer.flush()?;
        sent += chunk.len();

        on_progress(sent, total, ctx);

        if !chunk_delay.is_zero() && sent < total {
            thread::sleep(chunk_delay);
        }
    }

    Ok(SendOutcome::Completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_hpgl;

    struct TestSendContext {
        updates: Vec<(usize, usize)>,
        cancel_after_chunks: Option<usize>,
    }

    fn record_test_progress(sent: usize, total: usize, ctx: &mut TestSendContext) {
        ctx.updates.push((sent, total));
    }

    fn check_test_cancel(ctx: &mut TestSendContext) -> bool {
        match ctx.cancel_after_chunks {
            Some(limit) => ctx.updates.len() >= limit,
            None => false,
        }
    }

    #[test]
    fn normalizes_multi_coordinate_pd_into_atomic_commands_and_bounded_chunks() {
        let mut hpgl = String::from("IN;SP1;PU0,0;PD");
        for i in 1..=150 {
            if i > 1 {
                hpgl.push(',');
            }
            hpgl.push_str(&format!("{},{}", i * 40, i * 40));
        }
        hpgl.push(';');

        let job = parse_hpgl(hpgl.as_bytes()).unwrap();
        let commands = serialize_commands(&job);

        for cmd in &commands {
            assert!(cmd.ends_with(';'));
            assert!(cmd.len() <= SEND_CHUNK_SIZE);
        }

        let chunks = pack_command_chunks(&commands, SEND_CHUNK_SIZE);
        assert!(chunks.len() > 4);
        for chunk in &chunks {
            assert!(chunk.len() <= SEND_CHUNK_SIZE, "chunk exceeded 256 bytes");
            assert_eq!(chunk.last(), Some(&b';'), "chunk did not end on ';' boundary");
        }
    }

    #[test]
    fn sends_chunks_and_reports_progress() {
        let mut hpgl = String::from("IN;SP1;PU0,0;PD");
        for i in 1..=100 {
            if i > 1 {
                hpgl.push(',');
            }
            hpgl.push_str(&format!("{},{}", i * 40, i * 40));
        }
        hpgl.push(';');

        let job = parse_hpgl(hpgl.as_bytes()).unwrap();
        let mut output = Vec::new();
        let mut ctx = TestSendContext {
            updates: Vec::new(),
            cancel_after_chunks: None,
        };

        let outcome = send_job(
            &job,
            &mut output,
            Duration::ZERO,
            record_test_progress,
            check_test_cancel,
            &mut ctx,
        )
        .unwrap();

        assert_eq!(outcome, SendOutcome::Completed);
        assert!(ctx.updates.len() > 1, "expected multiple <=256-byte chunks");
        assert_eq!(ctx.updates.last().unwrap().0, ctx.updates.last().unwrap().1);
        assert_eq!(output.len(), ctx.updates.last().unwrap().1);
    }

    #[test]
    fn cancels_mid_stream_and_lifts_pen() {
        let mut hpgl = String::from("IN;SP1;PU0,0;PD");
        for i in 1..=100 {
            if i > 1 {
                hpgl.push(',');
            }
            hpgl.push_str(&format!("{},{}", i * 40, i * 40));
        }
        hpgl.push(';');

        let job = parse_hpgl(hpgl.as_bytes()).unwrap();
        let mut output = Vec::new();
        let mut ctx = TestSendContext {
            updates: Vec::new(),
            cancel_after_chunks: Some(2),
        };

        let outcome = send_job(
            &job,
            &mut output,
            Duration::ZERO,
            record_test_progress,
            check_test_cancel,
            &mut ctx,
        )
        .unwrap();

        assert_eq!(outcome, SendOutcome::Cancelled);
        assert_eq!(ctx.updates.len(), 2);
        assert!(output.ends_with(b"PU;"));
    }
}
