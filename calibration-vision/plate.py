"""Shared CAD outlines. All dimensions and positions come from plate_spec.json."""
import json
import math
from pathlib import Path

SPEC_PATH = Path(__file__).resolve().with_name("plate_spec.json")
TURNS = {"bottom": 0, "right": 1, "top": 2, "left": 3}
CORNERS = {"top_left": (-1, 1), "top_right": (1, 1),
           "bottom_left": (-1, -1), "bottom_right": (1, -1)}


def circle(radius):
    # Include the four exact extrema. Sagitta < 0.003 mm for the supplied radii.
    return [(radius * math.sin(i * math.tau / 128), -radius * math.cos(i * math.tau / 128))
            for i in range(128)]


def outline(spec, marker, *, notched=True):
    """CCW local polygon around the uncut bounding-box center, Y up.

    Construct a bite on the bottom edge, then turn the whole profile.
    Positive offset follows the perimeter counterclockwise.
    """
    r = spec["marker_size"] / 2
    kind = marker["type"]
    side = marker["notch"]["side"]
    offset = marker["notch"]["offset"]
    half = spec["notch"]["width"] / 2
    depth = spec["notch"]["depth"]
    a, b = offset - half, offset + half
    if not (0 < abs(offset) and -r < a < b < r and 0 < depth < r):
        raise ValueError(f"缺口尺寸错误 {marker}")
    bite = [(a, -r), (a, depth - r), (b, depth - r), (b, -r)] if notched else []

    if kind == "circle":
        points = circle(r)
        if notched:
            if a <= 0 or depth - r <= -math.sqrt(r*r - b*b):
                raise ValueError(f"圆形缺口越界 {marker}")
            bite[0] = (a, -math.sqrt(r*r - a*a))
            bite[-1] = (b, -math.sqrt(r*r - b*b))
            points = ([p for p in points if p[1] < 0 and 0 <= p[0] < a] + bite +
                      [p for p in points if p[1] >= 0 or p[0] < 0 or p[0] > b])
    elif kind == "triangle":
        if max(abs(a), abs(b)) >= r - depth / 2:
            raise ValueError(f"三角形缺口越界 {marker}")
        points = [(-r, -r), *bite, (r, -r), (0, r)]
    elif kind == "square":
        points = [(-r, -r), *bite, (r, -r), (r, r), (-r, r)]
    elif kind == "cross":
        w = marker["arm_width"] / 2
        if not max(abs(a), abs(b)) < w < r - depth:
            raise ValueError(f"十字形缺口越界 {marker}")
        points = [(-w, -r), *bite, (w, -r), (w, -w), (r, -w), (r, w),
                  (w, w), (w, r), (-w, r), (-w, w), (-r, w), (-r, -w), (-w, -w)]
    else:
        raise ValueError(f"未知标记 {marker}")
    for _ in range(TURNS[side]):
        points = [(-y, x) for x, y in points]
    return points


def boundaries(spec):
    """Outer rectangle, central bore and the four through cuts in CAD space."""
    x, y = spec["plate"]["width"] / 2, spec["plate"]["height"] / 2
    yield [(-x, -y), (x, -y), (x, y), (-x, y)]
    hole = spec["center_hole"]
    cx, cy = hole["center"]
    yield [(cx + dx, cy + dy) for dx, dy in circle(hole["diameter"] / 2)]
    for marker in spec["markers"]:
        cx, cy = marker["center"]
        yield [(cx + dx, cy + dy) for dx, dy in outline(spec, marker)]


def load_spec():
    spec = json.loads(SPEC_PATH.read_text(encoding="utf-8"))
    try:
        plate = spec["plate"]
        hole = spec["center_hole"]
        markers = spec["markers"]
        if (spec["units"] != "mm" or spec["axes"] != {"x": "right", "y": "up"}
                or not 0 < plate["height"] == plate["width"] or not plate["thickness"] > 0
                or not 0 < hole["diameter"] < spec["marker_size"]
                or not all(v == 0 for v in hole["center"]) or len(hole["center"]) != 2
                or len(markers) != 4 or {m["corner"] for m in markers} != set(CORNERS)
                or {m["type"] for m in markers} != {"triangle", "circle", "square", "cross"}):
            raise ValueError("单位、坐标系、板尺寸或孔定义无效")
        radius = spec["marker_size"] / 2
        for m in markers:
            x, y = m["center"]
            sx, sy = CORNERS[m["corner"]]
            if not all(radius < t < plate["width"] / 2 - radius for t in (sx*x, sy*y)):
                raise ValueError(f"定位孔越界 {m}")
            outline(spec, m)
        return spec
    except (KeyError, TypeError, ValueError) as exc:
        raise ValueError(f"{SPEC_PATH.name} 无效 ({exc})\n{spec}") from exc
