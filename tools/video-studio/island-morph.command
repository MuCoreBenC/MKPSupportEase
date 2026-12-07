#!/bin/zsh
set -e
HERE=${0:A:h}
LABEL='HTML · 试验台'
PORT=${CAPTURE_PORT:-8765}
URL=$(python3 - "$HERE/island-morph.html" "$LABEL" "$PORT" <<'PY'
import sys
from pathlib import Path
from urllib.parse import urlencode
path = Path(sys.argv[1]).resolve()
query = urlencode({
    'capture': '1',
    'perf': '1',
    'label': sys.argv[2],
    'capturePort': sys.argv[3],
})
print(path.as_uri() + '?' + query + '#' + query)
PY
)
EDGE="/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"
if [ -x "$EDGE" ]; then
  exec "$EDGE" --new-window "$URL"
else
  open "$URL"
fi
