#!/usr/bin/env python3
"""Deterministic generator for `samples/big.plt` (500 circles x 105 segments = 52,500 cut segments)."""

import math
from pathlib import Path


def generate_big_plt(output_path: Path, cols: int = 25, rows: int = 20, segments_per_circle: int = 105) -> None:
    # 40 HPGL units = 1 mm -> radius 4.0 mm (160 units), spacing 10.0 mm (400 units)
    radius_units = 160.0
    step_units = 400.0
    lines = ["IN;", "SP1;"]

    for r in range(rows):
        cy = (r + 1) * step_units
        for c in range(cols):
            cx = (c + 1) * step_units
            pts = []
            for k in range(segments_per_circle + 1):
                theta = (2.0 * math.pi * k) / segments_per_circle
                x = int(round(cx + radius_units * math.cos(theta)))
                y = int(round(cy + radius_units * math.sin(theta)))
                pts.append((x, y))

            start_x, start_y = pts[0]
            lines.append(f"PU{start_x},{start_y};")
            coords = ",".join(f"{x},{y}" for x, y in pts[1:])
            lines.append(f"PD{coords};")

    lines.append("PU0,0;")
    output_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    out = Path(__file__).resolve().parent / "big.plt"
    generate_big_plt(out)
    print(f"Generated {out} ({out.stat().st_size} bytes)")
