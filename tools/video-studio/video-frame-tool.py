#!/usr/bin/env python3
"""
把视频裁剪成 60fps 逐帧 PNG，并生成带时间戳的对照表。

用法：
  python3 tools/video-studio/video-frame-tool.py <视频> --start 1.0 --duration 0.8 \
      --out .scratch/frames/current --fps 60

可选：
  --end 1.8              用绝对结束时间代替 --duration
  --crop 276,150,1200,1000  裁剪源视频区域（x,y,w,h）
  --scale 876:-1         抽帧后缩放，-1 表示等比
  --cols 10 --thumb 220  对照表列数 / 单帧缩略宽度
  --no-sheet             不生成对照表

依赖：ffmpeg（已安装）；Pillow 仅用于对照表，缺失不影响抽帧。
"""

from __future__ import annotations

import argparse
import csv
import re
import shutil
import subprocess
import sys
from pathlib import Path


def normalize_path(raw: object) -> Path:
    """Finder/浏览器「拷贝路径」常带首尾单引号；粘进来直接能用。"""
    s = "" if raw is None else str(raw).strip()
    if len(s) >= 2 and s[0] == s[-1] and s[0] in ("'", '"'):
        s = s[1:-1].strip()
    return Path(s.replace("\\ ", " ")).expanduser().resolve()


def parse_crop(value: str | None) -> tuple[int, int, int, int] | None:
    if not value:
        return None
    nums = [int(n.strip()) for n in re.split(r"[,\s]+", value.strip()) if n.strip()]
    if len(nums) != 4:
        raise SystemExit("--crop 需要四个数：x,y,w,h")
    x, y, w, h = nums
    if w <= 0 or h <= 0:
        raise SystemExit("裁剪宽高必须为正数")
    return x, y, w, h


def build_filter(fps: float, crop: tuple[int, int, int, int] | None, scale: str | None) -> str:
    parts: list[str] = []
    if crop is not None:
        x, y, w, h = crop
        parts.append(f"crop={w}:{h}:{x}:{y}")
    parts.append(f"fps={fps:g}")
    if scale:
        parts.append(f"scale={scale}")
    return ",".join(parts)


def make_sheet(out: Path, start: float, fps: float, cols: int, thumb_w: int) -> Path | None:
    try:
        from PIL import Image, ImageDraw
    except Exception:
        print("[warn] 没装 Pillow，跳过对照表；PNG 帧已经生成。", file=sys.stderr)
        return None

    files = sorted(out.glob("f-*.png"))
    if not files:
        return None

    thumb_h = max(60, int(thumb_w * 9 / 16))
    rows = (len(files) + cols - 1) // cols
    sheet = Image.new("RGB", (thumb_w * cols, (thumb_h + 20) * rows), "black")
    draw = ImageDraw.Draw(sheet)

    for i, f in enumerate(files):
        im = Image.open(f).convert("RGB")
        im.thumbnail((thumb_w, thumb_h))
        x = (i % cols) * thumb_w
        y = (i // cols) * (thumb_h + 20)
        sheet.paste(im, (x + (thumb_w - im.width) // 2, y + 20))
        draw.text((x + 4, y + 3), f"{i:04d}  {start + i / fps:.3f}s", fill=(255, 235, 90))

    sheet_path = out / "contact-sheet.png"
    sheet.save(sheet_path)
    return sheet_path


def main() -> None:
    ap = argparse.ArgumentParser(description="视频裁剪 + 60fps 逐帧切片")
    ap.add_argument("video", type=Path, help="输入视频")
    ap.add_argument("--start", type=float, default=0.0, help="起点秒数（默认 0）")
    ap.add_argument("--duration", type=float, help="截取时长秒数")
    ap.add_argument("--end", type=float, help="绝对结束秒数（与 --duration 二选一）")
    ap.add_argument("--fps", type=float, default=60.0, help="抽帧率，默认 60")
    ap.add_argument("--crop", help="裁剪源视频区域：x,y,w,h")
    ap.add_argument("--scale", help="抽帧后缩放，例如 876:-1")
    ap.add_argument("--out", type=Path, help="输出目录；默认 .scratch/frames/<视频名>")
    ap.add_argument("--cols", type=int, default=10, help="对照表列数")
    ap.add_argument("--thumb", type=int, default=220, help="对照表单帧缩略宽度")
    ap.add_argument("--no-sheet", action="store_true", help="不生成对照表")
    args = ap.parse_args()

    if shutil.which("ffmpeg") is None:
        raise SystemExit("找不到 ffmpeg")

    video = normalize_path(args.video)
    if not video.is_file():
        raise SystemExit(f"视频不存在：{video}")

    if args.duration is None and args.end is None:
        raise SystemExit("必须给 --duration 或 --end，避免误把整段视频切成几千帧")
    duration = args.duration
    if duration is None and args.end is not None:
        duration = args.end - args.start
    if duration is None or duration <= 0:
        raise SystemExit("时长必须为正数")

    crop = parse_crop(args.crop)
    out = (args.out or Path(".scratch/frames") / video.stem).expanduser().resolve()
    out.mkdir(parents=True, exist_ok=True)

    vf = build_filter(args.fps, crop, args.scale)
    cmd = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-i", str(video),
        "-ss", f"{args.start:g}",
        "-t", f"{duration:g}",
        "-vf", vf,
        "-start_number", "0",
        str(out / "f-%04d.png"),
    ]

    print("[run]", " ".join(cmd))
    subprocess.run(cmd, check=True)

    files = sorted(out.glob("f-*.png"))
    with (out / "frames.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["frame", "time_s", "file"])
        for i, f in enumerate(files):
            w.writerow([i, f"{args.start + i / args.fps:.4f}", f.name])

    sheet = None if args.no_sheet else make_sheet(out, args.start, args.fps, args.cols, args.thumb)
    print(f"[ok] {len(files)} 帧 → {out}")
    if sheet is not None:
        print(f"[ok] 对照表 → {sheet}")
    print(f"[ok] 帧清单 → {out / 'frames.csv'}")


if __name__ == "__main__":
    main()
