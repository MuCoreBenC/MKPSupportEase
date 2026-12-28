/*
 * 轻量 G-code 解析：把切片行解析成二维/三维移动（支持 G0/G1 与 I/J 圆弧抽样）。
 * 坐标系保持切片原文坐标；Z 沿用原文；E 只用于演示与统计。
 */
(function () {
  'use strict';

  var TOKEN_RE = /([A-Z])(-?\d*\.?\d+)/g;
  var MOVE_RE = /^G([0-3])\b/;

  function parseTokens(text) {
    var out = {};
    var m;
    TOKEN_RE.lastIndex = 0;
    while ((m = TOKEN_RE.exec(text))) {
      out[m[1]] = parseFloat(m[2]);
    }
    return out;
  }

  function parse(slice) {
    var lines = [];
    var ranges = slice.ranges || [];
    var startNo = slice.source.lineStart;
    for (var i = 0; i < slice.lines.length; i++) {
      var lineNo = startNo + i;
      var rangeId = null;
      for (var r = 0; r < ranges.length; r++) {
        if (lineNo >= ranges[r].lineStart && lineNo <= ranges[r].lineEnd) { rangeId = ranges[r].id; break; }
      }
      lines.push({ text: slice.lines[i], lineNo: lineNo, idx: i, rangeId: rangeId });
    }
    var lineByNo = {};
    lines.forEach(function (l) { lineByNo[l.lineNo] = l; });

    var moves = [];
    var x = 0, y = 0, z = 0, f = 0;
    var started = false;

    function pushMove(x1, y1, x2, y2, mz, eDelta, line, isArc, rawText) {
      moves.push({
        x1: x1, y1: y1, x2: x2, y2: y2, z: mz, e: eDelta || 0, f: f,
        lineNo: line.lineNo, rangeId: line.rangeId, raw: rawText,
        arc: !!isArc
      });
    }

    for (var li = 0; li < lines.length; li++) {
      var raw = lines[li].text.trim();
      if (!raw || raw.charAt(0) === ';') continue;
      // 去掉行尾注释后再解析
      var code = raw.split(';')[0].trim();
      if (!code) continue;
      var mm = MOVE_RE.exec(code);
      if (!mm) continue;
      var g = Number(mm[1]);
      var t = parseTokens(code);
      if (t.F != null) f = t.F;

      if (t.Z != null) z = t.Z;

      var hasXY = t.X != null || t.Y != null;
      if (hasXY) {
        var nx = t.X != null ? t.X : x;
        var ny = t.Y != null ? t.Y : y;
        if (!started) { x = nx; y = ny; started = true; continue; }
        var line = lines[li];
        var eDelta = t.E != null ? t.E : 0;
        if ((g === 2 || g === 3) && t.I != null && t.J != null) {
          // 圆弧：以当前点为起点、I/J 为相对圆心的偏移
          var cx = x + t.I;
          var cy = y + t.J;
          var r = Math.hypot(x - cx, y - cy);
          var a0 = Math.atan2(y - cy, x - cx);
          var a1 = Math.atan2(ny - cy, nx - cx);
          var da;
          if (g === 3) {
            da = a1 - a0;
            while (da <= 0) da += Math.PI * 2;
          } else {
            da = a1 - a0;
            while (da >= 0) da -= Math.PI * 2;
          }
          var steps = Math.max(2, Math.min(24, Math.ceil(Math.abs(da) / (Math.PI / 18))));
          var px = x, py = y;
          for (var s = 1; s <= steps; s++) {
            var tFrac = s / steps;
            var aa = a0 + da * tFrac;
            var qx = s === steps ? nx : cx + Math.cos(aa) * r;
            var qy = s === steps ? ny : cy + Math.sin(aa) * r;
            pushMove(px, py, qx, qy, z, eDelta / steps, line, true, raw);
            px = qx; py = qy;
          }
        } else {
          pushMove(x, y, nx, ny, z, eDelta, line, false, raw);
        }
        x = nx; y = ny;
      }
    }

    return {
      slice: slice,
      lines: lines,
      lineByNo: lineByNo,
      ranges: ranges,
      moves: moves
    };
  }

  window.GcodeParse = { parse: parse };
})();
