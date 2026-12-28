"""Offline XY calibration. Pixel coordinates always refer to the rectified view."""
import argparse
import itertools
import math
import sys
from dataclasses import dataclass
from pathlib import Path

import cv2
import numpy as np

from plate import load_spec, outline


class DetectionError(ValueError):
    """No reliable measurement is available for this image."""


# Scale of the output image. The original photo can have any resolution.
PPM = 12
BASIS = ("offset.rs · process_gcode_offset\n"
         "X = raw X + x_offset，Y = raw Y + y_offset\n"
         "补偿取反  compX = −dX，compY = −dY")


def read_photo(path):
    # imdecode also works with non-ASCII paths on Windows.
    data = np.fromfile(path, dtype=np.uint8)
    image = cv2.imdecode(data, cv2.IMREAD_COLOR) if data.size else None
    if image is None:
        raise DetectionError("无法读取照片，请选择有效的 JPG 或 PNG")
    return image


def transform(matrix, points):
    pts = np.asarray(points, dtype=np.float32).reshape(-1, 1, 2)
    return cv2.perspectiveTransform(pts, matrix).reshape(-1, 2)


def centroid(contour):
    m = cv2.moments(contour)
    if m["m00"] < 1e-6:
        raise DetectionError("标记面积过小")
    return np.float32([m["m10"] / m["m00"], m["m01"] / m["m00"]])


def local_mask(points, size):
    # Fixed template raster, with a margin for imperfect segmentation.
    pixels = np.rint(points * (120 / size) + 90).astype(np.int32)
    mask = np.zeros((181, 181), np.uint8)
    cv2.fillPoly(mask, [pixels], 1)
    return mask


def iou(left, right):
    return cv2.countNonZero(left & right) / cv2.countNonZero(left | right)


class Template:
    def __init__(self, spec, marker):
        self.center = np.float32(marker["center"])
        self.size = spec["marker_size"]
        polygon = np.float32(outline(spec, marker))
        self.area = cv2.contourArea(polygon)
        # The triangle and the notches displace the area centroid.
        self.bias = centroid(polygon)
        self.mask = local_mask(polygon, self.size)
        self.centered = local_mask(polygon - self.bias, self.size)
        full = local_mask(np.float32(outline(spec, marker, notched=False)), self.size)
        self.bite = cv2.erode(full & (1 - self.mask), np.ones((3, 3), np.uint8))

    def match(self, polygon, templates):
        local = polygon - self.center
        mask = local_mask(local, self.size)
        score = iou(mask, self.mask)
        # IoU alone would also accept a square/circle without a notch.
        if score < 0.80 or cv2.countNonZero(mask & self.bite) > 0.40 * cv2.countNonZero(self.bite):
            return None
        centered = local_mask(local - centroid(local), self.size)
        second = max(iou(centered, other.centered) for other in templates if other is not self)
        if iou(centered, self.centered) - second < 0.06:
            return None
        return score


def candidates(binary):
    # RETR_LIST includes both bright islands and dark apertures inside a bright plate.
    contours, _ = cv2.findContours(binary, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
    found = []
    h, w = binary.shape
    for contour in contours:
        area = cv2.contourArea(contour)
        if not 750 < area < 0.10 * h * w:
            continue
        x, y, width, height = cv2.boundingRect(contour)
        if x == 0 or y == 0 or x + width >= w or y + height >= h:
            continue
        a, b = sorted(cv2.minAreaRect(contour)[1])
        if a < 36 or b > 2.2 * a or area < 0.32 * a * b:
            continue
        if cv2.arcLength(contour, True) > 8 * math.sqrt(area):
            continue
        found.append((centroid(contour), contour, area))
    return found


def fit_markers(group, templates):
    # Photo centroids are only an initial estimate. Centroids do not commute
    # with perspective projection. Recompute them in the CAD plane and refit.
    source = np.float32([item[0] for item in group])
    target = np.float32([t.center + t.bias for t in templates])
    for step in range(3):
        matrix = cv2.getPerspectiveTransform(source, target)
        # A near-degenerate candidate may put a projective horizon inside the board.
        z = source @ matrix[2, :2] + matrix[2, 2]
        if not (np.all(z > 0) or np.all(z < 0)):
            return None
        contours = [transform(matrix, item[1]) for item in group]
        if any(not 0.72 < cv2.contourArea(c) / t.area < 1.30
               for c, t in zip(contours, templates)):
            return None
        if step < 2:
            actual = [centroid(c) for c in contours]
            source = transform(np.linalg.inv(matrix), actual)
    scores = [t.match(c, templates) for c, t in zip(contours, templates)]
    if None in scores:
        return None
    return matrix, min(scores)


def hypotheses(found, templates):
    # Keep cyclic order, try all four rotations, never silently accept a mirror.
    for group in itertools.combinations(found, 4):
        pts = np.float32([c[0] for c in group])
        dx, dy = (pts - pts.mean(axis=0)).T
        order = np.argsort(np.arctan2(dy, dx))
        pts = pts[order]
        if not cv2.isContourConvex(pts):
            continue
        quad = cv2.contourArea(pts)
        if any(not 0.006 * quad < c[2] < 0.12 * quad for c in group):
            continue
        sides = np.linalg.norm(pts - np.roll(pts, 1, axis=0), axis=1)
        if sides.max() > 2.2 * sides.min():
            continue
        cycle = [group[i] for i in order]
        for i in range(4):
            fit = fit_markers(cycle[i:] + cycle[:i], templates)
            if fit is not None:
                yield fit


def locate_markers(gray, spec):
    ordered = sorted(spec["markers"], key=lambda m: math.atan2(-m["center"][1], m["center"][0]))
    templates = [Template(spec, marker) for marker in ordered]
    centers = [t.center for t in templates]
    smooth = cv2.GaussianBlur(gray, (5, 5), 0)
    _, global_mask = cv2.threshold(smooth, 0, 255, cv2.THRESH_BINARY | cv2.THRESH_OTSU)
    block = max(31, (min(gray.shape) // 6) | 1)
    local = cv2.adaptiveThreshold(smooth, 255, cv2.ADAPTIVE_THRESH_MEAN_C,
                                  cv2.THRESH_BINARY, block, 5)
    best = reference = None
    for binary in (global_mask, local):
        found = candidates(binary)
        if len(found) > 20:
            # Bound the combinatorial search on cluttered backgrounds.
            continue
        for matrix, score in hypotheses(found, templates):
            # Different thresholds may describe the same assignment. A second
            # distinct assignment makes both orientation and scale unreliable.
            if reference is None:
                reference = transform(np.linalg.inv(matrix), centers)
            elif np.max(np.linalg.norm(transform(matrix, reference) - centers, axis=1)) > 1.0:
                raise DetectionError("存在多组标记或方向有歧义，请只拍一块板")
            if best is None or score > best[1]:
                best = matrix, score
    if best is None:
        raise DetectionError("无法唯一识别四个标记，请拍清全部轮廓和缺口，避免镜像")
    return best


def locate_hole(view, predicted, diameter):
    """Find the actual rim near its predicted position, tolerating a partial occlusion."""
    gray = cv2.cvtColor(view, cv2.COLOR_BGR2GRAY)
    gray = cv2.GaussianBlur(gray, (5, 5), 0)
    radius = diameter / 2
    angles = np.arange(144) * (2 * np.pi / 144)
    rays = np.column_stack((np.cos(angles), np.sin(angles)))
    distances = np.arange(0.5 * radius, 1.5 * radius, 1 / PPM)
    coords = predicted + rays[:, None, :] * distances[None, :, None] * PPM
    samples = cv2.remap(gray, coords.astype(np.float32), None, cv2.INTER_LINEAR).astype(float)
    # The bore can be lighter or darker. Require a consistent edge polarity.
    response = samples[:, 6:] - samples[:, :-6]
    results = []
    for sign in (1, -1):
        contrast = response * sign
        peaks = contrast.argmax(axis=1)
        points = rays * distances[peaks + 3, None]
        strong = contrast.max(axis=1) >= 20
        good = strong.copy()
        for tolerance in (0.45, 0.27, 0.22):
            if good.mean() < 0.60:
                break
            xy = points[good]
            # x²+y² = 2cx*x + 2cy*y + r²-cx²-cy²
            system = np.column_stack((2 * xy, np.ones(len(xy))))
            cx, cy, k = np.linalg.lstsq(system, np.sum(xy**2, axis=1), rcond=None)[0]
            r = math.sqrt(max(0, k + cx**2 + cy**2))
            residual = np.abs(np.linalg.norm(points - [cx, cy], axis=1) - r)
            good = strong & (residual < tolerance)
        else:
            sectors = (good.reshape(12, -1).sum(axis=1) >= 6).sum()
            if (good.mean() >= 0.60 and sectors >= 8 and abs(r - radius) < 0.35
                    and math.hypot(cx, cy) < 0.9):
                results.append((predicted + np.array([cx, cy]) * PPM, r * PPM))
    if len(results) != 1:
        raise DetectionError("中心孔边缘不足或不唯一，请露出大部分孔缘并重新拍摄")
    return results[0]


@dataclass
class Calibration:
    view: np.ndarray
    center: np.ndarray
    radius: float
    photo_to_view: np.ndarray
    min_iou: float
    marker_rims: list

    def measure(self, tip):
        u, v = tip
        h, w = self.view.shape[:2]
        if not (0 <= u < w and 0 <= v < h):
            raise DetectionError("笔尖坐标超出校正图")
        dx, dy = (np.array([u, v]) - self.center) / [PPM, -PPM]
        return dx, dy, -dx, -dy


def calibrate(image, spec):
    scale = min(1.0, 2400 / max(image.shape[:2]))
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    if scale < 1:
        gray = cv2.resize(gray, None, fx=scale, fy=scale, interpolation=cv2.INTER_AREA)
    photo_to_cad, score = locate_markers(gray, spec)
    side = round(spec["plate"]["width"] * PPM)
    cad_to_view = np.array([[PPM, 0, side/2], [0, -PPM, side/2], [0, 0, 1.]])
    resize = np.array([[scale, 0, (scale-1)/2], [0, scale, (scale-1)/2], [0, 0, 1.]])
    matrix = cad_to_view @ photo_to_cad @ resize
    view = cv2.warpPerspective(image, matrix, (side+1, side+1))
    hole = spec["center_hole"]
    predicted = transform(cad_to_view, [hole["center"]])[0]
    center, radius = locate_hole(view, predicted, hole["diameter"])
    rims = [transform(cad_to_view, np.float32(outline(spec, m)) + m["center"])
            for m in spec["markers"]]
    return Calibration(view, center, radius, matrix, score, rims)


def report(values):
    dx, dy, comp_x, comp_y = values
    copy = f"XOffset = {comp_x:.3f}\nYOffset = {comp_y:.3f}"
    print(f"实测偏差 (mm)   dX = {dx:+.3f}   dY = {dy:+.3f}")
    print(BASIS)
    print("建议补偿增量 (mm) · toolhead.offset.x (XOffset) / toolhead.offset.y (YOffset)")
    print(copy, flush=True)
    return copy


def analyze(path):
    return calibrate(read_photo(path), load_spec())


def run_window(initial_photo):
    import tkinter as tk
    from tkinter import filedialog, ttk

    root = tk.Tk()
    root.title("笔尖 XY 粗校准")
    root.resizable(False, False)
    panel = ttk.Frame(root, padding=12)
    panel.grid()
    full_size = min(640, max(400, root.winfo_screenheight() - 210))
    zoom_size = min(320, full_size // 2)
    status = tk.StringVar(value="导入一张包含四角标记和中心孔的照片")
    deviation = tk.StringVar()
    compensation = tk.StringVar()
    result = tip = None

    def canvas(size):
        widget = tk.Canvas(panel, width=size, height=size, bg="#202a33",
                           highlightthickness=0, cursor="crosshair")
        widget.bind("<Button-1>", select)
        return widget

    def display(widget, size, x, y, span):
        image = result.view[y:y+span, x:x+span]
        mode = cv2.INTER_AREA if size < span else cv2.INTER_CUBIC
        resized = cv2.resize(image, (size, size), interpolation=mode)
        data = cv2.imencode(".ppm", resized)[1].tobytes()
        widget.photo = tk.PhotoImage(data=data, format="PPM")
        widget.delete("all")
        widget.create_image(0, 0, image=widget.photo, anchor="nw")
        # OpenCV resize maps pixel centers with a half-pixel shift.
        widget.px_scale = size / span
        widget.origin = np.array([x, y]) - 0.5
        if widget is full:
            for rim in result.marker_rims:
                points = (rim - widget.origin) * widget.px_scale
                widget.create_polygon(*points.ravel().tolist(), fill="", outline="#4dbfff")
        cx, cy = (result.center - widget.origin) * widget.px_scale
        r = result.radius * widget.px_scale
        widget.create_oval(cx-r, cy-r, cx+r, cy+r, outline="#21d6b0", width=2)
        if tip is not None:
            u, v = (tip - widget.origin) * widget.px_scale
            widget.create_oval(u-6, v-6, u+6, v+6, outline="#ff8126", width=2)
            widget.create_line(u-9, v, u+9, v, fill="#ff8126")
            widget.create_line(u, v-9, u, v+9, fill="#ff8126")

    def redraw(focus=None):
        side = len(result.view)
        display(full, full_size, 0, 0, side)
        span = min(16 * PPM, side)
        if focus is not None:
            zoom.crop = np.clip(np.rint(focus - span/2), 0, side-span).astype(int)
        x, y = zoom.crop
        display(zoom, zoom_size, x, y, span)

    def select(event):
        nonlocal tip
        if result is None:
            return
        w = event.widget
        point = w.origin + (np.array([event.x, event.y]) + 0.5) / w.px_scale
        tip = np.clip(point, 0, len(result.view) - 1)
        values = result.measure(tip)
        deviation.set(f"dX   {values[0]:+.3f}       dY   {values[1]:+.3f}")
        compensation.set(report(values))
        copy_button.configure(state="normal", text="复制补偿")
        # Preserve the zoom window while fine-tuning a click.
        redraw(tip if w is full else None)

    def copy_values():
        if tip is not None:
            root.clipboard_clear()
            root.clipboard_append(compensation.get())
            copy_button.configure(text="已复制")

    def open_photo(path=None):
        nonlocal result, tip
        if path is None:
            path = filedialog.askopenfilename(
                title="导入照片", filetypes=[("照片", "*.jpg *.jpeg *.png *.JPG *.JPEG *.PNG")])
        if not path:
            return
        result = tip = None
        deviation.set("")
        compensation.set("")
        copy_button.configure(state="disabled", text="复制补偿")
        for w in (full, zoom):
            w.delete("all")
        status.set("正在识别…")
        root.update_idletasks()
        try:
            result = analyze(path)
        except (OSError, ValueError, cv2.error, np.linalg.LinAlgError) as exc:
            status.set(f"识别失败 · {exc}")
            print(exc, file=sys.stderr)
            return
        status.set(f"四角已定位 · 最低轮廓重合度 {result.min_iou:.0%} · 请核对蓝线和绿圈")
        redraw(result.center)

    ttk.Button(panel, text="导入照片", command=open_photo).grid(row=0, column=0, sticky="w")
    ttk.Label(panel, textvariable=status, wraplength=full_size-100).grid(
        row=0, column=0, padx=(100, 0), sticky="w")
    ttk.Label(panel, text="点击笔尖中心，可重复调整").grid(row=0, column=1)
    full, zoom = canvas(full_size), canvas(zoom_size)
    full.grid(row=1, column=0, rowspan=7, pady=10)
    zoom.grid(row=1, column=1, padx=(14, 0), pady=10)
    ttk.Label(panel, text="实测偏差 / mm").grid(row=2, column=1)
    ttk.Label(panel, textvariable=deviation).grid(row=3, column=1)
    ttk.Label(panel, text="建议补偿增量 / mm").grid(row=4, column=1)
    ttk.Label(panel, textvariable=compensation, width=24).grid(row=5, column=1)
    copy_button = ttk.Button(panel, command=copy_values, text="复制补偿", state="disabled")
    copy_button.grid(row=6, column=1)
    ttk.Label(panel, text=BASIS, justify="center").grid(row=7, column=1, padx=(14, 0))
    ttk.Label(panel, text="校正俯视图     +X 向右     +Y 向上").grid(row=8, column=0)
    if initial_photo:
        root.after_idle(open_photo, initial_photo)
    root.mainloop()


def main():
    parser = argparse.ArgumentParser(description="涂胶笔尖 XY 粗校准（离线）")
    parser.add_argument("photo", nargs="?", type=Path, help="JPG 或 PNG，不指定则在窗口中选择")
    cli = parser.add_mutually_exclusive_group()
    cli.add_argument("--rectify", action="store_true", help="仅导出校正图 rectified.png")
    cli.add_argument("--tip-px", nargs=2, type=float, metavar=("U", "V"),
                     help="在校正图中指定笔尖像素，左上为原点，向右向下为正")
    args = parser.parse_args()
    if args.rectify or args.tip_px is not None:
        if not args.photo:
            parser.error("无窗口模式需要原始照片路径")
        try:
            result = analyze(args.photo)
            if args.rectify:
                path = Path(__file__).resolve().with_name("rectified.png")
                if path == args.photo.resolve():
                    raise ValueError("请选择原始照片，避免覆盖输入")
                cv2.imencode(".png", result.view)[1].tofile(path)
                print(path)
            else:
                report(result.measure(args.tip_px))
        except (OSError, ValueError, cv2.error, np.linalg.LinAlgError) as exc:
            parser.exit(1, f"停止测量 · {exc}\n")
    else:
        try:
            import tkinter
        except ImportError:
            parser.exit(1, "图形界面需要 Python 的 Tk 支持，或使用 --rectify 和 --tip-px\n")
        try:
            run_window(args.photo)
        except tkinter.TclError as exc:
            parser.exit(1, f"无法打开图形界面 · {exc}\n")


if __name__ == "__main__":
    main()
