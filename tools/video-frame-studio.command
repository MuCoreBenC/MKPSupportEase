#!/bin/zsh
set -e
HERE=${0:A:h}
cd "$HERE/.."
python3 "$HERE/video-studio/video-frame-studio.py" --port 8765
