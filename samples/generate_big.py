#!/usr/bin/env python3
"""Generates samples/big.plt containing >50,000 pen-down cut segments."""

import math
import os


def generate_big_plt(output_path: str, cols: int = 25, rows: int = 20, sides: int = 105) -> int:
    # 25 * 20 = 500 circles * 105 segments each = 52,500 pen-down segments
    spacing_units = 440   # 11 mm pitch
    radius_units = 170    # 4.25 mm radius
    margin_units = 240    # 6 mm margin

    lines = ["IN;SP1;"]
    total_segments = 0

    for r in range(rows):
        cy = margin_units + r * spacing_units
        for c in range(cols):
            cx = margin_units + c * spacing_units
            sx = cx + radius_units
            sy = cy
            lines.append(f"PU{sx},{sy};")

            pts = []
            for s in range(1, sides + 1):
                theta = (2.0 * math.pi * s) / sides
                px = int(round(cx + radius_units * math.cos(theta)))
                py = int(round(cy + radius_units * math.sin(theta)))
                pts.append(f"{px},{py}")
                total_segments += 1

            lines.append("PD" + ",".join(pts) + ";")

    lines.append("PU0,0;")
    with open(output_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")

    return total_segments


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "big.plt")
    segs = generate_big_plt(out)
    print(f"Wrote {out} with {segs:,} pen-down segments.")
