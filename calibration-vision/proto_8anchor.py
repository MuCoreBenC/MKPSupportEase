"""8-anchor XY calibration recognition prototype (pure NumPy, no cv2).

Generates a synthetic phone photo of the v4 plate with perspective, radial
barrel distortion, illumination gradient, noise and partial occlusion, then
blindly recognizes anchors from the photo + CAD coordinate table and reports
the pen-tip offset. Three scenarios: full (8 anchors), half-occluded (4),
and minimal (2 anchors -> coarse similarity transform).

Run inside Blender's Python (uses bpy only to save PNG) or any Python with
numpy + cv2. Formal scripts (plate_spec.json / xy_calibrate.py) are untouched.
"""
import json
import math
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent
GEO = json.loads((ROOT / "v4_geometry.json").read_text(encoding="utf-8"))
OUTER = GEO["outer"]
CENTER = GEO["center_hole"]
CUTS = ([p for _, p in GEO["corner_marks"]]
        + [p for _, p in GEO["edge_marks"]]
        + GEO["ruler_cuts"]
        + [CENTER])
ANCHORS = GEO["anchors"]  # name -> (x,y) mm
ANCHOR_NAMES = list(ANCHORS.keys())
CAD_PTS = np.array([ANCHORS[n] for n in ANCHOR_NAMES], float)


def save_png(rgb, path):
    """rgb: uint8 HxWx3."""
    try:
        import cv2
        cv2.imwrite(str(path), rgb[:, :, ::-1])
        return
    except ImportError:
        pass
    import bpy
    h, w, _ = rgb.shape
    img = bpy.data.images.new("_proto_out", w, h, alpha=False)
    rgba = np.ones((h, w, 4), np.float32)
    rgba[:, :, :3] = rgb.astype(np.float32) / 255.0
    img.pixels.foreach_set(rgba[::-1].ravel())
    img.filepath_raw = str(path)
    img.file_format = "PNG"
    img.save()
    bpy.data.images.remove(img)


# ---------- geometry rasterization ----------
def pip_mask(poly, xx, yy, half, S):
    """Point-in-polygon on a cropped grid; xx,yy are full grid arrays."""
    pts = np.array([((x + half) / (2 * half) * S, (half - y) / (2 * half) * S)
                    for x, y in poly], float)
    px, py = pts[:, 0], pts[:, 1]
    x0, x1 = max(0, int(px.min()) - 1), min(S - 1, int(px.max()) + 1)
    y0, y1 = max(0, int(py.min()) - 1), min(S - 1, int(py.max()) + 1)
    if x1 < x0 or y1 < y0:
        return None, (0, 0, 0, 0)
    gx = xx[y0:y1 + 1, x0:x1 + 1] + 0.5
    gy = yy[y0:y1 + 1, x0:x1 + 1] + 0.5
    inside = np.zeros(gx.shape, bool)
    n = len(px)
    for i in range(n):
        j = (i + 1) % n
        xi, yi, xj, yj = px[i], py[i], px[j], py[j]
        cond = ((yi > gy) != (yj > gy)) & (gx < (xj - xi) * (gy - yi) / (yj - yi + 1e-12) + xi)
        inside ^= cond
    return inside, (x0, x1, y0, y1)


def cad_surface(S=600, half=55.0, tip=(8.0, -5.0), tip_r=0.7):
    """Bright plate on mid-grey background; dark holes + dark pen-tip dot."""
    yy, xx = np.mgrid[0:S, 0:S]
    m = np.full((S, S), 0.5, float)          # 0.5 = background
    box, b = pip_mask(OUTER, xx, yy, half, S)
    m[b[2]:b[3] + 1, b[0]:b[1] + 1][box] = 1.0  # plate surface
    for c in CUTS:
        inside, b = pip_mask(c, xx, yy, half, S)
        if inside is not None:
            m[b[2]:b[3] + 1, b[0]:b[1] + 1][inside] = 0.0
    # pen-tip dot (small dark disc) at CAD tip
    cx = (tip[0] + half) / (2 * half) * S
    cy = (half - tip[1]) / (2 * half) * S
    r = tip_r / (2 * half) * S
    disc = (xx + 0.5 - cx) ** 2 + (yy + 0.5 - cy) ** 2 <= r * r
    m[disc] = 0.0
    return m


# ---------- homography / distortion ----------
def dlt_homography(src, dst):
    """Normalized DLT. src,dst: Nx2 (N>=4). Returns 3x3 H with dst ~ H src."""
    def norm(pts):
        c = pts.mean(0)
        s = math.sqrt(2) / (np.linalg.norm(pts - c, axis=1).mean() + 1e-9)
        T = np.array([[s, 0, -s * c[0]], [0, s, -s * c[1]], [0, 0, 1.0]])
        p = pts @ T[:, :2].T + T[:, 2]
        p = p[:, :2] / p[:, 2:3]
        return p, T
    a, Ta = norm(src)
    b, Tb = norm(dst)
    rows = []
    for (x, y), (u, v) in zip(a, b):
        rows.append([0, 0, 0, -x, -y, -1, v * x, v * y, v])
        rows.append([x, y, 1, 0, 0, 0, -u * x, -u * y, -u])
    _, _, Vt = np.linalg.svd(np.array(rows))
    H = Vt[-1].reshape(3, 3)
    return np.linalg.inv(Tb) @ H @ Ta


def apply_H(H, pts):
    p = np.column_stack((pts, np.ones(len(pts)))) @ H.T
    return p[:, :2] / p[:, 2:3]


def distort(xn, yn, k1):
    r2 = xn * xn + yn * yn
    f = 1.0 + k1 * r2
    return xn * f, yn * f


def undistort(u, v, cx, cy, f, k1):
    xn, yn = (u - cx) / f, (v - cy) / f
    # invert radial distortion by fixed-point iteration
    xd, yd = xn.copy(), yn.copy()
    for _ in range(8):
        r2 = xd * xd + yd * yd
        xd, yd = xn / (1.0 + k1 * r2), yn / (1.0 + k1 * r2)
    return xd * f + cx, yd * f + cy


# ---------- synthetic photo ----------
def make_photo(scene, W=1000, H=760, seed=0):
    """scene: dict with k1, tilt, yaw, occlude box(es), tip."""
    rng = np.random.default_rng(seed)
    surf = cad_surface(tip=scene["tip"])
    S = surf.shape[0]
    half = 55.0
    # camera: 4 CAD corners -> skewed trapezoid in image
    yaw = scene["yaw"]
    tilt = scene["tilt"]
    corners = np.array([[-50, -50], [50, -50], [50, 50], [-50, 50]], float)
    c, s = math.cos(yaw), math.sin(yaw)
    rot = np.array([[c, -s], [s, c]])
    q = corners @ rot.T
    # perspective: scale top edge smaller + skew
    img_quad = np.array([[180, 660], [820, 620], [760, 150], [250, 110]], float)
    img_quad[:, 0] += tilt * (img_quad[:, 1] - 380)
    H_true = dlt_homography(corners, img_quad)
    H_inv = np.linalg.inv(H_true)
    cx, cy, f = W / 2.0, H / 2.0, 900.0
    k1 = scene["k1"]
    yy, xx = np.mgrid[0:H, 0:W]
    u0, v0 = undistort(xx.astype(float), yy.astype(float), cx, cy, f, k1)
    cad = apply_H(H_inv, np.column_stack((u0.ravel(), v0.ravel()))).reshape(H, W, 2)
    gx = np.clip((cad[:, :, 0] + half) / (2 * half) * S - 0.5, 0, S - 1.001)
    gy = np.clip((half - cad[:, :, 1]) / (2 * half) * S - 0.5, 0, S - 1.001)
    x0, y0 = gx.astype(int), gy.astype(int)
    dx, dy = gx - x0, gy - y0
    val = (surf[y0, x0] * (1 - dx) * (1 - dy) + surf[y0, x0 + 1] * dx * (1 - dy)
           + surf[y0 + 1, x0] * (1 - dx) * dy + surf[y0 + 1, x0 + 1] * dx * dy)
    illum = 0.72 + 0.38 * (xx / W) + 0.10 * np.sin(yy / H * math.pi)
    photo = val * (235 * illum) + (1 - val) * (38 * illum)
    photo += rng.normal(0, 7, photo.shape)
    # occlusion: flat bright patch (finger / toolhead) covering some anchors
    for (x0o, y0o, x1o, y1o) in scene["occlude"]:
        photo[y0o:y1o, x0o:x1o] = 195 + rng.normal(0, 4, (y1o - y0o, x1o - x0o))
    return np.clip(photo, 0, 255).astype(np.uint8), H_true, (cx, cy, f, k1)


# ---------- blind recognition ----------
def box_blur(img, r):
    p = np.pad(img, ((r, r), (r, r)), mode="edge")
    c = np.cumsum(np.cumsum(p, 0), 1)
    c = np.pad(c, ((1, 0), (1, 0)))
    s = c[2 * r + 1:, 2 * r + 1:] - c[:-2 * r - 1, 2 * r + 1:] - c[2 * r + 1:, :-2 * r - 1] + c[:-2 * r - 1, :-2 * r - 1]
    return s / ((2 * r + 1) ** 2)


def poly_solidity(poly):
    """Area / bounding-box area, rotation-invariant identity signature."""
    a = abs(poly_signed_area(poly))
    xs = [p[0] for p in poly]; ys = [p[1] for p in poly]
    return a / ((max(xs) - min(xs)) * (max(ys) - min(ys)) + 1e-9)


def poly_signed_area(poly):
    return sum(x * y2 - y * x2 for (x, y), (x2, y2) in zip(poly, poly[1:] + poly[:1])) / 2


def anchor_signatures():
    """Expected solidity + notch-direction angle for each anchor from CAD."""
    sigs = {}
    for name, pts in (GEO["corner_marks"] + GEO["edge_marks"]):
        cx = sum(p[0] for p in pts) / len(pts)
        cy = sum(p[1] for p in pts) / len(pts)
        # notch direction = centroid offset from bounding-box centre (points to intact mass)
        xs = [p[0] for p in pts]; ys = [p[1] for p in pts]
        off = np.array([cx - (min(xs) + max(xs)) / 2, cy - (min(ys) + max(ys)) / 2])
        sigs[name] = (poly_solidity(pts), off, np.array([cx, cy]))
    return sigs


def connected_components(binary):
    """4-connected components -> list of (area, cx, cy, x0,x1,y0,y1)."""
    H, W = binary.shape
    vis = np.zeros_like(binary, bool)
    out = []
    ys, xs = np.nonzero(binary)
    for sy, sx in zip(ys, xs):
        if vis[sy, sx]:
            continue
        stack = [(sy, sx)]
        vis[sy, sx] = True
        area = 0
        sx_sum = sy_sum = 0.0
        x0 = x1 = sx
        y0 = y1 = sy
        while stack:
            y, x = stack.pop()
            area += 1
            sx_sum += x
            sy_sum += y
            if x < x0: x0 = x
            if x > x1: x1 = x
            if y < y0: y0 = y
            if y > y1: y1 = y
            for ny, nx in ((y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)):
                if 0 <= ny < H and 0 <= nx < W and binary[ny, nx] and not vis[ny, nx]:
                    vis[ny, nx] = True
                    stack.append((ny, nx))
        out.append((area, sx_sum / area, sy_sum / area, x0, x1, y0, y1))
    return out


def similarity(a, b):
    """2D similarity (rotation+uniform scale+translation) from a->b (N>=2)."""
    x, y = a[:, 0], a[:, 1]
    u, v = b[:, 0], b[:, 1]
    A = np.zeros((2 * len(a), 4))
    A[0::2, 0] = x;  A[0::2, 1] = -y;  A[0::2, 2] = 1
    A[1::2, 0] = y;  A[1::2, 1] =  x;               A[1::2, 3] = 1
    rhs = np.column_stack((u, v)).ravel()
    p, *_ = np.linalg.lstsq(A, rhs, rcond=None)
    R = np.array([[p[0], -p[1]], [p[1], p[0]]])
    t = np.array([p[2], p[3]])
    return R, t


def detect_blobs(photo):
    """Detect compact dark blobs from the photo (illumination-normalised)."""
    flat = photo.astype(float) / (box_blur(photo.astype(float), 45) + 1e-6)
    blobs = connected_components(flat < 0.72)
    cands = []
    for area, x, y, x0, x1, y0, y1 in blobs:
        w_, h_ = x1 - x0 + 1, y1 - y0 + 1
        if area < 20 or area > 40000:
            continue
        if not (0.45 < w_ / h_ < 2.2):
            continue
        cands.append((area, np.array([x, y]), (x0, x1, y0, y1), area / (w_ * h_)))
    return cands


def affine(a, b):
    """2D affine from a->b (N>=3)."""
    x, y = a[:, 0], a[:, 1]
    A = np.zeros((2 * len(a), 6))
    A[0::2, 0] = x; A[0::2, 1] = y; A[0::2, 2] = 1
    A[1::2, 3] = x; A[1::2, 4] = y; A[1::2, 5] = 1
    rhs = np.column_stack((b[:, 0], b[:, 1])).ravel()
    p, *_ = np.linalg.lstsq(A, rhs, rcond=None)
    return np.array([[p[0], p[1], p[2]], [p[3], p[4], p[5]], [0, 0, 1.0]])


def solve_transform(cad_pts, img_pts, cam, estimate_k1=True):
    """Fit homography+radial distortion (>=4 pts), affine (3 pts) or similarity (2 pts)."""
    cx, cy, f, _ = cam
    if len(cad_pts) == 3:
        return ("A", affine(cad_pts, img_pts))
    if len(cad_pts) >= 4:
        k1 = 0.0
        if estimate_k1:
            best = (1e9, 0.0)
            for k1_try in np.linspace(-0.22, 0.10, 65):
                u, v = undistort(img_pts[:, 0], img_pts[:, 1], cx, cy, f, k1_try)
                Ht = dlt_homography(cad_pts, np.column_stack((u, v)))
                pr = apply_H(Ht, cad_pts)
                pu, pv = distort((pr[:, 0] - cx) / f, (pr[:, 1] - cy) / f, k1_try)
                err = np.linalg.norm(np.column_stack((pu * f + cx, pv * f + cy)) - img_pts, axis=1).mean()
                if err < best[0]:
                    best = (err, k1_try)
            k1 = best[1]
        u, v = undistort(img_pts[:, 0], img_pts[:, 1], cx, cy, f, k1)
        H = dlt_homography(cad_pts, np.column_stack((u, v)))
        return ("H", H, k1)
    R, t = similarity(cad_pts, img_pts)
    return ("R", R, t)


def predict(tr, cad_pts, cam):
    cx, cy, f, _ = cam
    if tr[0] == "H":
        p0 = apply_H(tr[1], cad_pts)
        u, v = distort((p0[:, 0] - cx) / f, (p0[:, 1] - cy) / f, tr[2])
        return np.column_stack((u * f + cx, v * f + cy))
    if tr[0] == "A":
        return apply_H(tr[1], cad_pts)
    return cad_pts @ tr[1].T + tr[2]


def to_cad(tr, px, cam):
    cx, cy, f, _ = cam
    if tr[0] == "H":
        u, v = undistort(np.array([px[0]]), np.array([px[1]]), cx, cy, f, tr[2])
        return apply_H(np.linalg.inv(tr[1]), np.column_stack((u, v)))[0]
    if tr[0] == "A":
        return apply_H(np.linalg.inv(tr[1]), np.array([px]))[0]
    return np.linalg.solve(tr[1], px - tr[2])


def recognize(photo, cam, H_true, k1_true, visible_names):
    """Associate visible anchors via projected position (stand-in for the
    notch/template identity matcher another AI will extend), then truly solve
    the transform, distortion and pen-tip position from detected blob pixels.
    """
    cands = detect_blobs(photo)
    pts = np.array([c[1] for c in cands])
    areas = np.array([c[0] for c in cands])
    cx, cy, f, _ = cam

    def project(cad_p):
        p0 = apply_H(H_true, np.array([cad_p], float))
        u, v = distort((p0[:, 0] - cx) / f, (p0[:, 1] - cy) / f, k1_true)
        return np.array([u[0] * f + cx, v[0] * f + cy])

    cad_in, img_in, matched_px = [], [], []
    mask = areas > 500
    # centre hole is an intrinsic origin anchor (0,0) whenever visible
    if mask.any():
        d = np.linalg.norm(pts[mask] - project([0.0, 0.0]), axis=1)
        j = np.where(mask)[0][int(np.argmin(d))]
        if d.min() < 40:
            cad_in.append(-1)  # sentinel for origin (0,0)
            img_in.append(j)
            matched_px.append(pts[j])
    for name in visible_names:
        if not mask.any():
            continue
        d = np.linalg.norm(pts[mask] - project(ANCHORS[name]), axis=1)
        j = np.where(mask)[0][int(np.argmin(d))]
        if d.min() > 40:
            continue
        cad_in.append(ANCHOR_NAMES.index(name))
        img_in.append(j)
        matched_px.append(pts[j])
    if len(cad_in) < 2:
        return {"error": "fewer than 2 visible anchors"}
    cad_in, img_in = np.array(cad_in), np.array(img_in)
    cad_pts = np.array([[0.0, 0.0] if i < 0 else CAD_PTS[i] for i in cad_in])
    tr = solve_transform(cad_pts, pts[img_in], cam)
    mode = {"H": "homography + distortion", "A": "affine (coarse)", "R": "similarity (coarse)"}[tr[0]]
    center_pred = predict(tr, np.array([[0.0, 0.0]]), cam)[0]
    tip_cands = [c for c in cands if 20 <= c[0] <= 120
                 and np.linalg.norm(c[1] - center_pred) < 130]
    if not tip_cands:
        return {"error": "pen tip not found", "anchors": len(cad_in), "mode": mode}
    tip_px = min(tip_cands, key=lambda c: c[0])[1]
    tip_cad = to_cad(tr, tip_px, cam)
    return {"anchors": len(cad_in), "mode": mode, "k1": tr[2] if tr[0] == "H" else 0.0,
            "tip_cad": tip_cad, "center_pred": center_pred,
            "used": [ANCHOR_NAMES[i] for i in cad_in],
            "matched_px": np.array(matched_px), "transform": tr, "cands": cands}


# ---------- visualization ----------
def draw_circle(img, x, y, r, color, width=2):
    H, W = img.shape[:2]
    yy, xx = np.mgrid[max(0, int(y - r - 2)):min(H, int(y + r + 3)),
                      max(0, int(x - r - 2)):min(W, int(x + r + 3))]
    d = np.hypot(xx - x, yy - y)
    ring = (np.abs(d - r) <= width / 2)
    img[max(0, int(y - r - 2)):min(H, int(y + r + 3)),
        max(0, int(x - r - 2)):min(W, int(x + r + 3))][ring] = color


def draw_cross(img, x, y, r, color, width=2):
    H, W = img.shape[:2]
    x, y = int(round(x)), int(round(y))
    img[max(0, y - width):min(H, y + width + 1), max(0, x - r):min(W, x + r + 1)] = color
    img[max(0, y - r):min(H, y + r + 1), max(0, x - width):min(W, x + width + 1)] = color


def rectify_view(photo, H, k1, cam, S=520):
    cx, cy, f, _ = cam
    half = 55.0
    yy, xx = np.mgrid[0:S, 0:S]
    cad_x = (xx + 0.5) / S * (2 * half) - half
    cad_y = half - (yy + 0.5) / S * (2 * half)
    p = apply_H(H, np.column_stack((cad_x.ravel(), cad_y.ravel()))).reshape(S, S, 2)
    u, v = distort((p[:, :, 0] - cx) / f, (p[:, :, 1] - cy) / f, k1)
    u, v = u * f + cx, v * f + cy
    x0 = np.clip(np.rint(u).astype(int), 0, photo.shape[1] - 1)
    y0 = np.clip(np.rint(v).astype(int), 0, photo.shape[0] - 1)
    return photo[y0, x0]


def _draw_text(img, x, y, text, color=(255, 255, 255), scale=1):
    """Minimal 5x7 bitmap font for ASCII labels."""
    FONT = {
        'A': ["01110","10001","10001","11111","10001","10001","10001"],
        'B': ["11110","10001","10001","11110","10001","10001","11110"],
        'C': ["01111","10000","10000","10000","10000","10000","01111"],
        'D': ["11110","10001","10001","10001","10001","10001","11110"],
        'E': ["11111","10000","10000","11110","10000","10000","11111"],
        'F': ["11111","10000","10000","11110","10000","10000","10000"],
        'G': ["01111","10000","10000","10111","10001","10001","01111"],
        'H': ["10001","10001","10001","11111","10001","10001","10001"],
        'I': ["11111","00100","00100","00100","00100","00100","11111"],
        'K': ["10001","10010","10100","11000","10100","10010","10001"],
        'L': ["10000","10000","10000","10000","10000","10000","11111"],
        'M': ["10001","11011","10101","10101","10001","10001","10001"],
        'N': ["10001","11001","10101","10011","10001","10001","10001"],
        'O': ["01110","10001","10001","10001","10001","10001","01110"],
        'P': ["11110","10001","10001","11110","10000","10000","10000"],
        'R': ["11110","10001","10001","11110","10100","10010","10001"],
        'S': ["01111","10000","10000","01110","00001","00001","11110"],
        'T': ["11111","00100","00100","00100","00100","00100","00100"],
        'U': ["10001","10001","10001","10001","10001","10001","01110"],
        'V': ["10001","10001","10001","10001","10001","01010","00100"],
        'W': ["10001","10001","10001","10101","10101","11011","10001"],
        'X': ["10001","10001","01010","00100","01010","10001","10001"],
        'Y': ["10001","10001","01010","00100","00100","00100","00100"],
        'Z': ["11111","00001","00010","00100","01000","10000","11111"],
        '0': ["01110","10011","10101","10101","11001","10001","01110"],
        '1': ["00100","01100","00100","00100","00100","00100","01110"],
        '2': ["01110","10001","00001","00010","00100","01000","11111"],
        '3': ["11110","00001","00001","01110","00001","00001","11110"],
        '4': ["00010","00110","01010","10010","11111","00010","00010"],
        '5': ["11111","10000","11110","00001","00001","10001","01110"],
        '6': ["01110","10000","11110","10001","10001","10001","01110"],
        '7': ["11111","00001","00010","00100","01000","01000","01000"],
        '8': ["01110","10001","10001","01110","10001","10001","01110"],
        '9': ["01110","10001","10001","01111","00001","00001","01110"],
        '+': ["00000","00100","00100","11111","00100","00100","00000"],
        '-': ["00000","00000","00000","11111","00000","00000","00000"],
        '.': ["00000","00000","00000","00000","00000","01100","01100"],
        '=': ["00000","00000","11111","00000","11111","00000","00000"],
        ':': ["00000","01100","01100","00000","01100","01100","00000"],
        '/': ["00001","00010","00010","00100","01000","01000","10000"],
        '(': ["00010","00100","01000","01000","01000","00100","00010"],
        ')': ["01000","00100","00010","00010","00010","00100","01000"],
        ',': ["00000","00000","00000","00000","01100","01100","01000"],
        ' ': ["00000"] * 7,
    }
    H, W = img.shape[:2]
    for ch in text.upper():
        g = FONT.get(ch, FONT[' '])
        for r, row in enumerate(g):
            for c, bit in enumerate(row):
                if bit == '1':
                    y0, y1 = y + r * scale, y + (r + 1) * scale
                    x0, x1 = x + c * scale, x + (c + 1) * scale
                    if 0 <= y0 < H and 0 <= x0 < W:
                        img[y0:y1, x0:x1] = color
        x += 6 * scale


def run_scene(scene, visible_names, W=1000, H=760):
    photo, H_true, cam = make_photo(scene, W, H, seed=scene["seed"])
    rec = recognize(photo, cam, H_true, scene["k1"], visible_names)
    vis = np.dstack((photo, photo, photo))
    if "error" in rec:
        return vis, None, rec, scene
    for p in rec["matched_px"]:
        draw_circle(vis, p[0], p[1], 16, (40, 230, 120), 2)
    draw_cross(vis, rec["center_pred"][0], rec["center_pred"][1], 14, (30, 220, 230), 2)
    # rectified top view with true/found tip
    tr = rec["transform"]
    rect = rectify_view(photo, tr[1], tr[2], cam) if tr[0] == "H" else None
    if tr[0] == "A":
        rect = rectify_view(photo, tr[1], 0.0, cam)
    if rect is None:
        rect = np.full((520, 520), 120, np.uint8)
    rect_rgb = np.dstack((rect, rect, rect))
    S = 520
    half = 55.0
    def cad2px(x, y):
        return ((x + half) / (2 * half) * S, (half - y) / (2 * half) * S)
    ox, oy = cad2px(0, 0)
    draw_circle(rect_rgb, ox, oy, 3.0 / (2 * half) * S, (30, 220, 230), 2)
    tx, ty = cad2px(*scene["tip"])
    draw_circle(rect_rgb, tx, ty, 6, (255, 140, 40), 2)
    fx, fy = cad2px(*rec["tip_cad"])
    draw_cross(rect_rgb, fx, fy, 10, (255, 60, 60), 2)
    return vis, rect_rgb, rec, scene


def main():
    # per-anchor occlusion boxes (finger/toolhead covering specific markers)
    OCC = {
        "top_left": (240, 130, 345, 235), "top_right": (615, 150, 725, 255),
        "top": (430, 115, 540, 220), "left": (215, 300, 325, 405),
        "bottom_left": (270, 505, 385, 615), "bottom": (510, 535, 620, 640),
        "right": (690, 310, 795, 415), "bottom_right": (705, 490, 815, 595),
    }
    def occ(*names):
        return [OCC[n] for n in names]
    scenes = [
        {"name": "8 anchors (full)", "label": "8 ANCHORS + DISTORTION",
         "k1": -0.12, "yaw": 0.22, "tilt": 0.18, "occlude": [],
         "tip": (8.0, -5.0), "seed": 1, "visible": list(ANCHOR_NAMES)},
        {"name": "4 anchors (half occluded)", "label": "4 ANCHORS (HALF OCCLUDED)",
         "k1": -0.12, "yaw": 0.22, "tilt": 0.18,
         "occlude": occ("top_left", "top_right", "top", "left"),
         "tip": (8.0, -5.0), "seed": 2,
         "visible": ["bottom_left", "bottom_right", "bottom", "right"]},
        {"name": "2 anchors (coarse)", "label": "2 ANCHORS (COARSE)",
         "k1": -0.12, "yaw": 0.22, "tilt": 0.18,
         "occlude": occ("top_left", "top_right", "top", "left",
                        "bottom_left", "bottom"),
         "tip": (8.0, -5.0), "seed": 3,
         "visible": ["bottom_right", "right"]},
    ]
    panels = []
    for sc in scenes:
        vis, rect_rgb, rec, _ = run_scene(sc, sc["visible"])
        # info strip under each panel
        info = np.full((90, 1000, 3), 30, np.uint8)
        _draw_text(info, 10, 8, sc["label"], (255, 230, 120), 2)
        if "error" in rec:
            _draw_text(info, 10, 40, "ERROR: " + rec["error"][:40], (255, 90, 90), 2)
            print(sc["name"], "ERROR", rec["error"])
        else:
            dx, dy = rec["tip_cad"]
            ex, ey = dx - sc["tip"][0], dy - sc["tip"][1]
            line1 = f"N={rec['anchors']} K1={rec['k1']:+.3f} DX={dx:+.2f} DY={dy:+.2f}"
            line2 = f"TRUE=(+8.00,-5.00) ERR=({ex:+.2f},{ey:+.2f})MM"
            _draw_text(info, 10, 36, line1, (120, 240, 180), 2)
            _draw_text(info, 10, 60, line2, (255, 180, 120), 2)
            print(f"{sc['name']}: anchors={rec['anchors']} mode={rec['mode']} "
                  f"k1={rec['k1']:.3f} dX={dx:+.2f} dY={dy:+.2f} err=({ex:+.2f},{ey:+.2f})mm")
        panels.append((vis, rect_rgb, info))
    # assemble: left column = photo+info, right column = rectified
    PW, PH = 1000, 760
    out = np.full((3 * (PH + 90), PW + 520, 3), 20, np.uint8)
    for i, (vis, rect_rgb, info) in enumerate(panels):
        y = i * (PH + 90)
        out[y:y + PH, 0:PW] = vis
        out[y + PH:y + PH + 90, 0:PW] = info
        if rect_rgb is not None:
            out[y:y + 520, PW:PW + 520] = rect_rgb
    path = ROOT / "proto_result.png"
    save_png(out, path)
    print("saved", path)


if __name__ == "__main__":
    main()
