#!/usr/bin/env python3
"""
本地可视化视频切片台。

启动：
  python3 tools/video-studio/video-frame-studio.py --port 8765

浏览器里：
  1. A 路必填；B 路可选（勾选「启用 B 路对照」才出现）
  2. 每路写 label / note（默认 A=HTML、B=真代码）
  3. 每路分别裁「展开」和「收起」两段：播放头设起止，或在画面上拖裁剪框
  4. 裁剪目标按钮决定拖框落在展开还是收起；−1/+1 支持长按连续走帧
  5. 点「开始抽帧」→ 单路抽两段 / 双路抽四段，自动生成展开/收起逐帧对照表

自动采集：
  - 顺序：先启动 App，再在小工具里点「开始自动采集」；
  - 工具会先把 App 置顶，改到内容宽高，再按真实窗口位置自动录屏；
  - HTML 由小工具以固定内容视口打开试验台，只抓页面内容，不含浏览器边框；
  - 两边都靠 `?capture=1` 打 marker，自动对齐；
  - 一次可多点几轮，按 start/end 顺序分成多组，最后在页面下拉里选组；
  - 每段都给逐帧 PNG、对照表、可播放 `clip.mp4`；前留帧 / 后留帧可调；
  -  App URL 示例：`?capture=1&capturePort=8765&label=真代码 · 当前实现`。

只监听 127.0.0.1；ffmpeg 在后台执行，输出在 .scratch/video-studio/。
"""

from __future__ import annotations

import argparse
import json
import mimetypes
import re
import shutil
import subprocess
import threading
from concurrent.futures import ThreadPoolExecutor
import time
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, quote, unquote, urlparse

ROOT = Path(__file__).resolve().parent.parent.parent
STUDIO = ROOT / ".scratch" / "video-studio"


def clean_path_text(raw: object) -> str:
    """Finder/浏览器「拷贝路径」常带首尾单引号；粘进来直接能用。"""
    s = "" if raw is None else str(raw).strip()
    if len(s) >= 2 and s[0] == s[-1] and s[0] in ("'", '"'):
        s = s[1:-1].strip()
    return s


def normalize_path(raw: object) -> Path:
    s = clean_path_text(raw).replace("\\ ", " ")
    return Path(s).expanduser().resolve()


def ffprobe(path: Path) -> dict:
    cmd = [
        "ffprobe", "-v", "error", "-select_streams", "v:0",
        "-show_entries", "stream=width,height,r_frame_rate,nb_frames:format=duration",
        "-of", "json", str(path),
    ]
    out = subprocess.check_output(cmd, text=True)
    data = json.loads(out)
    stream = (data.get("streams") or [{}])[0]
    raw_fps = stream.get("r_frame_rate") or "60/1"
    try:
        a, b = raw_fps.split("/")
        fps = float(a) / float(b) if float(b) else 60.0
    except Exception:
        fps = 60.0
    duration = stream.get("duration") or (data.get("format") or {}).get("duration") or 0
    return {
        "width": int(stream.get("width") or 0),
        "height": int(stream.get("height") or 0),
        "fps": round(fps, 3),
        "nbFrames": stream.get("nb_frames") or "",
        "duration": float(duration or 0),
    }


def safe_job_name(name: str) -> str:
    return re.sub(r"[^0-9A-Za-z\u4e00-\u9fff_-]+", "_", name).strip("_") or "video"


def make_sheet(out: Path, start: float, fps: float, cols: int = 10, thumb_w: int = 220) -> Path | None:
    try:
        from PIL import Image, ImageDraw
    except Exception:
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
    path = out / "contact-sheet.png"
    sheet.save(path)
    return path


def extract(params: dict, *, job: str | None = None, subdir: str | None = None) -> dict:
    video = normalize_path(params.get("path"))
    if not video.is_file():
        raise RuntimeError(f"视频不存在：{video}")

    start = float(params.get("start", 0))
    duration = float(params.get("duration", 0))
    fps = float(params.get("fps", 60) or 60)
    if duration <= 0:
        raise RuntimeError("时长必须大于 0")

    crop = params.get("crop") or {}
    cw = int(crop.get("w", 0) or 0)
    ch = int(crop.get("h", 0) or 0)
    scale = str(params.get("scale", "") or "").strip()

    if job is None:
        job = f"{safe_job_name(video.stem)}-{time.strftime('%H%M%S')}"
    out = STUDIO / job
    if subdir:
        out = out / subdir
    out.mkdir(parents=True, exist_ok=True)

    vf = []
    if cw > 0 and ch > 0:
        vf.append(f"crop={cw}:{ch}:{int(crop.get('x', 0))}:{int(crop.get('y', 0))}")
    vf.append(f"fps={fps:g}")
    if scale:
        vf.append(f"scale={scale}")

    cmd = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-i", str(video),
        "-ss", f"{start:g}",
        "-t", f"{duration:g}",
        "-vf", ",".join(vf),
        "-start_number", "0",
        str(out / "f-%04d.png"),
    ]
    subprocess.run(cmd, check=True)

    files = sorted(out.glob("f-*.png"))
    sheet = make_sheet(out, start, fps)
    prefix = f"{job}/{subdir}" if subdir else job
    frames = [
        {
            "index": i,
            "time": round(start + i / fps, 4),
            "url": f"/frames/{prefix}/{f.name}",
        }
        for i, f in enumerate(files)
    ]
    (out / "params.json").write_text(json.dumps(params, ensure_ascii=False, indent=2), encoding="utf-8")
    return {
        "job": job,
        "subdir": subdir,
        "count": len(frames),
        "frames": frames,
        "sheet": f"/frames/{prefix}/contact-sheet.png" if sheet is not None else None,
        "command": " ".join(cmd),
    }


def make_compare_sheet(
    job: str,
    action: str,
    rows: list[dict],
    cols: int = 10,
    thumb_w: int = 190,
) -> Path | None:
    try:
        from PIL import Image, ImageDraw
    except Exception:
        return None
    if not rows:
        return None

    label_h = 24
    thumb_h = max(60, int(thumb_w * 9 / 16))
    max_frames = max(len(r["frames"]) for r in rows)
    if max_frames <= 0:
        return None
    blocks = (max_frames + cols - 1) // cols
    block_h = len(rows) * (thumb_h + label_h) + 8

    sheet = Image.new("RGB", (thumb_w * cols, blocks * block_h), "black")
    draw = ImageDraw.Draw(sheet)

    for block in range(blocks):
        for row_i, row in enumerate(rows):
            y0 = block * block_h + row_i * (thumb_h + label_h)
            caption = f"{row['label']}  {row['note']}".strip()
            draw.text((4, y0 + 4), caption, fill=(255, 235, 90))
            frames = row["frames"]
            for col in range(cols):
                idx = block * cols + col
                x = col * thumb_w
                if idx >= len(frames):
                    continue
                f = row["dir"] / f"f-{idx:04d}.png"
                if not f.is_file():
                    continue
                im = Image.open(f).convert("RGB")
                im.thumbnail((thumb_w, thumb_h))
                sheet.paste(im, (x + (thumb_w - im.width) // 2, y0 + label_h))
                draw.text((x + 3, y0 + label_h + 2), f"#{idx:03d}", fill=(255, 235, 90))

    path = STUDIO / job / f"compare-{action}.png"
    sheet.save(path)
    return path


def extract_compare(config: dict) -> dict:
    fps = float(config.get("fps", 60) or 60)
    slots = list(config.get("slots") or [])[:2]
    if len(slots) not in (1, 2):
        raise RuntimeError("至少给一路视频，最多两路")

    job = f"compare-{time.strftime('%H%M%S')}"
    results: dict[str, dict] = {}

    for i, slot in enumerate(slots):
        key = str(slot.get("key") or chr(65 + i)).upper()
        label = str(slot.get("label") or key)
        note = str(slot.get("note") or "")
        for action in ("expand", "collapse"):
            seg = (slot.get("actions") or {}).get(action) or {}
            start = float(seg.get("start", 0) or 0)
            end = float(seg.get("end", 0) or 0)
            duration = end - start
            if duration <= 0:
                raise RuntimeError(f"{key} {action} 的终点必须晚于起点")
            params = {
                "path": slot.get("path"),
                "start": start,
                "duration": duration,
                "fps": fps,
                "scale": str(seg.get("scale", "") or ""),
                "crop": seg.get("crop") or None,
            }
            subdir = f"{key}-{action}"
            res = extract(params, job=job, subdir=subdir)
            res.update({"key": key, "label": label, "note": note, "start": start, "end": end})
            results[subdir] = res

    sheets: dict[str, str | None] = {}
    for action in ("expand", "collapse"):
        rows = []
        for slot in slots:
            key = str(slot.get("key") or "").upper() or "A"
            subdir = f"{key}-{action}"
            res = results[subdir]
            rows.append({
                "label": f"{res['label']} · {action}",
                "note": res["note"],
                "dir": STUDIO / job / subdir,
                "frames": res["frames"],
            })
        sheet = make_compare_sheet(job, action, rows)
        sheets[action] = f"/frames/{job}/compare-{action}.png" if sheet is not None else None

    manifest = {"job": job, "fps": fps, "slots": slots, "results": results, "sheets": sheets}
    (STUDIO / job / "compare.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return {"ok": True, **manifest}


CAPTURE: dict = {
    "active": False,
    "job": None,
    "dir": None,
    "mode": None,
    "proc": None,
    "manifest": None,
    "video": None,
    "startWall": 0.0,
    "markers": [],
    "config": {},
    "building": False,
    "progress": 0.0,
    "progressText": "",
    "result": None,
    "error": None,
}


def stop_capture_process() -> None:
    proc = CAPTURE.get("proc")
    if proc is None:
        return
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=2)
    CAPTURE["proc"] = None


def build_frames_from_manifest(
    manifest: Path,
    frame_dir: Path,
    start: float,
    end: float,
    out: Path,
    fps: float,
    pre: float = 0.0,
    post: float = 0.0,
) -> dict:
    """HTML 模式：从 ffmpeg 原始像素帧里按 mtime 墙钟切一段，重排成 f-0000.png。"""
    try:
        from PIL import Image
    except Exception as e:
        raise RuntimeError("缺少 Pillow，无法整理 HTML 帧") from e

    entries = []
    if manifest.is_file():
        for line in manifest.read_text(encoding="utf-8").splitlines():
            try:
                row = json.loads(line)
                ts = float(row["ts"])
                name = str(row["file"])
                if (frame_dir / name).is_file():
                    entries.append((ts, name))
            except Exception:
                continue
    entries.sort(key=lambda x: x[0])
    selected = [e for e in entries if start - pre <= e[0] <= end + post]
    out.mkdir(parents=True, exist_ok=True)
    for i, (_ts, name) in enumerate(selected):
        with Image.open(frame_dir / name) as im:
            im.convert("RGB").save(out / f"f-{i:04d}.png")

    files = sorted(out.glob("f-*.png"))
    sheet = make_sheet(out, start, fps)
    frames = [
        {"index": i, "time": round(start + i / fps, 4), "url": f"/frames/{out.parent.name}/{out.name}/f-{i:04d}.png"}
        for i in range(len(files))
    ]
    return {"count": len(files), "frames": frames, "sheet": sheet is not None}


def write_timecode_sidecar(out: Path, segment_start_wall: float, fps: float, click_wall: float) -> Path:
    """
    只写 sidecar，不改图片像素。

    页面/HUD 已经显示时间码；工具不在帧上烧任何东西，避免二次渲染和污染原始画面。
    sidecar 仅用于逐帧查看器显示 index / wall / delta。
    """
    files = sorted(out.glob("f-*.png"))
    rows = []
    for i, _f in enumerate(files):
        wall = segment_start_wall + i / fps
        sec = int(wall)
        us = int(round((wall - sec) * 1_000_000))
        ms = us // 1000
        delta_ms = round((wall - click_wall) * 1000, 3)
        rows.append({
            "index": i,
            "wall": wall,
            "time": time.strftime("%H:%M:%S", time.localtime(wall)) + f".{ms:03d}.{us % 1000:03d}",
            "deltaFromClickMs": delta_ms,
        })
    path = out / "timecodes.jsonl"
    path.write_text(
        "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows),
        encoding="utf-8",
    )
    return path


def attach_timecodes(out: Path, frames: list[dict]) -> None:
    """把 sidecar 的 wall/delta 挂回帧列表，页面逐帧查看时能显示。"""
    path = out / "timecodes.jsonl"
    if not path.is_file():
        return
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        try:
            rows.append(json.loads(line))
        except Exception:
            continue
    for frame, row in zip(frames, rows):
        frame.update({"wall": row.get("wall"), "stamp": row.get("time"), "delta": row.get("deltaFromClickMs")})


def make_preview_video(video: Path, out_dir: Path, fps: float) -> str | None:
    """源录像 ffv1 浏览器播不了；停止后生成一份可拖播放头的 H.264 预览。"""
    if not video.is_file():
        return None
    preview = out_dir / "preview.mp4"
    if preview.is_file():
        return str(preview)
    cmd = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-i", str(video),
        "-c:v", "libx264", "-crf", "18", "-preset", "veryfast", "-pix_fmt", "yuv420p",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
        "-movflags", "+faststart",
        str(preview),
    ]
    try:
        subprocess.run(cmd, check=True)
    except Exception:
        return None
    return str(preview)


def make_clip_video(out: Path, fps: float, job: str, subdir: str) -> str | None:
    """把这一段 PNG 帧编成 mp4，便于直接播放反复看。"""
    files = sorted(out.glob("f-*.png"))
    if not files:
        return None
    clip = out / "clip.mp4"
    cmd = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-framerate", f"{fps:g}",
        "-i", str(out / "f-%04d.png"),
        # 高质量输出：源中间层 ffv1 无损，最终只重编码这一次
        "-c:v", "libx264", "-crf", "6", "-preset", "medium", "-pix_fmt", "yuv420p",
        "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709",
        "-movflags", "+faststart",
        str(clip),
    ]
    subprocess.run(cmd, check=True)
    return f"/frames/{job}/{subdir}/clip.mp4"


def find_marker_pairs(markers: list[dict], label: str, action: str) -> list[tuple[dict, dict]]:
    """按时间顺序配对：click 优先做起点，没有 click 才退回 start。"""
    # 页面 clientWall 和抓帧 ts 同为浏览器/系统墙钟；fetch 到达的 serverWall 会抖，只做兜底。
    ordered = sorted(markers, key=lambda m: float(m.get("clientWall") or m.get("serverWall") or 0))
    pairs: list[tuple[dict, dict]] = []
    pending: dict | None = None
    for m in ordered:
        if m.get("label") != label:
            continue
        event = m.get("event")
        if event == f"{action}.click":
            pending = m
        elif event == f"{action}.start":
            # click 已经记过点；后面的 StrictMode 重复 start 不再覆盖
            if pending is None or pending.get("event") != f"{action}.click":
                pending = m
        elif event == f"{action}.end" and pending is not None:
            marker_time = lambda x: float(x.get("clientWall") or x.get("serverWall") or 0)
            if marker_time(m) > marker_time(pending):
                pairs.append((pending, m))
            pending = None
    return pairs


def osascript(script: str) -> str:
    if shutil.which("osascript") is None:
        raise RuntimeError("找不到 osascript，不能自动置顶 / 改窗口尺寸")
    try:
        out = subprocess.check_output(["osascript", "-e", script], text=True, stderr=subprocess.STDOUT).strip()
    except subprocess.CalledProcessError as e:
        raise RuntimeError(
            "AppleScript 失败：" + (e.output or "").strip() +
            "。需要在 系统设置 → 隐私与安全性 → 辅助功能 里给终端 / CodeBuddy / Python 权限。"
        ) from e
    return out


def osascript_try(script: str) -> bool:
    """尝试一条 AppleScript，失败返回 False，不抛错。"""
    if shutil.which("osascript") is None:
        return False
    try:
        subprocess.run(
            ["osascript", "-e", script],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=5,
        )
        return True
    except Exception:
        return False


def prepare_app_window(cfg: dict, width: int, height: int) -> dict:
    """把 App 置顶、改到指定内容尺寸，并读出真实窗口 bounds（AppleScript 坐标是点）。"""
    app = str(cfg.get("app") or "mkp-support-ease").strip() or "mkp-support-ease"
    app_literal = app.replace("\\", "\\\\").replace('"', '\\"')

    # 先置顶，再改尺寸；顺序反了的话某些 App 会忽略 set size。
    # debug 二进制的进程名是 mkp-support-ease，不是可 tell application 的 App 名。
    activated = (
        osascript_try(f'tell application "System Events" to tell process "{app_literal}" to set frontmost to true')
        or osascript_try(f'tell application "{app_literal}" to activate')
        or osascript_try('tell application "SupportEase" to activate')
    )
    if not activated:
        raise RuntimeError(
            f"找不到/无法置顶进程 {app}。\n"
            "· 先确认 App 已经启动；\n"
            "· 系统设置 → 隐私与安全性 → 辅助功能：给终端 / CodeBuddy / Python 权限；\n"
            "· 工具里的进程名填 System Events 里看到的名字，例如 mkp-support-ease / MKPSupport。"
        )
    time.sleep(0.25)

    set_size = (
        f'tell application "System Events" to tell process "{app_literal}"\n'
        f'  set size of window 1 to {{{width}, {height}}}\n'
        'end tell'
    )
    x_raw = str(cfg.get("winX") or "").strip()
    y_raw = str(cfg.get("winY") or "").strip()
    if x_raw or y_raw:
        # 只给了一个坐标时另一个保持原位
        set_size = (
            f'tell application "System Events" to tell process "{app_literal}"\n'
            + (f'  set position of window 1 to {{{x_raw if x_raw else "item 1 of position of window 1"}, {y_raw if y_raw else "item 2 of position of window 1"}}}\n' if (x_raw or y_raw) else '')
            + f'  set size of window 1 to {{{width}, {height}}}\n'
            + 'end tell'
        )
    osascript(set_size)
    time.sleep(0.35)

    bounds_raw = osascript(
        f'tell application "System Events" to tell process "{app_literal}"\n'
        '  get {position, size} of window 1\n'
        'end tell'
    )
    nums = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", bounds_raw)]
    if len(nums) < 4:
        raise RuntimeError(f"读窗口 bounds 失败：{bounds_raw}")
    x, y, w, h = nums[0], nums[1], nums[2], nums[3]
    return {"app": app, "x": x, "y": y, "w": w, "h": h, "raw": bounds_raw}


def avfoundation_screen_index() -> str:
    """自动找 `Capture screen` 的 avfoundation 设备号；不再写死 1。"""
    try:
        out = subprocess.run(
            ["ffmpeg", "-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            timeout=5,
        ).stderr
    except Exception:
        return "0"
    for line in out.splitlines():
        if "Capture screen" not in line:
            continue
        m = re.search(r"\[(\d+)\]", line)
        if m:
            return m.group(1)
    return "0"


def screen_pixel_scale() -> float:
    """AppleScript 给点，ffmpeg 给像素；用截图宽度 / 桌面点宽推 Retina 倍数。"""
    pixel_w = 0
    point_w = 0

    # 截图像素宽：sips 比 Pillow 更少依赖，且和 screencapture 是同一套坐标
    # screencapture 不接受隐藏文件名，放 /tmp 普通文件名
    tmp = Path("/tmp/mkp-video-studio-screen-scale.png")
    try:
        if shutil.which("screencapture") is not None:
            subprocess.run(["screencapture", "-x", str(tmp)], check=True, timeout=5)
        if shutil.which("sips") is not None:
            out = subprocess.check_output(
                ["sips", "-g", "pixelWidth", str(tmp)], text=True, stderr=subprocess.DEVNULL
            )
            m = re.search(r"pixelWidth:\s*(\d+)", out)
            if m:
                pixel_w = int(m.group(1))
    except Exception:
        pass
    finally:
        try:
            tmp.unlink()
        except Exception:
            pass

    # Finder 桌面点宽
    try:
        out = subprocess.run(
            ["osascript", "-e", 'tell application "Finder" to get bounds of window of desktop'],
            check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            text=True, timeout=5,
        ).stdout
        pts = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", out)]
        if len(pts) >= 4:
            point_w = max(1.0, pts[2] - pts[0])
    except Exception:
        pass

    # 兜底：system_profiler 同时给 UI Looks like / Resolution
    if pixel_w <= 0 or point_w <= 0:
        try:
            out = subprocess.check_output(
                ["system_profiler", "SPDisplaysDataType"], text=True, stderr=subprocess.DEVNULL, timeout=8
            )
            ui = re.search(r"UI Looks like:\s*(\d+)\s*x", out)
            res = re.search(r"Resolution:\s*(\d+)\s*x", out)
            if ui and res and int(ui.group(1)) > 0:
                pixel_w, point_w = int(res.group(1)), int(ui.group(1))
            elif res and "Retina" in out:
                # 没有 UI Looks like 时，Retina 的像素宽通常是逻辑宽两倍；
                # 这里只给一个保守兜底，正常路径靠 screencapture + Finder。
                pixel_w, point_w = int(res.group(1)), max(1, int(res.group(1)) // 2)
        except Exception:
            pass

    if pixel_w > 0 and point_w > 0:
        scale = pixel_w / point_w
        # 只接受常见倍数，避免异常比例把 crop 推向屏幕外
        if scale >= 1.75:
            scale = 2.0
        elif scale >= 1.25:
            scale = 1.5
        else:
            scale = 1.0
        return scale
    return 1.0


def start_capture_process(cfg: dict) -> dict:
    if CAPTURE.get("active"):
        raise RuntimeError("已有采集正在进行")
    job = f"auto-{time.strftime('%Y%m%d-%H%M%S')}"
    out = STUDIO / job
    out.mkdir(parents=True, exist_ok=True)
    mode = str(cfg.get("mode") or "html")
    fps = float(cfg.get("fps", 60) or 60)
    width = int(cfg.get("width", 900) or 900)
    height = int(cfg.get("height", 640) or 640)
    # HTML 和 App 共用同一像素密度，保证对照两边原始尺寸一致
    scale = screen_pixel_scale()
    pixel_w = int(round(width * scale))
    pixel_h = int(round(height * scale))

    if mode == "html":
        url = str(cfg.get("url") or "/island-morph.html")
        if url.startswith("/"):
            url = str(cfg.get("serverUrl") or "http://127.0.0.1:8765").rstrip("/") + url
        label = str(cfg.get("labelA") or "HTML · 试验台")
        server_url = str(cfg.get("serverUrl") or "http://127.0.0.1:8765")
        server_port = urlparse(server_url).port or 8765
        url += ("&" if "?" in url else "?") + "label=" + quote(label, safe="")
        url += "&capturePort=" + str(server_port)
        screen = str(cfg.get("screen") or avfoundation_screen_index())
        cmd = [
            "node", str(ROOT / "tools" / "video-studio" / "capture-html.mjs"),
            url, str(out), str(width), str(height), str(int(fps)), str(scale), screen,
        ]
        proc = subprocess.Popen(cmd, cwd=str(ROOT))
        manifest = None
        video = out / "capture.mkv"
        deadline = time.time() + 15
        while not (out / "ready").is_file():
            if proc.poll() is not None:
                raise RuntimeError("HTML 采集进程提前退出；看 capture-ffmpeg.log")
            if time.time() > deadline:
                stop_capture_process()
                raise RuntimeError("HTML 采集启动超时")
            time.sleep(0.05)
    elif mode == "app":
        # 先置顶 App、改到指定尺寸，再按真实窗口 bounds 算录屏区域
        window = prepare_app_window(cfg, width, height)
        # 整窗录制：包含标题栏胶囊，和 HTML 内容视口同一像素密度。默认不再扣标题栏。
        titlebar = max(0, int(cfg.get("titlebar", 0) or 0))
        crop_x = int(round(float(window["x"]) * scale))
        crop_y = int(round((float(window["y"]) + titlebar) * scale))
        crop_w = int(round(float(window["w"]) * scale))
        crop_h = int(round(max(1.0, float(window["h"]) - titlebar) * scale))
        cfg["_window"] = window
        cfg["_crop"] = {"x": crop_x, "y": crop_y, "w": crop_w, "h": crop_h, "scale": scale}
        (out / "window.json").write_text(json.dumps(cfg["_crop"], ensure_ascii=False, indent=2), encoding="utf-8")
        screen = str(cfg.get("screen") or avfoundation_screen_index())
        video = out / "capture.mkv"
        err_log = out / "capture-ffmpeg.log"
        cmd = [
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
            "-f", "avfoundation", "-framerate", str(int(fps)),
            "-pixel_format", "uyvy422", "-i", f"{screen}:none",
            # 不缩小：crop 出来的就是 Retina 原始像素；HTML 也按同 deviceScaleFactor 抓
            "-vf", f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}",
            # 中间层无损：避免两代有损导致色阶 / 文字边缘糊掉
            "-c:v", "ffv1", "-level", "3", "-coder", "1", "-context", "1", "-g", "1",
            str(video),
        ]
        with err_log.open("wb") as fh:
            proc = subprocess.Popen(cmd, cwd=str(ROOT), stdout=fh, stderr=fh)

        # AVFoundation 第一次授权 / 建采集会话可能要好几秒；只看 0.6 秒会误杀。
        # 这里等到 capture.mkv 出现且开始增长；objc 的 KVO 警告不算失败。
        deadline = time.time() + 8
        ready = False
        last_size = 0
        while time.time() < deadline:
            code = proc.poll()
            if code is not None:
                tail = err_log.read_text(encoding="utf-8", errors="replace")[-800:] if err_log.exists() else ""
                raise RuntimeError(
                    f"ffmpeg 启动即退出（code={code}）。命令：{' '.join(cmd)}\n"
                    f"日志：{err_log}\n{tail}"
                )
            if video.exists():
                size = video.stat().st_size
                if size > 0:
                    ready = True
                    break
                if size > last_size:
                    last_size = size
            time.sleep(0.15)

        if not ready:
            tail = err_log.read_text(encoding="utf-8", errors="replace")[-800:] if err_log.exists() else ""
            raise RuntimeError(
                "ffmpeg 录屏 8 秒内没有写出 capture.mkv。\n"
                f"命令：{' '.join(cmd)}\n日志：{err_log}\n{tail}"
            )
        manifest = None
    else:
        raise RuntimeError(f"未知采集模式：{mode}")

    if mode == "html":
        deadline = time.time() + 15
        while not (out / "ready").is_file():
            if proc.poll() is not None:
                raise RuntimeError("HTML 采集进程提前退出")
            if time.time() > deadline:
                if proc.poll() is None:
                    proc.terminate()
                raise RuntimeError("HTML 采集启动超时")
            time.sleep(0.05)

    capture_start = time.time()
    if mode == "html":
        start_file = out / "video-start.json"
        if start_file.is_file():
            try:
                capture_start = float(json.loads(start_file.read_text(encoding="utf-8"))["ts"])
            except Exception:
                pass

    CAPTURE.update({
        "active": True, "job": job, "dir": out, "mode": mode,
        "proc": proc, "manifest": str(manifest) if manifest else None,
        "video": str(video) if video else None,
        "startWall": capture_start, "markers": [], "config": dict(cfg),
        "building": False, "progress": 0.0, "progressText": "",
        "result": None, "error": None,
    })
    return {
        "ok": True,
        "job": job,
        "mode": mode,
        "scale": scale,
        "pixelW": pixel_w,
        "pixelH": pixel_h,
        "command": " ".join(cmd),
    }


def set_build_progress(value: float, text: str) -> None:
    CAPTURE["progress"] = max(0.0, min(1.0, value))
    CAPTURE["progressText"] = text


def stop_capture() -> dict:
    if CAPTURE.get("building"):
        return {"ok": True, "job": CAPTURE.get("job"), "building": True}
    if not CAPTURE.get("active"):
        raise RuntimeError("没有正在进行的采集")

    stop_capture_process()
    CAPTURE.update({
        "active": False,
        "proc": None,
        "building": True,
        "progress": 0.01,
        "progressText": "正在整理 marker…",
        "result": None,
        "error": None,
    })

    def worker() -> None:
        try:
            set_build_progress(0.04, "正在切段、写索引、生成视频…")
            result = build_auto_compare()
            CAPTURE.update({
                "building": False,
                "progress": 1.0,
                "progressText": "完成",
                "result": result,
            })
        except Exception as e:
            CAPTURE.update({
                "building": False,
                "progress": 1.0,
                "progressText": "失败",
                "error": str(e),
            })

    threading.Thread(target=worker, daemon=True).start()
    return {"ok": True, "job": CAPTURE.get("job"), "building": True}


def build_auto_compare() -> dict:
    cfg = CAPTURE.get("config") or {}
    job = CAPTURE.get("job")
    if not job:
        raise RuntimeError("没有正在进行的采集")
    fps = float(cfg.get("fps", 60) or 60)
    mode = CAPTURE.get("mode")
    labels = [cfg.get("labelA", "HTML · 试验台")]
    if cfg.get("useB", True):
        labels.append(cfg.get("labelB", "真代码 · 当前实现"))

    pre_frames = max(0, int(cfg.get("preFrames", 3) or 0))
    post_frames = max(0, int(cfg.get("postFrames", 3) or 0))
    pre_s, post_s = pre_frames / fps, post_frames / fps
    markers = CAPTURE.get("markers") or []

    pairs: dict[str, list[tuple[dict, dict]]] = {}
    take_count = 1
    for label_index, label in enumerate(labels):
        key = "A" if label_index == 0 else "B"
        for action in ("expand", "collapse"):
            pairs[f"{key}-{action}"] = find_marker_pairs(markers, label, action)
            take_count = max(take_count, len(pairs[f"{key}-{action}"]))

    work_total = max(1, take_count * len(labels) * 2 * 3)
    work_done = 0

    progress_lock = threading.Lock()

    def work(text: str) -> None:
        nonlocal work_done
        with progress_lock:
            work_done += 1
            set_build_progress(0.04 + 0.94 * work_done / work_total, text)

    # 先把所有 (组 × 路 × 动作) 摊平，再并行处理；不再一段一段串行等 ffmpeg。
    segments: list[dict] = []
    for take_index in range(take_count):
        take_no = take_index + 1
        for label_index, label in enumerate(labels):
            key = "A" if label_index == 0 else "B"
            for action in ("expand", "collapse"):
                subdir = f"{key}-{action}-take{take_no:02d}"
                out = STUDIO / job / subdir
                pair_list = pairs[f"{key}-{action}"]
                if take_index >= len(pair_list):
                    segments.append({
                        "take_no": take_no, "key": key, "label": label, "action": action,
                        "subdir": subdir, "out": out, "missing": "这一组缺 marker",
                    })
                    continue
                sm, em = pair_list[take_index]
                start_wall = float(sm.get("clientWall") or sm.get("serverWall") or 0)
                end_wall = float(em.get("clientWall") or em.get("serverWall") or 0)
                if end_wall <= start_wall:
                    segments.append({
                        "take_no": take_no, "key": key, "label": label, "action": action,
                        "subdir": subdir, "out": out, "missing": "marker 时间错误",
                    })
                    continue
                segments.append({
                    "take_no": take_no, "key": key, "label": label, "action": action,
                    "subdir": subdir, "out": out, "start_wall": start_wall, "end_wall": end_wall,
                })

    def process_segment(seg: dict) -> dict:
        take_no, key, action = seg["take_no"], seg["key"], seg["action"]
        out, subdir = seg["out"], seg["subdir"]
        start_wall, end_wall = seg["start_wall"], seg["end_wall"]
        try:
            out.mkdir(parents=True, exist_ok=True)
            work(f"第 {take_no} 组：{key} {action} 抽帧")
            if CAPTURE.get("video") is not None:
                # HTML / App 都是连续视频；按 marker 相对首帧墙钟裁，停止后再切帧。
                res = extract(
                    {
                        "path": str(CAPTURE["video"]),
                        "start": start_wall - float(CAPTURE["startWall"]) - pre_s,
                        "duration": end_wall - start_wall + pre_s + post_s,
                        "fps": fps,
                    },
                    job=job,
                    subdir=subdir,
                )
            else:
                res = build_frames_from_manifest(
                    Path(CAPTURE["manifest"]) if CAPTURE.get("manifest") else STUDIO / job / "manifest.jsonl",
                    STUDIO / job / "frames",
                    start_wall,
                    end_wall,
                    out,
                    fps,
                    pre_s,
                    post_s,
                )
                res["job"] = job
                res["subdir"] = subdir
                res["sheet"] = f"/frames/{job}/{subdir}/contact-sheet.png" if res.get("sheet") else None

            work(f"第 {take_no} 组：{key} {action} 写时间码索引")
            write_timecode_sidecar(out, start_wall - pre_s, fps, start_wall)
            attach_timecodes(out, res.get("frames") or [])
            work(f"第 {take_no} 组：{key} {action} 生成视频")
            clip = make_clip_video(out, fps, job, subdir)
            if clip is not None:
                res["video"] = clip
                res["clipPath"] = str(out / "clip.mp4")
            res.update({"key": key, "label": seg["label"], "start": start_wall, "end": end_wall})
            return {"ok": True, "res": res, "clip": clip}
        except Exception as e:
            return {"ok": False, "error": str(e), "res": {"count": 0, "frames": [], "error": str(e)}}

    valid = [s for s in segments if "missing" not in s]
    completed: dict[int, dict] = {}
    if valid:
        with ThreadPoolExecutor(max_workers=min(6, max(2, len(valid)))) as pool:
            futures = {pool.submit(process_segment, s): i for i, s in enumerate(segments) if "missing" not in s}
            for fut, idx in futures.items():
                completed[idx] = fut.result()

    take_data = {
        n: {"results": {}, "rows": {"expand": [], "collapse": []}, "videos": {}}
        for n in range(1, take_count + 1)
    }
    for idx, seg in enumerate(segments):
        slot = take_data[seg["take_no"]]
        subdir = seg["subdir"]
        if "missing" in seg:
            note = seg["missing"]
            res = {"count": 0, "frames": [], "error": note}
            slot["results"][subdir] = res
            slot["rows"][seg["action"]].append({
                "label": f"{seg['key']} {seg['label']} · {seg['action']}",
                "note": note, "dir": seg["out"], "frames": [],
            })
            continue

        done = completed.get(idx) or {"ok": False, "res": {"count": 0, "frames": [], "error": "未处理"}, "clip": None}
        res = done["res"]
        slot["results"][subdir] = res
        if done.get("clip") is not None:
            slot["videos"][f"{seg['key']}-{seg['action']}"] = done["clip"]
        note = done.get("error") or (
            f"#{seg['take_no']} · {seg['end_wall'] - seg['start_wall']:.3f}s · +{pre_frames}/-{post_frames}帧"
        )
        slot["rows"][seg["action"]].append({
            "label": f"{seg['key']} {seg['label']} · {seg['action']}",
            "note": note, "dir": seg["out"], "frames": res.get("frames") or [],
        })

    takes: list[dict] = []
    for take_no in range(1, take_count + 1):
        slot = take_data[take_no]
        sheets: dict[str, str | None] = {}
        for action in ("expand", "collapse"):
            sheet = make_compare_sheet(job, f"{action}-take{take_no:02d}", slot["rows"][action])
            sheets[action] = f"/frames/{job}/compare-{action}-take{take_no:02d}.png" if sheet is not None else None
        takes.append({
            "index": take_no,
            "label": f"第 {take_no} 组",
            "results": slot["results"],
            "sheets": sheets,
            "videos": slot["videos"],
        })

    first = takes[0] if takes else {"index": 0, "label": "无", "results": {}, "sheets": {}, "videos": {}}
    source_video = CAPTURE.get("video")
    preview_video = make_preview_video(Path(source_video), STUDIO / job, fps) if source_video else None
    manifest = {
        "job": job,
        "mode": mode,
        "fps": fps,
        "config": cfg,
        "markers": markers,
        "captureStartWall": float(CAPTURE.get("startWall") or 0),
        "sourceVideo": preview_video or source_video,
        "takes": takes,
        "results": first["results"],
        "sheets": first["sheets"],
        "videos": first["videos"],
        "preFrames": pre_frames,
        "postFrames": post_frames,
    }
    (STUDIO / job / "compare.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    return {"ok": True, **manifest}


PAGE = r"""<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>视频逐帧切片 / 对照台</title>
<style>
:root{color-scheme:dark;--bg:#161616;--panel:#202020;--line:#333;--fg:#e8e8e8;--dim:#999;--ok:#2fd06a;--warn:#ffd95a}
*{box-sizing:border-box}
body{margin:0;padding:16px;background:var(--bg);color:var(--fg);font:13px/1.5 -apple-system,BlinkMacSystemFont,"PingFang SC",sans-serif}
h1{font-size:16px;margin:0 0 10px}
button,input{font:inherit;color:var(--fg);background:#2a2a2a;border:1px solid var(--line);border-radius:7px;padding:6px 9px}
button{cursor:pointer}
button:hover{border-color:#666}
button.primary{background:var(--ok);color:#102414;border-color:var(--ok);font-weight:600}
button.on{border-color:var(--ok);color:var(--ok)}
input[type=number]{width:82px}
.row{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:7px 0}
.panel{background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:12px;margin-bottom:12px}
#slots{display:grid;grid-template-columns:1fr 1fr;gap:12px}
@media(max-width:1100px){#slots{grid-template-columns:1fr}}
.slot-title{display:flex;gap:8px;align-items:center}
.slot-title input:first-child{width:190px}
.slot-title input:nth-child(2){flex:1;min-width:160px}
.meta{color:var(--dim);min-height:20px}
.crop-wrap{position:relative;display:inline-block;width:100%}
video{display:block;width:100%;max-height:320px;background:#000;border-radius:8px}
.crop-box{position:absolute;display:none;border:1px solid var(--ok);background:rgba(47,208,106,.12);pointer-events:none}
.action{border-top:1px solid var(--line);padding-top:8px;margin-top:8px}
.action b{color:var(--warn);min-width:34px}
label{color:var(--dim)}
#log{white-space:pre-wrap;color:#ffb4b4;min-height:18px}
#resultImgs,#resultVideos{display:grid;grid-template-columns:1fr;gap:10px}
#resultImgs img,#resultVideos video{width:100%;border:1px solid var(--line);border-radius:8px}
.timeline{border:1px solid var(--line);border-radius:8px;padding:8px;margin:8px 0;background:#191919}
.timeline-row{display:grid;grid-template-columns:150px 1fr 90px;gap:8px;align-items:center;margin:5px 0}
.timeline-track{position:relative;height:22px;border-radius:5px;background:#101010;border:1px solid #333;overflow:hidden}
.timeline-bar{position:absolute;top:2px;bottom:2px;border-radius:4px;background:var(--ok);cursor:pointer;min-width:3px}
.timeline-bar.b{background:#66a3ff}
.timeline-bar:hover{filter:brightness(1.25)}
.hint{color:var(--dim);font-size:12px}
.segment{border:1px solid var(--line);border-radius:8px;padding:8px;margin:8px 0;background:#191919}
.segment-head{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:6px}
.segment-head b{color:var(--warn)}
.segment video{width:100%;max-height:320px;margin-top:8px;border:1px solid var(--line);border-radius:6px;background:#000}
.frame-strip{display:grid;grid-template-columns:repeat(auto-fill,minmax(92px,1fr));gap:5px;max-height:230px;overflow:auto}
.frame-strip img{width:100%;display:block;border:1px solid #333;border-radius:4px;cursor:zoom-in}
.frame-strip img.active{border-color:var(--ok)}
#frameViewer{position:fixed;inset:0;z-index:200000;background:rgba(0,0,0,.94);display:none;padding:14px}
#frameViewer .fv-bar{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:10px}
#frameViewer .fv-stage{display:flex;gap:10px;height:calc(100vh - 150px)}
#frameViewer .fv-stage > img{flex:1;min-width:0;height:100%;object-fit:contain;background:#000;border:1px solid var(--line)}
#frameViewer .fv-strip{width:150px;overflow:auto;display:grid;grid-template-columns:1fr;gap:4px;align-content:start}
#frameViewer .fv-strip img{width:100%;display:block;border:1px solid #333;border-radius:3px;cursor:pointer}
#frameViewer .fv-strip img.active{border-color:var(--ok)}
</style>
</head>
<body>
<h1>视频逐帧切片 / 对照台 · 展开 / 收起同时裁</h1>

<div class="panel">
  <div class="row">
    <label>抽帧率 <input id="fps" type="number" step="1" value="60"></label>
    <label><input type="checkbox" id="useB" checked> 启用 B 路对照</label>
    <button class="primary" id="compareBtn">开始抽帧</button>
    <button id="openFolderBtn">打开输出目录</button>
    <span class="hint">A 路必填；B 路可选。播放头设起止，或拖框裁剪；−1/+1 可长按连走</span>
  </div>
  <div id="log"></div>
</div>

<div class="panel">
  <div class="row">
    <b>自动采集</b>
    <label>模式
      <select id="captureMode">
        <option value="html">HTML 内容视口</option>
        <option value="app">App 屏幕区域</option>
      </select>
    </label>
    <label>内容宽 <input id="captureW" type="number" value="900"></label>
    <label>内容高 <input id="captureH" type="number" value="640"></label>
    <label id="htmlUrlRow">HTML <input id="captureUrl" value="/island-morph.html" style="width:220px"></label>
    <label id="appCropRow" style="display:none">
      进程 <input id="captureApp" value="mkp-support-ease" style="width:140px">
      窗口 X/Y <input id="captureX" type="number" placeholder="原位">
      <input id="captureY" type="number" placeholder="原位">
      标题栏扣除 <input id="captureTitlebar" type="number" value="0">
      <span class="hint">留空=保持原位</span>
    </label>
    <label>目标组数 <input id="targetGroups" type="number" value="0" min="0" title="0=一直录，手动停；>0 达到后自动停止"></label>
    <label>前留帧 <input id="preFrames" type="number" value="3"></label>
    <label>后留帧 <input id="postFrames" type="number" value="3"></label>
    <button id="captureStartBtn" class="primary">开始自动采集</button>
    <button id="captureStopBtn">停止并对照</button>
  </div>
  <div id="captureStatus" class="meta">持续录制模式：录制时只录连续视频；页面 HUD 自带时间显示。点停止后再切组、生成视频，不往帧上烧水印。</div>
  <div style="height:4px;background:#111;border-radius:3px;overflow:hidden;margin-top:6px">
    <div id="captureBar" style="height:100%;width:0;background:var(--ok);transition:width .2s"></div>
  </div>
</div>

<div id="slots"></div>

<div class="panel">
  <div class="row">
    <div id="resultMeta">尚未抽帧</div>
    <label id="takeRow" style="display:none">选择组 <select id="takeSelect"></select></label>
  </div>
  <div id="resultTimeline"></div>
  <div id="resultVideos"></div>
  <div id="resultImgs"></div>
</div>

<div id="frameViewer">
  <div class="fv-bar">
    <b id="fvTitle">逐帧查看</b>
    <button id="fvPrev">← 上一帧</button>
    <button id="fvNext">下一帧 →</button>
    <button id="fvPlay">播放</button>
    <span id="fvInfo" class="hint"></span>
    <button id="fvClose" style="margin-left:auto">关闭 Esc</button>
  </div>
  <div class="fv-stage">
    <img id="fvImage" src="">
    <div id="fvStrip" class="fv-strip"></div>
  </div>
</div>

<script>
const $ = id => document.getElementById(id);
const slotDefs = [
  {key:'A', label:'HTML · 试验台', note:'HTML 录屏'},
  {key:'B', label:'真代码 · 当前实现', note:'真代码录屏'},
];
const state = {};

function err(msg){ $('log').textContent = msg || ''; }
function fps(){ return parseFloat($('fps').value) || 60; }
function cleanPath(v){
  let s = String(v || '').trim();
  if(s.length >= 2 && ((s[0] === "'" && s[s.length-1] === "'") || (s[0] === '"' && s[s.length-1] === '"'))){
    s = s.slice(1, -1).trim();
  }
  return s;
}
function val(id){ const e=$(id); return e ? e.value : ''; }
function setv(id,v){ const e=$(id); if(e) e.value=v; }

function actionRow(k, action, name){
  return `<div class="action">
    <div class="row">
      <b>${name}</b>
      <label>起(s) <input id="${k}_${action}_start" type="number" step="0.001" value="0"></label>
      <label>终(s) <input id="${k}_${action}_end" type="number" step="0.001" value="0.5"></label>
      <button id="${k}_${action}_setStart">当前设起</button>
      <button id="${k}_${action}_setEnd">当前设终</button>
      <label>起帧 <input id="${k}_${action}_sf" type="number" step="1" value="0"></label>
      <label>止帧 <input id="${k}_${action}_ef" type="number" step="1" value="30"></label>
    </div>
    <div class="row">
      <label class="hint">裁剪 X/Y/W/H</label>
      <input id="${k}_${action}_cx" type="number" placeholder="X">
      <input id="${k}_${action}_cy" type="number" placeholder="Y">
      <input id="${k}_${action}_cw" type="number" placeholder="W">
      <input id="${k}_${action}_ch" type="number" placeholder="H">
      <button id="${k}_${action}_clear">清空这段裁剪</button>
    </div>
  </div>`;
}

function buildSlots(){
  const host=$('slots'); host.innerHTML='';
  slotDefs.forEach(def=>{
    const k=def.key;
    const panel=document.createElement('div'); panel.className='panel slot';
    panel.innerHTML=`
      <div class="row slot-title">
        <input id="${k}_label" value="${def.label}">
        <input id="${k}_note" value="${def.note}" placeholder="备注：例如 HTML 展开 / 真代码收起">
      </div>
      <div class="row">
        <input id="${k}_path" placeholder="视频绝对路径（可拖入；带单引号也能识别）" style="flex:1;min-width:260px">
        <button id="${k}_probe">读取视频</button>
      </div>
      <div id="${k}_meta" class="meta">未读取</div>
      <div class="crop-wrap" id="${k}_wrap">
        <video id="${k}_video" controls muted></video>
        <div id="${k}_box" class="crop-box"></div>
      </div>
      <div class="row">
        <button id="${k}_cropExpand" class="on">裁剪目标：展开</button>
        <button id="${k}_cropCollapse">裁剪目标：收起</button>
        <span id="${k}_cropTarget" class="hint">当前：展开</span>
        <button id="${k}_stepBack">−1 帧</button>
        <button id="${k}_stepNext">+1 帧</button>
      </div>
      ${actionRow(k,'expand','展开')}
      ${actionRow(k,'collapse','收起')}
    `;
    host.appendChild(panel);

    state[k]={key:k, action:'expand', wrap:$(`${k}_wrap`), video:$(`${k}_video`), box:$(`${k}_box`), drag:null, meta:null};
    const st=state[k], video=st.video;

    video.addEventListener('dragstart', e=>e.preventDefault());
    st.wrap.addEventListener('mousedown', e=>{
      const r=video.getBoundingClientRect();
      st.drag={x:e.clientX-r.left,y:e.clientY-r.top};
      drawCrop(k,st.drag,st.drag);
    });
    window.addEventListener('mousemove', e=>{
      if(!st.drag) return;
      const r=video.getBoundingClientRect();
      drawCrop(k,st.drag,{x:e.clientX-r.left,y:e.clientY-r.top});
    });
    window.addEventListener('mouseup', e=>{
      if(!st.drag) return;
      const r=video.getBoundingClientRect();
      const cur={x:e.clientX-r.left,y:e.clientY-r.top};
      const left=Math.min(st.drag.x,cur.x), top=Math.min(st.drag.y,cur.y);
      const w=Math.abs(cur.x-st.drag.x), h=Math.abs(cur.y-st.drag.y);
      st.drag=null;
      if(w<5||h<5){ clearCrop(k,st.action); return; }
      const sx=video.videoWidth/r.width, sy=video.videoHeight/r.height;
      const c={x:Math.round(left*sx),y:Math.round(top*sy),w:Math.round(w*sx),h:Math.round(h*sy)};
      setv(`${k}_${st.action}_cx`,c.x); setv(`${k}_${st.action}_cy`,c.y);
      setv(`${k}_${st.action}_cw`,c.w); setv(`${k}_${st.action}_ch`,c.h);
    });

    $(`${k}_probe`).onclick=()=>probe(k);
    $(`${k}_cropExpand`).onclick=()=>setCropTarget(k,'expand');
    $(`${k}_cropCollapse`).onclick=()=>setCropTarget(k,'collapse');
    /* 长按连续走帧：先走一帧，按住 320ms 后每 70ms 一帧 */
    bindRepeat($(`${k}_stepBack`),()=>step(k,-1));
    bindRepeat($(`${k}_stepNext`),()=>step(k,1));

    ['expand','collapse'].forEach(action=>{
      $(`${k}_${action}_setStart`).onclick=()=>{
        setv(`${k}_${action}_start`,(video.currentTime||0).toFixed(3));
        syncTimeToFrame(k,action);
      };
      $(`${k}_${action}_setEnd`).onclick=()=>{
        setv(`${k}_${action}_end`,(video.currentTime||0).toFixed(3));
        syncTimeToFrame(k,action);
      };
      $(`${k}_${action}_clear`).onclick=()=>clearCrop(k,action);
      $(`${k}_${action}_sf`).oninput=()=>syncFrameToTime(k,action);
      $(`${k}_${action}_ef`).oninput=()=>syncFrameToTime(k,action);
    });
  });
  $('fps').oninput=()=>slotDefs.forEach(d=>['expand','collapse'].forEach(a=>syncTimeToFrame(d.key,a)));
}

function bindRepeat(btn,fn){
  let delay=null, repeat=null;
  const stop=()=>{ if(delay){clearTimeout(delay);delay=null;} if(repeat){clearInterval(repeat);repeat=null;} };
  btn.addEventListener('pointerdown',e=>{
    e.preventDefault(); fn();
    delay=setTimeout(()=>{ repeat=setInterval(fn,70); },320);
  });
  ['pointerup','pointerleave','pointercancel'].forEach(ev=>btn.addEventListener(ev,stop));
}

function activeSlots(){
  const useB=$('useB').checked;
  return slotDefs.filter(d=>d.key==='A'||useB);
}
function toggleB(){
  const panel=Object.values(state).find(s=>s.key==='B')?.wrap?.closest('.panel');
  if(panel) panel.style.display=$('useB').checked?'':'none';
}

const frameView = {frames:[], index:0, title:'', timer:null};
function renderSegment(k,action,res,host){
  const frames=res&&res.frames?res.frames:[];
  const count=frames.length;
  const wrap=document.createElement('div'); wrap.className='segment';
  const label=(res&&res.label)||(k==='A'?'HTML':'真代码');
  const actionName=action==='expand'?'展开':'收起';
  const sendDisabled=!(res&&res.clipPath)?'disabled title="这一段没有 clipPath"':'';
  const error=(res&&res.error)?`<span class="hint" style="color:#ffb4b4">${res.error}</span>`:'';
  wrap.innerHTML=`<div class="segment-head">
    <b>${k} · ${actionName}</b>
    <span class="hint">${label} · ${count} 帧${res&&res.delta!==undefined?` · Δ${res.delta}ms`:''}</span>
    ${error}
    <button data-view="${k}-${action}">逐帧查看</button>
    <button data-load="${k}-${action}" ${sendDisabled}>送回 ${k} 裁剪区</button>
  </div>`;
  if(res&&res.video){
    const v=document.createElement('video'); v.src=res.video; v.controls=true; v.preload='metadata';
    wrap.appendChild(v);
  }
  const strip=document.createElement('div'); strip.className='frame-strip';
  frames.forEach((f,i)=>{
    const img=document.createElement('img'); img.src=f.url; img.loading='lazy'; img.title=`#${i} ${f.time||''}s ${f.stamp||''}`;
    img.onclick=()=>openFrameView(`${k} · ${actionName} · ${label}`,frames,i);
    strip.appendChild(img);
  });
  wrap.appendChild(strip); host.appendChild(wrap);
  wrap.querySelector('[data-view]').onclick=()=>openFrameView(`${k} · ${actionName} · ${label}`,frames,0);
  const loadBtn=wrap.querySelector('[data-load]');
  if(loadBtn) loadBtn.onclick=()=>loadSegmentToSlot(k,action,res);
}
async function loadSegmentToSlot(k,action,res){
  if(k==='B'&&!$('useB').checked){ $('useB').checked=true; toggleB(); }
  if(!res||!res.clipPath) return err('这一段没有可用的 clipPath');
  setv(`${k}_path`,res.clipPath);
  await probe(k);
  setv(`${k}_${action}_start`,'0');
  setv(`${k}_${action}_end`,((res.count||0)/(fps())).toFixed(3));
  ['cx','cy','cw','ch'].forEach(x=>setv(`${k}_${action}_${x}`,''));
  syncTimeToFrame(k,action);
  const panel=$(`${k}_path`).closest('.panel'); if(panel) panel.scrollIntoView({behavior:'smooth',block:'center'});
}
function openFrameView(title,frames,index=0){
  if(!frames||!frames.length) return err('这一段没有帧');
  frameView.title=title; frameView.frames=frames;
  $('frameViewer').style.display='block';
  $('fvTitle').textContent=title;
  const strip=$('fvStrip'); strip.innerHTML='';
  frames.forEach((f,i)=>{
    const img=document.createElement('img'); img.src=f.url; img.loading='lazy'; img.title=`#${i}`;
    img.onclick=()=>setFrame(i); strip.appendChild(img);
  });
  setFrame(index);
}
function closeFrameView(){
  if(frameView.timer){ clearInterval(frameView.timer); frameView.timer=null; }
  $('fvPlay').textContent='播放';
  $('frameViewer').style.display='none';
}
function setFrame(i){
  const n=frameView.frames.length; if(!n) return;
  frameView.index=(i+n)%n;
  const f=frameView.frames[frameView.index];
  $('fvImage').src=f.url;
  const bits=[`#${String(frameView.index).padStart(4,'0')}/${n-1}`, `${f.time||0}s`];
  if(f.stamp) bits.push(f.stamp);
  if(f.delta!==undefined) bits.push(`Δ${f.delta}ms`);
  $('fvInfo').textContent=bits.join(' · ');
  [...$('fvStrip').children].forEach((el,j)=>el.classList.toggle('active',j===frameView.index));
  const active=$('fvStrip').children[frameView.index]; if(active) active.scrollIntoView({block:'nearest'});
}
function stepFrame(n){ setFrame(frameView.index+n); }
function toggleFramePlay(){
  if(frameView.timer){ clearInterval(frameView.timer); frameView.timer=null; $('fvPlay').textContent='播放'; return; }
  $('fvPlay').textContent='暂停';
  frameView.timer=setInterval(()=>setFrame(frameView.index+1),100);
}
$('fvPrev').onclick=()=>stepFrame(-1);
$('fvNext').onclick=()=>stepFrame(1);
$('fvPlay').onclick=toggleFramePlay;
$('fvClose').onclick=closeFrameView;
document.addEventListener('keydown',e=>{
  if($('frameViewer').style.display!=='block') return;
  if(e.key==='ArrowLeft'){ e.preventDefault(); stepFrame(-1); }
  else if(e.key==='ArrowRight'){ e.preventDefault(); stepFrame(1); }
  else if(e.key==='Escape'){ e.preventDefault(); closeFrameView(); }
  else if(e.key===' '){ e.preventDefault(); toggleFramePlay(); }
});

function renderTimeline(j,take){
  const host=$('resultTimeline'); host.innerHTML='';
  const base=j.captureStartWall||0;
  const all=(j.takes||[]).flatMap(t=>Object.values(t.results||{})).filter(r=>r&&r.start&&r.end);
  if(!all.length) return;
  let lo=Math.min(...all.map(r=>r.start-base))-0.2;
  let hi=Math.max(...all.map(r=>r.end-base))+0.2;
  if(hi<=lo) hi=lo+1;
  const rows=[];
  ['expand','collapse'].forEach(action=>{
    ['A','B'].forEach(k=>{
      const resKey=Object.keys(take.results||{}).find(x=>x.startsWith(`${k}-${action}`));
      const res=resKey?take.results[resKey]:null;
      if(!res||!res.start||!res.end) return;
      rows.push({key:k,action,res,left:(res.start-base-lo)/(hi-lo)*100,width:Math.max(0.5,(res.end-res.start)/(hi-lo)*100)});
    });
  });
  if(!rows.length) return;
  const wrap=document.createElement('div'); wrap.className='timeline';
  const title=document.createElement('div'); title.className='hint';
  title.textContent=`分段时间轴：${take.label||''} · 起点 ${lo.toFixed(2)}s → ${hi.toFixed(2)}s（相对录像起点）`;
  wrap.appendChild(title);
  rows.forEach(r=>{
    const row=document.createElement('div'); row.className='timeline-row';
    const name=document.createElement('div'); name.textContent=`${r.key} ${r.action==='expand'?'展开':'收起'}`;
    const track=document.createElement('div'); track.className='timeline-track';
    const bar=document.createElement('div'); bar.className='timeline-bar'+(r.key==='B'?' b':'');
    bar.style.left=r.left+'%'; bar.style.width=r.width+'%';
    bar.title=`${r.res.label||r.key} · ${(r.res.start-base).toFixed(3)}s → ${(r.res.end-base).toFixed(3)}s · ${r.res.count||0} 帧`;
    bar.onclick=()=>openFrameView(name.textContent,r.res.frames||[],0);
    track.appendChild(bar);
    const range=document.createElement('div'); range.className='hint';
    range.textContent=`${(r.res.start-base).toFixed(2)}–${(r.res.end-base).toFixed(2)}s`;
    row.append(name,track,range); wrap.appendChild(row);
  });
  host.appendChild(wrap);
}
function showResult(j,prefix){
  $('resultMeta').textContent=prefix + (j.job?` · ${j.job}`:'');
  const takes=j.takes||[];
  const sel=$('takeSelect'); sel.innerHTML='';
  $('takeRow').style.display=takes.length>0?'':'none';
  takes.forEach((t,i)=>{
    const o=document.createElement('option'); o.value=i; o.textContent=t.label||`第 ${i+1} 组`; sel.appendChild(o);
  });
  sel.onchange=()=>{
    const t=takes[parseInt(sel.value||0)]||null;
    renderTake(j,t); renderTimeline(j,t||{}); autoLoadTakeToSlots(j,t);
  };
  const first=takes[0]||{sheets:j.sheets||{},videos:j.videos||{},results:j.results||{}};
  renderTake(j,first); renderTimeline(j,first); autoLoadTakeToSlots(j,first);
}
async function autoLoadTakeToSlots(j,take){
  if(!j.sourceVideo||!take) return;
  const base=j.captureStartWall||0;
  const loaded=[];
  ['A','B'].forEach(k=>{
    const actions={};
    ['expand','collapse'].forEach(action=>{
      const key=Object.keys(take.results||{}).find(x=>x.startsWith(`${k}-${action}`));
      const res=key?take.results[key]:null;
      if(res&&res.start&&res.end){
        actions[action]={start:(res.start-base).toFixed(3),end:(res.end-base).toFixed(3),label:res.label||''};
      }
    });
    if(Object.keys(actions).length) loaded.push({key:k,actions});
  });
  for(const slot of loaded){
    const k=slot.key;
    if(k==='B'&&!$('useB').checked){ $('useB').checked=true; toggleB(); }
    setv(`${k}_path`,j.sourceVideo);
    if(slot.actions.expand.label) setv(`${k}_label`,slot.actions.expand.label);
    else if(slot.actions.collapse.label) setv(`${k}_label`,slot.actions.collapse.label);
    setv(`${k}_note`,`自动采集 ${j.job||''}`);
    if(j.fps) setv('fps',String(Math.round(j.fps)));
    await probe(k);
    ['expand','collapse'].forEach(action=>{
      const a=slot.actions[action]; if(!a) return;
      setv(`${k}_${action}_start`,a.start);
      setv(`${k}_${action}_end`,a.end);
      ['cx','cy','cw','ch'].forEach(x=>setv(`${k}_${action}_${x}`,''));
      syncTimeToFrame(k,action);
    });
  }
  if(loaded.length) $('log').textContent=`已把 ${loaded.map(x=>x.key).join('/')} 路原始录像和 ${Object.values(loaded[0].actions).length} 段起止自动装入裁剪区。`;
}
function renderTake(j,take){
  const sheets=(take&&take.sheets)||{};
  const results=(take&&take.results)||{};
  const vhost=$('resultVideos'); vhost.innerHTML='';
  const vhead=document.createElement('div'); vhead.className='hint'; vhead.textContent='逐段逐帧编辑：点缩略帧放大，方向键 ←/→ 连续走帧；也可把这一段送回裁剪区。';
  vhost.appendChild(vhead);
  [['A','expand'],['B','expand'],['A','collapse'],['B','collapse']].forEach(([k,action])=>{
    const prefix=`${k}-${action}`;
    const resKey=Object.keys(results).find(x=>x===prefix||x.startsWith(prefix+'-take')||x.startsWith(prefix+'-'));
    const res=resKey?results[resKey]:null;
    if(res && res.count>0) renderSegment(k,action,res,vhost);
  });
  const emptyB=Object.entries(results).filter(([key,res])=>key.startsWith('B-') && !(res&&res.count>0));
  if(emptyB.length){
    const hint=document.createElement('div'); hint.className='hint';
    hint.textContent='B 路这一组没有收到 marker；若只采了一路，请取消勾选「启用 B 路对照」。';
    vhost.appendChild(hint);
  }
  const host=$('resultImgs'); host.innerHTML='';
  [['expand','展开对照'],['collapse','收起对照']].forEach(([key,title])=>{
    const wrap=document.createElement('div');
    wrap.innerHTML=`<div class="hint">${title}</div>`;
    if(sheets[key]){
      const img=document.createElement('img'); img.src=sheets[key]; wrap.appendChild(img);
    }
    host.appendChild(wrap);
  });
}
function captureModeChanged(){
  const html=$('captureMode').value==='html';
  $('htmlUrlRow').style.display=html?'':'none';
  $('appCropRow').style.display=html?'none':'';
}
async function startCapture(){
  err('');
  const cfg={
    mode:$('captureMode').value,
    width:parseInt($('captureW').value||900),
    height:parseInt($('captureH').value||640),
    url:$('captureUrl').value.trim(),
    serverUrl:location.origin,
    fps:fps(),
    screen:'', // 空=自动识别 Capture screen 设备号
    app:val('captureApp'),
    winX:$('captureX').value.trim(), winY:$('captureY').value.trim(),
    titlebar:parseInt($('captureTitlebar').value||0),
    targetGroups:parseInt($('targetGroups').value||0),
    preFrames:parseInt($('preFrames').value||0),
    postFrames:parseInt($('postFrames').value||0),
    useB:$('useB').checked,
    labelA:val('A_label'), labelB:val('B_label'),
  };
  $('captureStatus').textContent='正在启动采集…';
  try{
    const r=await fetch('/api/capture/start',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(cfg)});
    const j=await r.json();
    if(!j.ok) throw new Error(j.error||'启动失败');
    $('captureStatus').textContent=`采集中：${j.job} · ${cfg.width}×${cfg.height} @${j.scale}x = ${j.pixelW}×${j.pixelH} 原始像素。现在正常点胶囊、点空白；完成后点「停止并对照」。`;
    pollCaptureGroups(cfg.targetGroups);
  }catch(e){ err(String(e.message||e)); $('captureStatus').textContent='启动失败'; }
}
let autoStopTimer=null;
async function pollCaptureGroups(target){
  if(autoStopTimer){ clearTimeout(autoStopTimer); autoStopTimer=null; }
  if(!(target>0)) return;
  try{
    const r=await fetch('/api/capture/status'); const j=await r.json();
    if(!j.active) return;
    if(j.completeGroups>=target){
      $('captureStatus').textContent=`已收集 ${j.completeGroups} 组，达到目标 ${target} 组，自动停止…`;
      await stopCapture();
      return;
    }
    $('captureStatus').textContent=`采集中：已收集 ${j.completeGroups}/${target} 组（marker ${j.markerCount}）。继续点胶囊 / 点空白。`;
  }catch(e){}
  autoStopTimer=setTimeout(()=>pollCaptureGroups(target),1000);
}
let buildTimer=null;
async function pollBuild(){
  if(buildTimer){ clearTimeout(buildTimer); buildTimer=null; }
  try{
    const r=await fetch('/api/capture/status'); const j=await r.json();
    if(j.error){
      $('captureStatus').textContent='生成失败：'+j.error;
      return;
    }
    const pct=Math.round((j.progress||0)*100);
    $('captureBar').style.width=pct+'%';
    $('captureStatus').textContent=`正在生成对照 ${pct}% · ${j.progressText||''}`;
    if(j.building){
      buildTimer=setTimeout(pollBuild,300);
      return;
    }
    if(j.resultReady){
      const rr=await fetch('/api/capture/result'); const done=await rr.json();
      if(!done.ok) throw new Error(done.error||'没有结果');
      const takes=(done.takes||[]).length;
      const counts=(done.takes&&done.takes[0]&&done.takes[0].results)||done.results||{};
      const parts=Object.entries(counts).map(([k,v])=>`${k}:${v.count||0}`).join(' · ');
      $('captureStatus').textContent=`完成：${done.job} · ${takes} 组 · ${parts}`;
      showResult(done,'自动采集完成');
      return;
    }
    buildTimer=setTimeout(pollBuild,300);
  }catch(e){ err(String(e.message||e)); $('captureStatus').textContent='生成失败'; }
}
async function stopCapture(){
  if(autoStopTimer){ clearTimeout(autoStopTimer); autoStopTimer=null; }
  if(buildTimer){ clearTimeout(buildTimer); buildTimer=null; }
  err(''); $('captureBar').style.width='0%'; $('captureStatus').textContent='正在停止并生成对照…';
  try{
    const r=await fetch('/api/capture/stop',{method:'POST'});
    const j=await r.json();
    if(!j.ok) throw new Error(j.error||'停止失败');
    pollBuild();
  }catch(e){ err(String(e.message||e)); $('captureStatus').textContent='停止失败'; }
}

function drawCrop(k,a,b){
  const st=state[k], box=st.box, left=Math.min(a.x,b.x), top=Math.min(a.y,b.y);
  const w=Math.abs(a.x-b.x), h=Math.abs(a.y-b.y);
  box.style.display='block'; box.style.left=left+'px'; box.style.top=top+'px';
  box.style.width=w+'px'; box.style.height=h+'px';
}
function clearCrop(k,action){
  ['cx','cy','cw','ch'].forEach(x=>setv(`${k}_${action}_${x}`,''));
  state[k].box.style.display='none';
}
function setCropTarget(k,action){
  state[k].action=action;
  $(`${k}_cropTarget`).textContent = `当前：${action==='expand'?'展开':'收起'}`;
  $(`${k}_cropExpand`).classList.toggle('on',action==='expand');
  $(`${k}_cropCollapse`).classList.toggle('on',action==='collapse');
}
async function probe(k){
  err(''); const path=cleanPath(val(`${k}_path`));
  if(!path) return err(`请填 ${k} 的视频路径`);
  try{
    const r=await fetch('/api/probe?path='+encodeURIComponent(path));
    const j=await r.json();
    if(!j.ok) throw new Error(j.error||'读取失败');
    state[k].meta=j;
    $(`${k}_meta`).textContent = `${j.width}×${j.height} · ${j.duration.toFixed(2)}s · ${j.fps}fps · ${j.nbFrames||'?'} 帧`;
    state[k].video.src='/video?path='+encodeURIComponent(path);
    ['expand','collapse'].forEach(action=>{
      const start=parseFloat(val(`${k}_${action}_start`)||0);
      setv(`${k}_${action}_end`,Math.min(j.duration,start+0.5).toFixed(3));
      syncTimeToFrame(k,action);
    });
  }catch(e){ err(String(e.message||e)); }
}
function step(k,n){
  const v=state[k].video; v.pause();
  const max=state[k].meta?state[k].meta.duration:1e9;
  v.currentTime=Math.max(0,Math.min(max,v.currentTime+n/fps()));
}
function syncTimeToFrame(k,action){
  const f=fps();
  setv(`${k}_${action}_sf`,Math.round(parseFloat(val(`${k}_${action}_start`)||0)*f));
  setv(`${k}_${action}_ef`,Math.round(parseFloat(val(`${k}_${action}_end`)||0)*f));
}
function syncFrameToTime(k,action){
  const f=fps();
  setv(`${k}_${action}_start`,(parseFloat(val(`${k}_${action}_sf`)||0)/f).toFixed(3));
  setv(`${k}_${action}_end`,(parseFloat(val(`${k}_${action}_ef`)||0)/f).toFixed(3));
}
function readAction(k,action){
  const c={};
  ['cx','cy','cw','ch'].forEach(x=>c[x]=parseInt(val(`${k}_${action}_${x}`)||0));
  return {
    start:parseFloat(val(`${k}_${action}_start`)||0),
    end:parseFloat(val(`${k}_${action}_end`)||0),
    crop:(c.cw>0&&c.ch>0)?c:null,
  };
}
async function compare(){
  err('');
  const slots=activeSlots().map(def=>{
    const k=def.key;
    return {
      key:k, label:val(`${k}_label`), note:val(`${k}_note`), path:cleanPath(val(`${k}_path`)),
      actions:{expand:readAction(k,'expand'), collapse:readAction(k,'collapse')},
    };
  });
  for(const s of slots){
    for(const a of ['expand','collapse']){
      if(!(s.actions[a].end>s.actions[a].start)) return err(`${s.label} 的 ${a} 终点必须晚于起点`);
    }
  }
  $('resultMeta').textContent=`正在抽 ${slots.length * 2} 段并生成逐帧表…`;
  try{
    const r=await fetch('/api/compare',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({fps:fps(),slots})});
    const j=await r.json();
    if(!j.ok) throw new Error(j.error||'抽帧失败');
    $('resultMeta').textContent=`完成：${j.job} · ${slots.length} 路，各展开+收起`;
    const host=$('resultImgs'); host.innerHTML='';
    [['expand','展开对照'],['collapse','收起对照']].forEach(([key,title])=>{
      const wrap=document.createElement('div');
      wrap.innerHTML=`<div class="hint">${title}</div>`;
      if(j.sheets[key]){
        const img=document.createElement('img'); img.src=j.sheets[key]; wrap.appendChild(img);
      }
      host.appendChild(wrap);
    });
  }catch(e){ err(String(e.message||e)); $('resultMeta').textContent='对照抽帧失败'; }
}
$('compareBtn').onclick=compare;
$('captureStartBtn').onclick=startCapture;
$('captureStopBtn').onclick=stopCapture;
$('captureMode').onchange=captureModeChanged;
$('useB').onchange=toggleB;
$('openFolderBtn').onclick=()=>fetch('/api/open-folder').then(r=>r.json());
buildSlots();
toggleB();
</script>
</body>
</html>
"""

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args):
        pass

    def send_json(self, obj: dict, status: int = 200) -> None:
        body = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.end_headers()
        self.wfile.write(body)

    def send_error_text(self, msg: str, status: int = 400) -> None:
        body = msg.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_OPTIONS(self) -> None:
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_GET(self) -> None:
        u = urlparse(self.path)
        path = u.path
        q = parse_qs(u.query)

        if path == "/":
            body = PAGE.encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return

        if path == "/island-morph.html":
            target = ROOT / "tools" / "video-studio" / "island-morph.html"
            if not target.is_file():
                return self.send_error_text("not found", 404)
            return self.stream_file(target)

        if path == "/api/probe":
            try:
                p = normalize_path((q.get("path") or [""])[0])
                if not p.is_file():
                    return self.send_json({"ok": False, "error": f"视频不存在：{p}"})
                self.send_json({"ok": True, **ffprobe(p)})
            except Exception as e:
                self.send_json({"ok": False, "error": str(e)})
            return

        if path == "/video":
            p = normalize_path((q.get("path") or [""])[0])
            if not p.is_file():
                return self.send_error_text("视频不存在", 404)
            return self.stream_file(p)

        if path.startswith("/frames/"):
            rel = unquote(path[len("/frames/"):])
            target = (STUDIO / rel).resolve()
            try:
                target.relative_to(STUDIO.resolve())
            except ValueError:
                return self.send_error_text("forbidden", 403)
            if not target.is_file():
                return self.send_error_text("not found", 404)
            return self.stream_file(target)

        if path == "/api/capture/status":
            cfg = CAPTURE.get("config") or {}
            labels = [cfg.get("labelA", "HTML · 试验台")]
            if cfg.get("useB", True):
                labels.append(cfg.get("labelB", "真代码 · 当前实现"))
            markers = CAPTURE.get("markers") or []
            counts: dict[str, int] = {}
            for label in labels:
                for action in ("expand", "collapse"):
                    counts[f"{label}|{action}"] = len(find_marker_pairs(markers, label, action))
            complete = max(counts.values()) if counts else 0
            self.send_json({
                "ok": True,
                "active": CAPTURE.get("active", False),
                "job": CAPTURE.get("job"),
                "completeGroups": complete,
                "targetGroups": int(cfg.get("targetGroups", 0) or 0),
                "counts": counts,
                "markerCount": len(markers),
                "building": CAPTURE.get("building", False),
                "progress": CAPTURE.get("progress", 0.0),
                "progressText": CAPTURE.get("progressText", ""),
                "error": CAPTURE.get("error"),
                "resultReady": CAPTURE.get("result") is not None,
            })
            return

        if path == "/api/capture/result":
            result = CAPTURE.get("result")
            if result is None:
                return self.send_json({"ok": False, "error": CAPTURE.get("error") or "还没有结果"})
            return self.send_json({"ok": True, **result})

        if path == "/api/open-folder":
            try:
                subprocess.Popen(["open", str(STUDIO)])
                self.send_json({"ok": True})
            except Exception as e:
                self.send_json({"ok": False, "error": str(e)})
            return

        return self.send_error_text("not found", 404)

    def do_POST(self) -> None:
        post_path = urlparse(self.path).path
        if post_path not in ("/api/extract", "/api/compare", "/api/marker", "/api/capture/start", "/api/capture/stop"):
            return self.send_error_text("not found", 404)
        try:
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length).decode("utf-8") if length else "{}"
            params = json.loads(raw) if raw else {}
            if post_path == "/api/marker":
                row = dict(params)
                row["serverWall"] = time.time()
                markers_now = CAPTURE.setdefault("markers", [])
                event_now = str(row.get("event") or "")
                label_now = row.get("label")
                action_now = event_now.split(".")[0]
                # 服务端也兜一层：同一事件 150ms 内重复、click 后 1s 内的 start 都丢掉
                duplicate = any(
                    m.get("label") == label_now
                    and m.get("event") == event_now
                    and row["serverWall"] - float(m.get("serverWall", 0)) < 0.15
                    for m in reversed(markers_now[-8:])
                )
                start_after_click = event_now.endswith(".start") and any(
                    m.get("label") == label_now
                    and m.get("event") == f"{action_now}.click"
                    and 0 <= row["serverWall"] - float(m.get("serverWall", 0)) < 1
                    for m in reversed(markers_now[-8:])
                )
                if duplicate or start_after_click:
                    self.send_json({"ok": True, "duplicate": True, "event": event_now, "label": label_now})
                    return
                markers_now.append(row)
                if CAPTURE.get("dir") is not None:
                    with (Path(CAPTURE["dir"]) / "markers.jsonl").open("a", encoding="utf-8") as fh:
                        fh.write(json.dumps(row, ensure_ascii=False) + "\n")
                self.send_json({"ok": True, **row})
            elif post_path == "/api/capture/start":
                self.send_json(start_capture_process(params))
            elif post_path == "/api/capture/stop":
                self.send_json(stop_capture())
            elif post_path == "/api/compare":
                self.send_json(extract_compare(params))
            else:
                result = extract(params)
                self.send_json({"ok": True, **result})
        except Exception as e:
            self.send_json({"ok": False, "error": str(e)})

    def stream_file(self, path: Path) -> None:
        size = path.stat().st_size
        ctype = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
        start, end = 0, size - 1
        status = 200
        rng = self.headers.get("Range")
        if rng:
            m = re.match(r"bytes=(\d*)-(\d*)", rng)
            if m:
                if m.group(1):
                    start = int(m.group(1))
                if m.group(2):
                    end = int(m.group(2))
                if start < 0 or end >= size or start > end:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{size}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                status = 206

        length = end - start + 1
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()

        with path.open("rb") as f:
            f.seek(start)
            left = length
            while left > 0:
                chunk = f.read(min(64 * 1024, left))
                if not chunk:
                    break
                self.wfile.write(chunk)
                left -= len(chunk)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--no-open", action="store_true")
    args = ap.parse_args()

    if shutil.which("ffmpeg") is None or shutil.which("ffprobe") is None:
        raise SystemExit("找不到 ffmpeg / ffprobe")

    STUDIO.mkdir(parents=True, exist_ok=True)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    url = f"http://127.0.0.1:{args.port}/"
    print(f"[ok] 视频逐帧切片台：{url}")
    print(f"[ok] 输出目录：{STUDIO}")
    if not args.no_open:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
