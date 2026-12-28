"""Render a local example, or run the complete detector without a GUI or camera."""
import argparse
from pathlib import Path

import cv2
import numpy as np

from plate import boundaries, circle, load_spec, outline
from xy_calibrate import DetectionError, PPM, calibrate, transform


# Known image corners in TL, TR, BR, BL order. These are pixels, not marker coordinates.
FRONT = [[120, 120], [1160, 120], [1160, 1160], [120, 1160]]
TILT = [[241, 192], [1031, 89], [1190, 1060], [81, 1130]]
SIDE = [[87, 291], [1113, 72], [1052, 1187], [175, 968]]
EXAMPLE = (1.25, -0.75)


def render(spec, quad, tip, *, angle=0, invert=False, defect=None, shift=(0, 0), shaft=False):
    """Project vector outlines directly to the camera, independently of the fit."""
    board = next(boundaries(spec))[::-1]
    matrix = cv2.getPerspectiveTransform(np.float32(board), np.float32(np.roll(quad, angle, axis=0)))
    frame = np.full((1280, 1280), 32, np.uint8)

    def draw(points, color, center=(0, 0)):
        coords = np.float32(points) + np.float32(center)
        photo = cv2.perspectiveTransform(coords[:, None, :], matrix)
        cv2.fillPoly(frame, [np.rint(photo * 16).astype(np.int32)], color, cv2.LINE_AA, shift=4)

    draw(board, 222)
    for marker in spec["markers"]:
        shape = marker
        if marker["type"] == "triangle":
            if defect == "missing":
                continue
            if defect == "duplicate":
                shape = next(m for m in spec["markers"] if m["type"] == "square")
        notch = not (defect == "no_notch" and marker["type"] == "circle")
        profile = outline(spec, shape, notched=notch)
        if defect == "wrong_notch" and marker["type"] == "square":
            profile = [(-y, x) for x, y in profile]
        draw(profile, 32, marker["center"])
    hole = spec["center_hole"]
    center = np.array(hole["center"]) + shift
    if defect != "hidden":
        radius = hole["diameter"]/2
        draw(circle(radius * 1.3 if defect == "wrong_bore" else radius), 32, center)
    actual = center + tip
    if shaft:
        draw([(-0.65, 0), (0.65, 0), (0.65, 28), (-0.65, 28)], 138, actual)
    draw(circle(0.48), 250, actual)
    draw(circle(0.22), 5, actual)
    if invert:
        frame = 255 - frame
    if defect == "mirror":
        frame = cv2.flip(frame, 1)
    frame = cv2.GaussianBlur(frame, (5, 5), 1.1)
    noise = np.random.default_rng(17).normal(0, 2, frame.shape)
    frame = np.clip(frame + noise, 0, 255).astype(np.uint8)
    return cv2.cvtColor(frame, cv2.COLOR_GRAY2BGR), matrix, center, actual


def check(spec):
    cases = [
        ("front", FRONT, (0, 0), {}),
        ("tilt", TILT, EXAMPLE, {"shaft": True}),
        ("90", SIDE, (-3, 4), {"angle": 1}),
        ("180", TILT, (-1, -1), {"angle": 2, "invert": True}),
        ("270", FRONT, (4, 3), {"angle": 3}),
        ("shifted bore", SIDE, (0.75, -1.25), {"shift": (0.42, -0.31)}),
    ]
    for name, quad, delta, options in cases:
        frame, camera, origin, tip = render(spec, quad, delta, **options)
        # Test the compressed image. Supply a simulated click from the known
        # camera projection, without using the estimated hole center.
        ok, data = cv2.imencode(".jpg", frame, [cv2.IMWRITE_JPEG_QUALITY, 90])
        if not ok:
            raise RuntimeError("无法编码 JPG")
        result = calibrate(cv2.imdecode(data, cv2.IMREAD_COLOR), spec)
        pixels = transform(result.photo_to_view, transform(camera, [origin, tip]))
        got = result.measure(pixels[1])
        dx, dy = delta
        error = max(abs(a - b) for a, b in zip(got, (dx, dy, -dx, -dy)))
        center_error = np.linalg.norm(pixels[0] - result.center) / PPM
        dist_error = abs(np.linalg.norm(got[:2]) - np.hypot(dx, dy))
        print(f"{name:14s}  dX {got[0]:+.3f}  dY {got[1]:+.3f}  "
              f"分量误差 {error:.3f}  圆心误差 {center_error:.3f}  距离误差 {dist_error:.3f} mm")
        if not max(error, center_error, dist_error) <= 0.15:
            raise AssertionError(f"{name} 超过合成测试容差 0.15 mm")

    clean = render(spec, FRONT, EXAMPLE)[0]
    bad = {defect: render(spec, TILT, EXAMPLE, defect=defect)[0]
           for defect in ("missing", "duplicate", "no_notch", "wrong_notch",
                          "wrong_bore", "hidden", "mirror")}
    bad["blank"] = np.zeros_like(clean)
    bad["two boards"] = np.hstack([clean, clean])
    for name, image in bad.items():
        try:
            calibrate(image, spec)
        except DetectionError as exc:
            print(f"{name:14s}  已拒绝 · {exc}")
        else:
            raise AssertionError(f"{name} 应停止测量")
    print(f"通过 {len(cases)} 组精度测试和 {len(bad)} 组拒识测试")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="在内存中验证精度和拒识")
    args = parser.parse_args()
    spec = load_spec()
    if args.check:
        check(spec)
        return
    image = render(spec, TILT, EXAMPLE, shaft=True)[0]
    path = Path(__file__).resolve().with_name("sample.png")
    ok, data = cv2.imencode(".png", image)
    if not ok:
        raise RuntimeError("无法编码 PNG")
    data.tofile(path)
    dx, dy = EXAMPLE
    print(f"{path}\n点击白环内黑点。预期偏差 ({dx:+.2f}, {dy:+.2f}) mm，"
          f"补偿 ({-dx:+.2f}, {-dy:+.2f}) mm")


if __name__ == "__main__":
    main()
