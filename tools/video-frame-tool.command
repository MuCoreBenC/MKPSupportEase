#!/bin/zsh
set -e

HERE=${0:A:h}
cd "$HERE/.."

read -r "VIDEO?视频路径（把视频拖进来后回车）: "
read -r "START?起点秒数（例如 1.0）: "
read -r "DUR?截取时长秒数（例如 0.8）: "
read -r "CROP?裁剪 x,y,w,h（直接回车表示不裁剪）: "

NAME=$(basename "${VIDEO%.*}")
OUT=".scratch/frames/$NAME"

ARGS=()
if [[ -n "$CROP" ]]; then
  ARGS+=(--crop "$CROP")
fi

python3 "$HERE/video-studio/video-frame-tool.py" "$VIDEO" \
  --start "$START" \
  --duration "$DUR" \
  --fps 60 \
  --out "$OUT" \
  "${ARGS[@]}"

if [[ -f "$OUT/contact-sheet.png" ]]; then
  open "$OUT/contact-sheet.png"
fi
open "$OUT"
