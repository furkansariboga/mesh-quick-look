#!/usr/bin/env python3
"""Writes AppIcon.svg, and AppIcon-small.svg for the images of 16 and 32 pixels.

scripts/make-icon.sh runs this and makes the other icon files from them.
"""
import math
from pathlib import Path


def polygon(points):
    return "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in points) + "Z"


def tile():
    """A superellipse with exponent 5."""
    def axis(value):
        return 512 + 412 * math.copysign(abs(value) ** 0.4, value)
    angles = [2 * math.pi * i / 200 for i in range(200)]
    return polygon([(axis(math.cos(t)), axis(math.sin(t))) for t in angles])


def rounded(points, radius):
    """A convex polygon, clockwise on the screen, with round corners."""
    path = ""
    for i, (x, y) in enumerate(points):
        ends = []
        for other in (points[i - 1], points[(i + 1) % len(points)]):
            length = math.dist((x, y), other)
            ends.append(((other[0] - x) / length, (other[1] - y) / length))
        (ax, ay), (bx, by) = ends
        cut = radius / math.tan(math.acos(ax * bx + ay * by) / 2)
        path += (f"{'L' if path else 'M'}{x + ax * cut:.2f},{y + ay * cut:.2f}"
                 f"A{radius},{radius} 0 0 1 {x + bx * cut:.2f},{y + by * cut:.2f}")
    return path + "Z"


# The color scale of the app, from low to high; see core/src/model.rs.
SCALE = [(44, 52, 150), (46, 104, 214), (40, 166, 222), (58, 198, 164), (128, 212, 92),
         (222, 218, 60), (250, 172, 44), (236, 100, 36), (184, 28, 36)]


def color(value, light):
    x = min(max(value, 0), 1) * (len(SCALE) - 1)
    i = min(int(x), len(SCALE) - 2)
    return "#" + "".join(f"{round((a + (b - a) * (x - i)) * light):02x}" for a, b in zip(SCALE[i], SCALE[i + 1]))


def icon(floor_shadow, radius, cells, line, corner):
    """A cube with a mesh. Its color is the distance from the hot front corner."""
    middle = (512, 520)
    faces, lines = [], []
    n = cells
    # Directions from the middle to the ends of the three edges there.
    spokes = [(0, radius), (-radius * math.cos(math.radians(30)), -radius / 2), (radius * math.cos(math.radians(30)), -radius / 2)]
    ways = [(0, 2, .86), (0, 1, .94), (1, 2, 1.0)]

    def spot(a, b, u, v):
        return tuple(middle[i] + spokes[a][i] * u + spokes[b][i] * v for i in (0, 1))
    for a, b, light in ways:
        fine = 4 if n > 2 else 2
        m = n * fine
        for i in range(m):
            for j in range(m):
                u, v = (i + .5) / m, (j + .5) / m
                value = 1.0 - math.hypot(u, v) / 1.25
                shape = polygon([spot(a, b, x / m, y / m) for x, y in ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1))])
                paint = color(value, light)
                faces.append(f'<path d="{shape}" fill="{paint}" stroke="{paint}"/>')
        for i in range(n + 1):
            for start, end in ((spot(a, b, i / n, 0), spot(a, b, i / n, 1)), (spot(a, b, 0, i / n), spot(a, b, 1, i / n))):
                lines.append("M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in (start, end)))
    half, side = radius / 2, radius * math.cos(math.radians(30))
    x, y = middle
    outline = [(x, y - radius), (x + side, y - half), (x + side, y + half), (x, y + radius), (x - side, y + half), (x - side, y - half)]
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">',
        "<defs>",
        f'<path id="tile" d="{tile()}"/>',
        '<clipPath id="in-tile"><use href="#tile"/></clipPath>',
        f'<clipPath id="in-cube"><path d="{rounded(outline, corner)}"/></clipPath>',
        '<linearGradient id="back" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#56617f"/><stop offset="1" stop-color="#1b2138"/></linearGradient>',
        '<linearGradient id="shine" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient>',
        '<filter id="blur-12" x="-20%" y="-20%" width="140%" height="140%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="12"/></filter>',
        '<filter id="blur-16" x="-50%" y="-150%" width="200%" height="400%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="16"/></filter>',
        "</defs>",
        '<use href="#tile" y="12" fill="#000" fill-opacity=".28" filter="url(#blur-12)"/>',
        '<use href="#tile" fill="url(#back)"/>',
        '<g clip-path="url(#in-tile)">',
    ]
    if floor_shadow:
        parts.append('<ellipse cx="512" cy="826" rx="230" ry="36" fill="#05070f" fill-opacity=".5" filter="url(#blur-16)"/>')
    parts += ['<g clip-path="url(#in-cube)">', *faces,
              f'<path d="{"".join(lines)}" fill="none" stroke="#ffffff" stroke-width="{line}" stroke-linecap="round" stroke-linejoin="round"/>', "</g>",
              f'<path d="{rounded(outline, corner)}" fill="none" stroke="#ffffff" stroke-width="{line}" stroke-linejoin="round"/>',
              "</g>", '<use href="#tile" fill="none" stroke="url(#shine)" stroke-width="4"/>', "</svg>"]
    return "\n".join(parts) + "\n"


folder = Path(__file__).parent
(folder / "AppIcon.svg").write_text(icon(floor_shadow=True, radius=290, cells=4, line=11, corner=22))
(folder / "AppIcon-small.svg").write_text(icon(floor_shadow=False, radius=322, cells=2, line=30, corner=22))
