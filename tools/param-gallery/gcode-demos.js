/*
 * 参数 → 真实 G-code 切片的演示适配器。
 *
 * 所有切片来自本机真实 G-code；这里的「改动后」是按参数语义改编的示意结果，
 * 不是重新跑内核产物的对照。每个 demo 返回 before / after 两套 {code, moves, stats}。
 */
(function () {
  'use strict';

  var SLICE_LAYER = 'layer-0.6';
  var SLICE_HISTORY = 'history-glue';
  var LAYER_Z = 0.6;

  /* ---------------- 小工具 ---------------- */

  function cloneMove(m) {
    return {
      x1: m.x1, y1: m.y1, x2: m.x2, y2: m.y2, z: m.z, e: m.e, f: m.f,
      role: m.role || 'glue', codeIdx: 0, dwellMs: 0, arc: !!m.arc,
      lineNo: m.lineNo, raw: m.raw, rangeId: m.rangeId
    };
  }

  function hasE(raw) {
    return /\sE-?[\d.]/.test(raw || '');
  }

  function collectEntries(parsed, ids) {
    var ranges = parsed.ranges.filter(function (r) { return ids.indexOf(r.id) >= 0; });
    ranges.sort(function (a, b) { return a.lineStart - b.lineStart; });
    var entries = [];
    ranges.forEach(function (r) {
      for (var lineNo = r.lineStart; lineNo <= r.lineEnd; lineNo++) {
        var ln = parsed.lineByNo[lineNo];
        if (!ln) continue;
        entries.push({ text: ln.text, tag: '', cls: '', lineNo: lineNo });
      }
    });
    return entries;
  }

  function cloneEntries(entries) {
    return entries.map(function (e) { return { text: e.text, tag: e.tag, cls: e.cls, lineNo: e.lineNo }; });
  }

  function lineIndexMap(entries) {
    var map = {};
    entries.forEach(function (e, i) {
      if (map[e.lineNo] == null) map[e.lineNo] = i;
    });
    return map;
  }

  function collectMoves(parsed, ids, roleFn) {
    var out = [];
    parsed.moves.forEach(function (m) {
      if (!m.rangeId || ids.indexOf(m.rangeId) < 0) return;
      var c = cloneMove(m);
      c.role = roleFn ? roleFn(c) : 'glue';
      out.push(c);
    });
    return out;
  }

  function bindMoves(moves, entries) {
    var map = lineIndexMap(entries);
    moves.forEach(function (m) {
      if (map[m.lineNo] != null) m.codeIdx = map[m.lineNo];
      else {
        // 向外找最近的一条（极少数注释行/空行不会成为 move 来源）
        for (var i = 0; i < entries.length; i++) {
          if (entries[i].lineNo === m.lineNo) { m.codeIdx = i; break; }
        }
      }
    });
    return moves;
  }

  function squeeze(v, d) { return Number(v).toFixed(d == null ? 2 : d); }

  function bboxOfMoves(moves) {
    var b = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity };
    moves.forEach(function (m) {
      b.minX = Math.min(b.minX, m.x1, m.x2); b.maxX = Math.max(b.maxX, m.x1, m.x2);
      b.minY = Math.min(b.minY, m.y1, m.y2); b.maxY = Math.max(b.maxY, m.y1, m.y2);
    });
    if (!isFinite(b.minX)) return null;
    return b;
  }

  function expandBox(b, mm, mode) {
    if (mode === 'centroid') {
      var cx = (b.minX + b.maxX) / 2, cy = (b.minY + b.maxY) / 2;
      return { minX: cx - mm, maxX: cx + mm, minY: cy - mm, maxY: cy + mm };
    }
    return { minX: b.minX - mm, maxX: b.maxX + mm, minY: b.minY - mm, maxY: b.maxY + mm };
  }

  function overlaps(a, b) {
    return a.minX <= b.maxX && a.maxX >= b.minX && a.minY <= b.maxY && a.maxY >= b.minY;
  }

  function sparseKeep(n, ratio) {
    var keep = {};
    var i;
    if (ratio <= 0) {
      for (i = 0; i < n; i++) keep[i] = true;
      return keep;
    }
    var step = 100.0 / ratio;
    var k = 0;
    while (k < n) {
      var idx = Math.floor(k);
      if (idx >= n) idx = n - 1;
      keep[idx] = true;
      k += step;
    }
    keep[0] = true;
    keep[n - 1] = true;
    return keep;
  }

  function stat(label, value, tone) {
    return { label: label, value: String(value), tone: tone || '' };
  }

  function pack(before, after, extra) {
    return Object.assign({ before: before, after: after }, extra || {});
  }

  /* =========================================================
   * 1. 涂胶稀疏比（真实产物切片 history-glue）
   * ========================================================= */

  function prepareSparse(parsed, ratio) {
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = bindMoves(collectMoves(parsed, ids, function (m) {
      return (/\sE-?[\d.]/.test(m.raw) || m.z <= 4.9) && !/^G1 F/.test(m.raw.trim()) ? 'glue' : 'travel';
    }), entries);

    // 候选：G1 且带 X/Y、非 F/空走的涂胶移动（按内核 move_indices 的口径）
    var candLines = [];
    var seen = {};
    beforeMoves.forEach(function (m) {
      var t = (m.raw || '').trim();
      if (m.role !== 'glue') return;
      if (!/^G1 /.test(t) || /^G1 F/.test(t)) return;
      if (!/[XY]-?[\d.]/.test(t)) return;
      if (!seen[m.lineNo]) { seen[m.lineNo] = true; candLines.push(m.lineNo); }
    });
    var keepIdx = sparseKeep(candLines.length, ratio);
    var keepLines = {};
    candLines.forEach(function (lineNo, i) { if (keepIdx[i]) keepLines[lineNo] = true; });

    var afterEntries = cloneEntries(entries);
    afterEntries.forEach(function (e) {
      if (seen[e.lineNo] && !keepLines[e.lineNo]) {
        e.cls = 'removed';
        e.tag = '抽掉';
      }
    });
    var afterMoves = beforeMoves.filter(function (m) { return !(seen[m.lineNo] && !keepLines[m.lineNo]); }).map(function (m) { return cloneMove(m); });
    bindMoves(afterMoves, afterEntries);

    var keptN = candLines.filter(function (l) { return keepLines[l]; }).length;
    return pack(
      { code: cloneEntries(entries), moves: beforeMoves, stats: [stat('原始移动', candLines.length + ' 条'), stat('全部保留', '', 'green')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('保留', keptN + ' / ' + candLines.length, 'green'),
          stat('抽掉', (candLines.length - keptN) + ' 条', 'gray'),
          stat('step', ratio > 0 ? squeeze(100 / ratio) : '不抽样')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '保留的涂胶移动' },
          { tone: 'amber-line', label: '抽掉的移动（代码行划掉）' },
          { tone: 'gray-dash', label: '空走 / 抬笔' }
        ],
        note: '按内核 glue_block.rs 的公式 step = 100 / ratio，对切片里的 G1 X/Y 涂胶移动抽样；空走不参与。ratio=0 不抽样（全留），接近 0 才只剩首尾，100 是全留。'
      }
    );
  }

  /* =========================================================
   * 2. 熨烫周边留白 / 留白方式
   * ========================================================= */

  var KEEP_GROUPS = [
    { id: 'A', support: 'interface1', iron: 'ironing1', label: '支撑组 A' },
    { id: 'B', support: 'interface2', iron: 'ironing2', label: '支撑组 B' }
  ];

  function prepareKeepout(parsed, input) {
    var mm = Number(input.mm);
    var mode = input.mode === 'centroid' ? 'centroid' : 'bbox';
    var ids = ['interface1', 'ironing1', 'interface2', 'ironing2'];
    var entries = collectEntries(parsed, ids);
    var allBefore = collectMoves(parsed, ids, function (m) {
      if (!hasE(m.raw)) return 'travel';
      return m.rangeId.indexOf('ironing') === 0 ? 'ironing' : 'support';
    });
    var supportBBox = {};
    var ironBBox = {};
    KEEP_GROUPS.forEach(function (g) {
      supportBBox[g.id] = bboxOfMoves(allBefore.filter(function (m) { return m.rangeId === g.support; }));
      ironBBox[g.id] = bboxOfMoves(allBefore.filter(function (m) { return m.rangeId === g.iron; }));
    });

    var has = mm > 0;
    var skipped = {};
    var groupInfo = [];
    KEEP_GROUPS.forEach(function (g) {
      var skip = false;
      if (has && supportBBox[g.id]) {
        KEEP_GROUPS.forEach(function (other) {
          if (!ironBBox[other.id]) return;
          if (overlaps(supportBBox[g.id], expandBox(ironBBox[other.id], mm, mode))) skip = true;
        });
      }
      skipped[g.id] = skip;
      groupInfo.push(g.label + (skip ? ' 跳过' : ' 保留'));
    });

    var before = bindMoves(allBefore.map(cloneMove), entries);
    var afterEntries = cloneEntries(entries);
    var afterMoves = allBefore.map(cloneMove);
    KEEP_GROUPS.forEach(function (g) {
      if (!skipped[g.id]) return;
      var range = parsed.ranges.filter(function (r) { return r.id === g.support; })[0];
      afterMoves.forEach(function (m) {
        if (m.rangeId === g.support && hasE(m.raw)) m.role = 'skipped';
        else if (m.rangeId === g.support) m.role = 'travel';
      });
      afterEntries.forEach(function (e) {
        if (range && e.lineNo >= range.lineStart && e.lineNo <= range.lineEnd && /^G[0-3]\s/.test(e.text.trim())) {
          e.cls = 'removed';
          e.tag = '整组跳过';
        }
      });
    });
    bindMoves(before, entries);
    bindMoves(afterMoves, afterEntries);

    return pack(
      { code: cloneEntries(entries), moves: before, stats: [stat('留白', mm.toFixed(1) + ' mm'), stat('跳过', '0 组')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('留白', mm.toFixed(1) + ' mm · ' + mode, 'amber'),
          stat('整组跳过', groupInfo.filter(function (s) { return s.indexOf('跳过') >= 0; }).length + ' / 2 组', 'red'),
          stat('明细', groupInfo.join(' · '))
        ]
      },
      {
        legend: [
          { tone: 'blue-line', label: '熨烫面路径' },
          { tone: 'green-line', label: '支撑面涂胶（照常）' },
          { tone: 'red-line', label: '整组跳过' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '按内核 model_iface.rs：支撑涂胶组 bbox 与留白外框相交就整组跳过（不是按距离逐段裁剪）。bbox = 熨烫 bbox 四边外扩；centroid = 以熨烫中心为心、半边长为留白值的方框。'
      }
    );
  }

  /* =========================================================
   * 3. 边缘带条数 / 抬起高度（用支撑面涂胶段近似几何）
   * ========================================================= */

  function prepareEdge(parsed, input) {
    var lines = Math.max(0, Math.floor(Number(input.lines)));
    var lift = Math.max(0, Number(input.lift));
    var ids = ['interface1'];
    var entries = collectEntries(parsed, ids);
    var baseMoves = collectMoves(parsed, ids, function () { return 'glue'; });
    var before = bindMoves(baseMoves.map(cloneMove), entries);
    var active = lines > 0 && lift > 0;

    var bbox = bboxOfMoves(baseMoves);
    var pitch = 0.5; // 示意线距（mm）
    var shortSide = Math.min(bbox.maxX - bbox.minX, bbox.maxY - bbox.minY);
    var band = Math.min(lines * pitch, shortSide / 2);

    var afterEntries = [];
    var lineState = {};
    var afterMoves = [];
    var raised = 0;
    var prevBand = false;
    var lineMap = {};
    // 先给 baseMoves 按行号分组（圆弧一条行会产生多条子 move）
    var movesByLine = {};
    baseMoves.forEach(function (m) {
      if (!movesByLine[m.lineNo]) movesByLine[m.lineNo] = [];
      movesByLine[m.lineNo].push(m);
    });

    entries.forEach(function (e) {
      var ms = movesByLine[e.lineNo];
      if (ms && /^G[0-3]\s/.test(e.text.trim())) {
        var inBand = false;
        if (active) {
          ms.forEach(function (m) {
            var mx = (m.x1 + m.x2) / 2, my = (m.y1 + m.y2) / 2;
            var d = Math.min(mx - bbox.minX, bbox.maxX - mx, my - bbox.minY, bbox.maxY - my);
            if (d < band) inBand = true;
          });
        }
        if (active && inBand && !prevBand) {
          afterEntries.push({ text: 'G1 Z' + (LAYER_Z + lift).toFixed(2) + ' ; 改编：边缘带抬笔', tag: '抬笔 Z+' + lift.toFixed(1), cls: 'added', lineNo: e.lineNo });
        } else if (active && !inBand && prevBand) {
          afterEntries.push({ text: 'G1 Z' + LAYER_Z.toFixed(2) + ' ; 改编：离开边缘带回落', tag: '回落', cls: 'added', lineNo: e.lineNo });
        }
        prevBand = active ? inBand : false;
        var idx = afterEntries.length;
        var ent = { text: e.text, tag: '', cls: '', lineNo: e.lineNo };
        if (active && inBand) {
          ent.cls = 'changed';
          ent.tag = '抬笔 +' + lift.toFixed(1) + ' mm';
          raised += ms.length;
        }
        afterEntries.push(ent);
        lineMap[e.lineNo] = idx;
      } else {
        afterEntries.push({ text: e.text, tag: '', cls: '', lineNo: e.lineNo });
      }
    });

    baseMoves.forEach(function (m) {
      var c = cloneMove(m);
      var lifted = false;
      if (active) {
        var mx = (m.x1 + m.x2) / 2, my = (m.y1 + m.y2) / 2;
        var d = Math.min(mx - bbox.minX, bbox.maxX - mx, my - bbox.minY, bbox.maxY - my);
        lifted = d < band;
      }
      c.role = lifted ? 'raised' : 'glue';
      if (lifted) c.z = LAYER_Z + lift;
      c.codeIdx = lineMap[m.lineNo] != null ? lineMap[m.lineNo] : 0;
      afterMoves.push(c);
    });

    return pack(
      { code: cloneEntries(entries), moves: before, stats: [stat('条数', lines + ' 条'), stat('抬起', lift.toFixed(1) + ' mm')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('条数 × 线距', lines + ' × 0.5 ≈ ' + (lines * pitch).toFixed(1) + ' mm', 'amber'),
          stat('实际带宽', active ? band.toFixed(2) + ' mm' : '未启用', active ? 'amber' : 'gray'),
          stat('抬笔段', active ? raised + ' 段' : '任一为 0 → 不生效', active ? 'amber' : 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '涂胶段（低位）' },
          { tone: 'amber-line', label: '边缘带（照涂 + 抬笔）' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '用切片里支撑面涂胶段的包围盒边界近似「边缘带」（真实内核按涂胶网格到未涂胶区的距离算）；带宽 = 条数 × 线距（示意 0.5 mm），最多半张面；条数与抬起高度同时 > 0 才生效。'
      }
    );
  }

  /* =========================================================
   * 4. 高度 / Z 抬升 / Z 偏移
   * ========================================================= */

  var BASE_GLUE_LOW = 4.55;

  function prepareRaise(parsed, value, key) {
    var ids = key === 'wiping.swap_hop_height' ? ['swap', 'glue', 'post'] : ['glue'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function (m) {
      if (key === 'wiping.swap_hop_height' && m.rangeId === 'swap') return 'travel';
      return m.z <= 4.9 ? 'glue' : 'travel';
    });
    bindMoves(beforeMoves, entries);
    var beforeEntries = cloneEntries(entries);

    var afterEntries = cloneEntries(entries);
    var afterMoves = beforeMoves.map(cloneMove);
    var lineRule = null;
    var statLabel = '';
    var statValue = '';

    if (key === 'toolhead.glue_z_offset') {
      var delta = -Number(value); // 正数=往下压
      afterMoves.forEach(function (m) { m.z += delta; m.role = 'glue'; });
      lineRule = function (text) {
        return text.replace(/^(G1 Z)([-\d.]+)/, function (_, a, z) { return a + (parseFloat(z) + delta).toFixed(2); });
      };
      statLabel = '涂胶 Z 偏移'; statValue = (delta >= 0 ? '+' : '') + delta.toFixed(2) + ' mm（往下压）';
    } else if (key === 'toolhead.offset.z') {
      var dz = Number(value);
      afterMoves.forEach(function (m) { m.z += dz; m.role = m.z > 6 ? 'raised' : 'glue'; });
      lineRule = function (text) {
        return text.replace(/^(G1 Z)([-\d.]+)/, function (_, a, z) { return a + (parseFloat(z) + dz).toFixed(2); });
      };
      statLabel = '笔尖 Z 偏移'; statValue = '+' + dz.toFixed(2) + ' mm';
    } else if (key === 'wiping.glue_inter_model_lift_height') {
      var h = Number(value);
      afterMoves.forEach(function (m) {
        if (m.z > 4.9) { m.z = BASE_GLUE_LOW + h; m.role = 'raised'; }
      });
      lineRule = function (text) {
        return text.replace(/^(G1 Z)([-\d.]+)/, function (_, a, z) {
          var zz = parseFloat(z);
          return a + (zz > 4.9 ? (BASE_GLUE_LOW + h).toFixed(2) : zz.toFixed(2));
        });
      };
      statLabel = '空驶抬升'; statValue = h.toFixed(1) + ' mm';
    } else if (key === 'wiping.glue_z_lift_height' || key === 'wiping.glue_z_lift_height_first_layers') {
      var liftH = Number(value);
      afterMoves.forEach(function (m) {
        if (m.z > 4.9) { m.z = liftH; m.role = 'raised'; }
      });
      lineRule = function (text) {
        return text.replace(/^(G1 Z)([-\d.]+)/, function (_, a, z) {
          var zz = parseFloat(z);
          return a + (zz > 4.9 ? liftH.toFixed(2) : zz.toFixed(2));
        });
      };
      statLabel = '涂胶前后抬笔'; statValue = liftH.toFixed(1) + ' mm';
    } else if (key === 'wiping.swap_hop_height') {
      var hop = Number(value);
      var targetZ = (LAYER_Z + hop).toFixed(2);
      // 只改换笔段的螺旋 Z 行（G3 Z1.6 ...）
      afterEntries.forEach(function (e) {
        if (e.lineNo < 5324 || e.lineNo > 5352) return;
        if (/^G3 Z[-\d.]+/.test(e.text.trim())) {
          e.text = e.text.replace(/^(G3 Z)([-\d.]+)/, function (_, a) { return a + targetZ; });
          e.cls = 'changed';
          e.tag = 'z-hop ' + hop.toFixed(1) + ' mm';
        }
      });
      afterMoves.forEach(function (m) {
        if (m.rangeId === 'swap') m.z = LAYER_Z + hop;
      });
      statLabel = '换笔脱层 z-hop'; statValue = hop.toFixed(1) + ' mm';
    }

    if (lineRule) {
      afterEntries.forEach(function (e) {
        var t = e.text.trim();
        if (/^G1 Z[-\d.]+/.test(t)) {
          var nt = lineRule(t);
          if (nt !== t) { e.text = nt; e.cls = 'changed'; e.tag = 'Z 改编'; }
        }
      });
    }
    bindMoves(afterMoves, afterEntries);
    var changedCount = afterEntries.filter(function (e) { return e.cls === 'changed'; }).length;

    return pack(
      { code: beforeEntries, moves: beforeMoves, stats: [stat('原始', '')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat(statLabel || 'Z 变化', statValue || '', 'amber'),
          stat('改写的 Z 行', changedCount + ' 行', 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '低位涂胶' },
          { tone: 'amber-line', label: '抬高 / 抬笔' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '高度示意图按参数语义改写 Z 值（3D 视图里 Z 轴已放大）；真实产物里 Z 还叠加了机型高度基准，这里保留原文数值做相对演示。'
      }
    );
  }

  /* =========================================================
   * 5. X / Y 偏移
   * ========================================================= */

  function prepareOffset(parsed, input) {
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function (m) { return m.z <= 4.9 ? 'glue' : 'travel'; });
    bindMoves(beforeMoves, entries);
    var dx = Number(input.x) || 0;
    var dy = Number(input.y) || 0;
    var afterEntries = cloneEntries(entries);
    afterEntries.forEach(function (e) {
      var t = e.text.trim();
      if (!/^G[0-3]\s/.test(t) || !/[XY]-?[\d.]/.test(t)) return;
      var code = t.split(';')[0];
      var comment = t.slice(code.length);
      var nt = code.replace(/X(-?[\d.]+)/g, function (_, n) { return 'X' + (parseFloat(n) + dx).toFixed(3); })
        .replace(/Y(-?[\d.]+)/g, function (_, n) { return 'Y' + (parseFloat(n) + dy).toFixed(3); });
      if (nt !== code) {
        e.text = nt + comment;
        e.cls = 'changed';
        e.tag = 'X/Y 平移';
      }
    });
    var afterMoves = beforeMoves.map(function (m) {
      var c = cloneMove(m);
      c.x1 += dx; c.x2 += dx; c.y1 += dy; c.y2 += dy;
      return c;
    });
    bindMoves(afterMoves, afterEntries);
    return pack(
      { code: entries, moves: beforeMoves, stats: [stat('原始', 'X/Y 不动')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('笔尖偏移', 'X ' + (dx >= 0 ? '+' : '') + dx.toFixed(2) + ' · Y ' + (dy >= 0 ? '+' : '') + dy.toFixed(2) + ' mm', 'amber'),
          stat('平移行数', afterEntries.filter(function (e) { return e.cls === 'changed'; }).length + ' 行', 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '涂胶路径（偏移后）' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '把切片里涂胶段与空走的 X/Y 按「笔尖偏移」整体平移（示意）；真实内核里这是笔尖相对喷嘴的固定偏差。点「改动前」可看原位置。'
      }
    );
  }

  /* =========================================================
   * 6. 四角高度补偿
   * ========================================================= */

  function readZcomp(state, key) {
    var corners = {};
    var areBed = key.indexOf('_bed_') >= 0;
    var arePatch = key.indexOf('_patch_') >= 0;
    var suffix = ['bl', 'br', 'fl', 'fr'];
    if (areBed || arePatch) {
      suffix.forEach(function (s) {
        var k = 'wiping.glue_z_compensation_' + (arePatch ? 'patch_' : 'bed_') + s;
        corners[s] = Number(state[k]) || 0;
      });
      var activeSuffix = key.slice(-2);
      var enabled = true;
      var mode = arePatch ? 'patch' : 'bed';
      return { corners: corners, enabled: enabled, mode: mode, key: key, active: activeSuffix };
    }
    if (key === 'wiping.glue_z_compensation_mode') {
      return {
        corners: { bl: 0.04, br: -0.02, fl: 0.02, fr: 0 }, enabled: true,
        mode: state[key] === 'patch' ? 'patch' : 'bed', key: key, active: null
      };
    }
    // enabled 开关
    return {
      corners: { bl: 0.04, br: 0, fl: 0, fr: 0 },
      enabled: !!state[key], mode: 'bed', key: key, active: null
    };
  }

  function prepareZcomp(parsed, input) {
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function (m) { return m.z <= 4.9 ? 'glue' : 'travel'; });
    bindMoves(beforeMoves, entries);
    var corners = input.corners || {};
    var enabled = input.enabled !== false;

    // 识别人工分组（用 ;MKP_GROUP_BEGIN 的行号切段）
    var groupStarts = parsed.lines.filter(function (l) { return l.text.indexOf(';MKP_GROUP_BEGIN') === 0; }).map(function (l) { return l.lineNo; });
    function groupOf(lineNo) {
      var g = 0;
      for (var i = 0; i < groupStarts.length; i++) if (lineNo >= groupStarts[i]) g = i + 1;
      return g;
    }
    var boxes = {};
    function boxFor(m) {
      var g = input.mode === 'patch' ? groupOf(m.lineNo) : 0;
      if (!boxes[g]) {
        var ms = beforeMoves.filter(function (x) { return (input.mode === 'patch' ? groupOf(x.lineNo) : 0) === g && x.z <= 4.9; });
        boxes[g] = bboxOfMoves(ms);
      }
      return boxes[g];
    }
    function dzAt(m) {
      if (!enabled) return 0;
      var b = boxFor(m);
      if (!b) return 0;
      var mx = (m.x1 + m.x2) / 2, my = (m.y1 + m.y2) / 2;
      var tx = (mx - b.minX) / Math.max(b.maxX - b.minX, 1e-6);
      var ty = (my - b.minY) / Math.max(b.maxY - b.minY, 1e-6);
      tx = Math.max(0, Math.min(1, tx)); ty = Math.max(0, Math.min(1, ty));
      var bl = Number(corners.bl) || 0, br = Number(corners.br) || 0;
      var fl = Number(corners.fl) || 0, fr = Number(corners.fr) || 0;
      return (1 - tx) * (1 - ty) * bl + tx * (1 - ty) * br + (1 - tx) * ty * fl + tx * ty * fr;
    }

    var afterMoves = beforeMoves.map(function (m) {
      var c = cloneMove(m);
      var dz = dzAt(m);
      c.z += dz;
      if (m.role === 'glue') {
        if (dz > 0.004) c.role = 'raised';
        else if (dz < -0.004) c.role = 'lower';
      }
      c.dz = dz;
      return c;
    });
    var afterEntries = cloneEntries(entries);
    var cSummary = ['bl', 'br', 'fl', 'fr'].filter(function (s) { return Number(corners[s]); })
      .map(function (s) { return ({ bl: '后左', br: '后右', fl: '前左', fr: '前右' }[s]) + ' ' + (corners[s] > 0 ? '+' : '') + Number(corners[s]).toFixed(2); });
    var infoLine = '; 改编：四角补偿 ' + (enabled ? (cSummary.join(' / ') || '全 0') : '总开关关闭') + ' · ' + (input.mode === 'patch' ? '涂胶面范围' : '热床范围');
    afterEntries.push({ text: infoLine, tag: '补偿信息', cls: 'added', lineNo: 0 });
    bindMoves(afterMoves, afterEntries);
    var changedMoves = afterMoves.filter(function (m) { return Math.abs(m.dz || 0) > 0.004; }).length;

    return pack(
      { code: entries, moves: beforeMoves, stats: [stat('四角补偿', '未应用')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('四角补偿', enabled ? (cSummary.join(' / ') || '全 0') : '总开关关闭', enabled ? 'amber' : 'gray'),
          stat('范围', input.mode === 'patch' ? '每块涂胶面各算' : '整张热床', 'gray'),
          stat('受影响的涂胶段', changedMoves + ' 段', changedMoves ? 'amber' : 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '标记为涂胶' },
          { tone: 'amber-line', label: '被抬高（+Z）' },
          { tone: 'blue-line', label: '被压低（−Z）' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '把四个角的补偿值按双线性插值加到涂胶 Z 上（示意）；内核按 bed / patch 两种范围选整床或每块涂胶区。数值很小（0.0x mm），3D 视图里才是主要观察面。'
      }
    );
  }

  /* =========================================================
   * 7. 速度类
   * ========================================================= */

  function speedTarget(key) {
    if (key === 'toolhead.speed_limit') return { ids: ['glue'], fromF: 3900, label: '涂胶速度' };
    if (key === 'wiping.bed_glue_speed') return { ids: ['glue'], fromF: 3900, label: '预涂胶速度' };
    if (key === 'toolhead.small_feature_factor' || key === 'wiping.small_feature_factor') {
      return { ids: ['glue'], fromF: 3900, label: '小特征速度' };
    }
    if (key === 'wiping.glue_travel_speed') return { ids: ['glue'], fromF: 42000, label: '段间横移速度' };
    if (key === 'wiping.tower_glue_layer_speed') return { ids: ['tower'], fromF: 2100, label: '涂胶面层塔速' };
    if (key === 'wiping.tower_rib_speed_value') return { ids: ['tower'], fromF: 2100, label: '斜肋速度' };
    if (key === 'wiping.tower_travel_speed') return { ids: ['tower'], fromF: 2100, label: '塔上擦嘴空走', travelOnly: true };
    if (key === 'wiping.wipetower_speed') return { ids: ['tower'], fromF: 2100, label: '塔体速度' };
    return { ids: ['glue'], fromF: 3900, label: '速度' };
  }

  function prepareSpeed(parsed, value, key) {
    var target = speedTarget(key);
    var ids = target.ids;
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function (m) {
      if (ids[0] === 'tower') return 'tower';
      return m.z <= 4.9 ? 'glue' : 'travel';
    });
    bindMoves(beforeMoves, entries);
    var newF;
    if (key === 'toolhead.small_feature_factor' || key === 'wiping.small_feature_factor') {
      newF = Math.max(60, Math.round(target.fromF * Number(value)));
    } else {
      newF = Math.max(60, Math.round(Number(value) * 60));
    }
    var tol = Math.max(60, target.fromF * 0.06);
    var afterEntries = cloneEntries(entries);
    var changed = 0;
    var afterMoves = beforeMoves.map(cloneMove);
    var extraNote = '';
    if (target.travelOnly) {
      // 这份切片里空走擦嘴移动没有自己的 F，继承的是塔体 F2100；示例给这些「不带 E 的移动行」单独补上 F 值
      var travelLines = {};
      beforeMoves.forEach(function (m) {
        var raw = m.raw || '';
        if (/^G1\s/.test(raw.trim()) && /[XY]-?[\d.]/.test(raw) && !/\sE-?[\d.]/.test(raw)) travelLines[m.lineNo] = true;
      });
      afterEntries.forEach(function (e) {
        if (!travelLines[e.lineNo]) return;
        var t = e.text;
        var nt = /\sF-?[\d.]+/.test(t)
          ? t.replace(/\sF-?[\d.]+/, ' F' + newF.toFixed(1))
          : t + ' F' + newF.toFixed(1);
        if (nt !== t) {
          e.text = nt;
          e.cls = 'changed';
          e.tag = 'F ' + target.fromF + '→' + newF;
          changed++;
        }
      });
      afterMoves.forEach(function (m) {
        if (travelLines[m.lineNo]) m.f = newF;
      });
      extraNote = ' 这份切片里空走擦嘴移动原本沿用塔体的 F' + target.fromF + '，示例直接在每条空走行补 F 来代表这个参数（改编）。';
    } else {
      // F 既可能单独一行（G1 F2100），也可能跟在 E/X 后面（G1 E-.21 F5400），都按模态进给值处理
      afterEntries.forEach(function (e) {
        var t = e.text.trim();
        if (!/^G[0-3]\s/.test(t)) return;
        var m = /(^|\s)F(-?[\d.]+)/.exec(t);
        if (!m) return;
        var oldF = parseFloat(m[2]);
        if (Math.abs(oldF - target.fromF) < tol) {
          var nt = e.text.replace(/(^|\s)F(-?[\d.]+)/, function (_, pre) { return pre + 'F' + newF.toFixed(1); });
          if (nt !== e.text) {
            e.text = nt;
            e.cls = 'changed';
            e.tag = 'F ' + target.fromF + '→' + newF;
            changed++;
          }
        }
      });
      afterMoves.forEach(function (m) {
        if (Math.abs(m.f - target.fromF) < tol) m.f = newF;
      });
    }
    bindMoves(afterMoves, afterEntries);
    return pack(
      { code: entries, moves: beforeMoves, stats: [stat(target.label, target.fromF + ' F')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat(target.label, target.fromF + ' → ' + newF + ' F（' + Number(value).toFixed(1) + ' mm/s）', 'amber'),
          stat('改动行数', changed + ' 行', changed ? 'amber' : 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '涂胶线' },
          { tone: 'amber-line', label: '抬笔 / 塔体' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '速度演示会实时改写这段 G-code 里对应的 F（进给）值，路径形状不变；代码区橙色行就是改过的行。F = 速度(mm/s) × 60。回放耗时也按每条移动的 F 实时计算：速度调大，点「重播」会明显变快。' + extraNote
      }
    );
  }

  /* =========================================================
   * 8. 回抽 / 补料（换笔段与收笔段）
   * ========================================================= */

  function prepareRetract(parsed, input, key) {
    var value = input && typeof input === 'object' ? input.value : input;
    var retractVal = input && typeof input === 'object' && input.retract != null ? Number(input.retract) : -5;
    var ids = ['swap', 'glue', 'post'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function (m) {
      if (m.rangeId === 'glue') return m.z <= 4.9 ? 'glue' : 'travel';
      return 'travel';
    });
    bindMoves(beforeMoves, entries);
    var afterEntries = cloneEntries(entries);
    var changed = 0;
    var statV = '';

    afterEntries.forEach(function (e) {
      var t = e.text.trim();
      var m = /^G1 E(-?[\d.]+)(?:\s+F([\d.]+))?/.exec(t);
      if (!m) return;
      var beforeText = e.text;
      var eVal = parseFloat(m[1]);
      var fVal = m[2] ? parseFloat(m[2]) : null;
      var isRetract = eVal < 0;
      var isExtrude = eVal >= 0 && /^G1 E/.test(t);
      var changedThis = false;
      if (key === 'toolhead.MKP_retract' && isRetract) {
        e.text = e.text.replace(/^(G1 E)(-?[\d.]+)/, function (_, a) { return a + Number(value).toFixed(2); });
        changedThis = true;
        statV = '回抽 E = ' + Number(value).toFixed(2) + ' mm';
      } else if ((key === 'toolhead.MKP_retract_speed' || key === 'wiping.tower_leave_wipe_speed') && isRetract) {
        var nf = Math.round(Number(value) * 60);
        e.text = e.text.replace(/F([\d.]+)/, 'F' + nf.toFixed(1));
        changedThis = true;
        statV = '回抽速度 = ' + Number(value).toFixed(0) + ' mm/s（F' + nf + '）';
      } else if (key === 'toolhead.MKP_extrude' && isExtrude) {
        var autoE = Math.max(0, Math.abs(retractVal) + 0.5);
        var targetE = Number(value) === 0 ? autoE : Number(value);
        e.text = e.text.replace(/^(G1 E)(-?[\d.]+)/, function (_, a) { return a + targetE.toFixed(2); });
        changedThis = true;
        statV = Number(value) === 0
          ? '补回 E = 自动 ' + autoE.toFixed(2) + ' mm（|收笔回抽 ' + retractVal.toFixed(1) + '| + 0.5）'
          : '补回 E = ' + targetE.toFixed(2) + ' mm';
      } else if (key === 'toolhead.MKP_extrude_speed' && isExtrude) {
        var nf2 = Math.round(Number(value) * 60);
        e.text = e.text.replace(/F([\d.]+)/, 'F' + nf2.toFixed(1));
        changedThis = true;
        statV = '补回速度 = ' + Number(value).toFixed(0) + ' mm/s（F' + nf2 + '）';
      } else if (key === 'toolhead.MKP_extrude_spread' && isRetract) {
        if (value) {
          e.text = e.text.replace(/\s*;.*$/, '') + ' ; 改编：补料分摊到擦料移动';
          changedThis = true;
        }
        statV = value ? '补料分摊到擦料路' : '补料原地挤在笔尖';
      }
      if (changedThis && e.text !== beforeText) { e.cls = 'changed'; e.tag = 'E/F 改编'; changed++; }
      else if (e.text === beforeText && changedThis) statV = '值与原产物相同，未改动（换一个值试试）';
    });
    var afterMoves = beforeMoves.map(cloneMove);
    bindMoves(afterMoves, afterEntries);
    return pack(
      { code: entries, moves: beforeMoves, stats: [stat('原始回抽/补料', '见代码区')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('改编', statV || '未改动', 'amber'),
          stat('改动行数', changed + ' 行', 'gray')
        ]
      },
      {
        legend: [
          { tone: 'green-line', label: '涂胶线（对照）' },
          { tone: 'gray-dash', label: '换笔 / 收笔空走' }
        ],
        note: '回抽 / 补料作用在换笔与收笔的 E 行上，路径形状不变，重点看代码区的 E 与 F。'
      }
    );
  }

  /* =========================================================
   * 9. 支撑面熨烫（覆盖阈值 / 挤出上限 / 开关）
   * ========================================================= */

  function readIroning(state, key) {
    return {
      key: key,
      mode: state['wiping.ironing_mode'],
      coverage: Number(state['wiping.ironing_coverage_threshold']),
      eLimit: Number(state['wiping.ironing_e_sum_limit'])
    };
  }

  function prepareIroning(parsed, input) {
    var ids = ['interface1', 'ironing1', 'interface2', 'ironing2'];
    var entries = collectEntries(parsed, ids);
    var baseMoves = collectMoves(parsed, ids, function (m) {
      if (!hasE(m.raw)) return 'travel';
      return m.rangeId.indexOf('ironing') === 0 ? 'ironing' : 'support';
    });
    bindMoves(baseMoves, entries);

    var groups = KEEP_GROUPS.map(function (g) {
      var ironMoves = baseMoves.filter(function (m) { return m.rangeId === g.iron && m.role === 'ironing'; });
      var supMoves = baseMoves.filter(function (m) { return m.rangeId === g.support && m.role === 'support'; });
      var ironLen = 0, supLen = 0, eSum = 0;
      ironMoves.forEach(function (m) {
        ironLen += Math.hypot(m.x2 - m.x1, m.y2 - m.y1);
        eSum += Math.max(0, m.e || 0);
      });
      supMoves.forEach(function (m) { supLen += Math.hypot(m.x2 - m.x1, m.y2 - m.y1); });
      var coverage = (ironLen + supLen) > 0 ? (ironLen / (ironLen + supLen)) * 100 : 0;
      return { g: g, coverage: coverage, eSum: eSum, ironLen: ironLen };
    });

    var mode, coverageThreshold, eLimit;
    if (input.key === 'wiping.ironing_mode') {
      mode = input.mode; coverageThreshold = input.coverage; eLimit = input.eLimit;
    } else if (input.key === 'wiping.ironing_coverage_threshold') {
      mode = input.mode; coverageThreshold = input.coverage; eLimit = input.eLimit;
    } else {
      mode = input.mode; coverageThreshold = input.coverage; eLimit = input.eLimit;
    }

    var kept = {};
    groups.forEach(function (gi) {
      var keep = true;
      if (mode === 'off') {
        keep = false;
      } else {
        // 开启 / 自动：挤出超过上限就不熨这一块；覆盖率不够就回退支撑面（两条独立生效）
        if (eLimit > 0 && gi.eSum > eLimit) keep = false;
        if (keep && gi.coverage < coverageThreshold) keep = false;
      }
      kept[gi.g.id] = keep;
    });

    var before = baseMoves.map(cloneMove);
    var afterEntries = cloneEntries(entries);
    var afterMoves = baseMoves.map(function (m) {
      var c = cloneMove(m);
      var gid = m.rangeId.indexOf('ironing') === 0 ? m.rangeId.replace('ironing', '') : m.rangeId.replace('interface', '');
      if (c.role === 'ironing' && !kept[gid]) c.role = 'skipped';
      return c;
    });
    KEEP_GROUPS.forEach(function (g) {
      if (kept[g.id]) return;
      var range = parsed.ranges.filter(function (r) { return r.id === g.iron; })[0];
      if (!range) return;
      afterEntries.forEach(function (e) {
        if (e.lineNo >= range.lineStart && e.lineNo <= range.lineEnd && /^G[0-3]\s/.test(e.text.trim()) && /\sE-?[\d.]/.test(e.text)) {
          e.cls = 'removed';
          e.tag = '熨烫回退';
        }
      });
    });
    bindMoves(before, entries);
    bindMoves(afterMoves, afterEntries);
    var keptN = KEEP_GROUPS.filter(function (g) { return kept[g.id]; }).length;
    var maxCoverage = Math.max.apply(null, groups.map(function (gi) { return gi.coverage; }));
    var minCoverage = Math.min.apply(null, groups.map(function (gi) { return gi.coverage; }));
    var maxE = Math.max.apply(null, groups.map(function (gi) { return gi.eSum; }));

    var hints = [];
    if (mode === 'off') {
      hints.push('当前「支撑面熨烫」= 关闭：所有熨烫路径先被移除，打开它后阈值/上限才看得到效果');
    } else {
      if (input.key === 'wiping.ironing_coverage_threshold') {
        if (coverageThreshold > maxCoverage) {
          hints.push('阈值高于本切片最高覆盖率 ' + maxCoverage.toFixed(0) + '%，两组都回退；往下拖到它以下可看保留');
        } else if (coverageThreshold <= minCoverage) {
          hints.push('阈值不高于本切片最低覆盖率 ' + minCoverage.toFixed(0) + '%，两组都保留；往上拖可看回退');
        }
      }
      if (input.key === 'wiping.ironing_e_sum_limit') {
        if (eLimit > maxE) {
          hints.push('上限高于本切片最大挤出量 ' + maxE.toFixed(2) + ' mm，暂时不触发回退；往下拖到 ' + maxE.toFixed(2) + ' 以下可看整组回退');
        }
      }
      if (mode === 'auto' && input.key !== 'wiping.ironing_e_sum_limit' && eLimit > maxE) {
        hints.push('「支撑面熨烫」= 自动，按挤出上限判断；当前上限 ' + eLimit + ' 高于本切片最大挤出量 ' + maxE.toFixed(2) + ' mm');
      }
    }

    var baseNote = '熨烫路径按支撑面涂胶组配成 A/B 两组；覆盖率 = 熨烫长度 /（熨烫 + 支撑）长度（示意，内核按实际覆盖几何算）；挤出量按切片里 G1 的正 E 求和。关闭 = 移除全部熨烫；开启 / 自动时，挤出量超过上限或覆盖率低于阈值的组会回退成支撑面。';

    return pack(
      { code: cloneEntries(entries), moves: before, stats: [stat('熨烫路径', '2 / 2 组')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('熨烫开关', mode === 'off' ? '关闭（全部移除）' : (mode === 'auto' ? '自动' : '开启'), mode === 'off' ? 'red' : 'blue'),
          stat('保留熨烫组', keptN + ' / 2 组', keptN ? 'blue' : 'red'),
          stat('覆盖', groups.map(function (gi) { return gi.g.id + ' ' + gi.coverage.toFixed(0) + '%'; }).join(' · ') + '（阈值 ' + coverageThreshold + '%）'),
          stat('挤出量', groups.map(function (gi) { return gi.g.id + ' ' + gi.eSum.toFixed(2); }).join(' · ') + ' mm（上限 ' + eLimit + '）')
        ]
      },
      {
        legend: [
          { tone: 'blue-line', label: '熨烫面路径' },
          { tone: 'green-line', label: '支撑面涂胶（回退用）' },
          { tone: 'red-line', label: '熨烫被回退 / 移除' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: baseNote + (hints.length ? ' ' + hints.join('；') + '。' : '')
      }
    );
  }

  /* =========================================================
   * 10. 擦料塔（位置 / 挤出倍率）
   * ========================================================= */

  var TOWER_ORIGIN = { x: 26.737, y: 26.737 };

  function prepareTower(parsed, value, key) {
    var ids = ['tower'];
    var entries = collectEntries(parsed, ids);
    var beforeMoves = collectMoves(parsed, ids, function () { return 'tower'; });
    bindMoves(beforeMoves, entries);
    var afterEntries = cloneEntries(entries);
    var afterMoves = beforeMoves.map(cloneMove);
    var changed = 0;
    var statLabel = '', statValue = '';

    if (key === 'wiping.wiper_x' || key === 'wiping.wiper_y') {
      var axis = key === 'wiping.wiper_x' ? 'x' : 'y';
      var delta = Number(value) - (axis === 'x' ? TOWER_ORIGIN.x : TOWER_ORIGIN.y);
      afterEntries.forEach(function (e) {
        var t = e.text.trim();
        if (!/^G[0-3]\s/.test(t)) return;
        var code = t.split(';')[0];
        var comment = t.slice(code.length);
        var re = axis === 'x' ? /X(-?[\d.]+)/g : /Y(-?[\d.]+)/g;
        var nt = code.replace(re, function (_, n) { return (axis === 'x' ? 'X' : 'Y') + (parseFloat(n) + delta).toFixed(3); });
        if (nt !== code) {
          e.text = nt + comment;
          e.cls = 'changed';
          e.tag = (axis === 'x' ? 'X ' : 'Y ') + (delta >= 0 ? '+' : '') + delta.toFixed(2) + ' mm';
          changed++;
        }
      });
      afterMoves.forEach(function (m) {
        if (axis === 'x') { m.x1 += delta; m.x2 += delta; } else { m.y1 += delta; m.y2 += delta; }
      });
      statLabel = axis === 'x' ? '擦料塔 X' : '擦料塔 Y';
      statValue = Number(value).toFixed(0) + ' mm（平移 ' + (delta >= 0 ? '+' : '') + delta.toFixed(2) + ' mm）';
    } else {
      var ratio = Number(value);
      afterEntries.forEach(function (e) {
        var t = e.text.trim();
        var mm = /^G1 .*\sE(-?[\d.]+)/.exec(t);
        if (!mm) return;
        var oldE = parseFloat(mm[1]);
        if (oldE <= 0) return;
        var nt = t.replace(/(\sE)(-?[\d.]+)/, function (_, a) { return a + (oldE * ratio).toFixed(4); });
        if (nt !== t) {
          e.text = nt;
          e.cls = 'changed';
          e.tag = 'E ×' + ratio.toFixed(2);
          changed++;
        }
      });
      afterMoves.forEach(function (m) {
        if (m.e > 0) m.e *= ratio;
      });
      statLabel = key === 'wiping.tower_extrude_ratio' ? '挤出倍率' : '首层流量';
      statValue = ratio.toFixed(2) + ' ×';
    }

    bindMoves(afterMoves, afterEntries);
    return pack(
      { code: entries, moves: beforeMoves, stats: [stat('原始塔片', '')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat(statLabel, statValue, 'amber'),
          stat('改动行数', changed + ' 行', 'gray')
        ]
      },
      {
        legend: [{ tone: 'amber-line', label: '擦料塔片路径' }],
        note: '用切片里这一层擦料塔的 24 条路径演示：位置参数会整体平移塔片，挤出/流量参数会改 E 值（塔片尺寸与形状不变，示意）。'
      }
    );
  }

  /* =========================================================
   * 11. 润笔（prime）与涂胶重复遍数
   * ========================================================= */

  function readPrime(state, key) {
    return { enabled: !!state['wiping.prime_enabled'], length: Number(state['toolhead.prime_length']) };
  }

  function preparePrime(parsed, input) {
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var baseMoves = collectMoves(parsed, ids, function (m) { return m.z <= 4.9 ? 'glue' : 'travel'; });
    bindMoves(baseMoves, entries);
    var before = baseMoves.map(cloneMove);
    var len = input.enabled ? Number(input.length) : 0;
    var glueMoves = baseMoves.filter(function (m) { return m.role === 'glue'; });
    var primeMoves = [];
    var acc = 0;
    for (var i = 0; i < glueMoves.length && acc < len; i++) {
      var m = glueMoves[i];
      var d = Math.hypot(m.x2 - m.x1, m.y2 - m.y1);
      var c = cloneMove(m);
      c.role = 'prime';
      primeMoves.push(c);
      acc += d;
    }
    var afterEntries = [];
    var insertAt = 0;
    // 插到 glue 段开头（在换笔准备之前）
    var primeTextLines = [];
    primeMoves.forEach(function (m) {
      primeTextLines.push('G1 X' + m.x2.toFixed(3) + ' Y' + m.y2.toFixed(3) + ' ; 改编：润笔重复段');
    });
    if (len > 0 && primeMoves.length) {
      afterEntries.push({ text: '; 改编：润笔重复 ' + acc.toFixed(1) + ' mm（' + primeMoves.length + ' 段）', tag: '润笔', cls: 'added', lineNo: 0 });
      primeTextLines.forEach(function (t) {
        afterEntries.push({ text: t, tag: '润笔', cls: 'added', lineNo: 0 });
      });
    }
    var map = {};
    entries.forEach(function (e) {
      map[e.lineNo] = afterEntries.length;
      afterEntries.push({ text: e.text, tag: '', cls: '', lineNo: e.lineNo });
    });
    var afterMoves = primeMoves.map(function (m, i) {
      var c = cloneMove(m);
      c.codeIdx = (len > 0 && primeMoves.length) ? i + 1 : -1; // codeIdx 在下面修正
      c.role = 'prime';
      return c;
    }).concat(baseMoves.map(function (m) {
      var c = cloneMove(m);
      c.codeIdx = map[m.lineNo] != null ? map[m.lineNo] : 0;
      return c;
    }));
    if (len > 0 && primeMoves.length) {
      var offset = 1; // 注释行
      afterMoves.forEach(function (m) {
        if (m.role === 'prime') m.codeIdx = offset + (m.codeIdx >= 0 ? m.codeIdx - 1 : 0);
      });
      // 上面的 codeIdx 简化：直接按插入顺序重绑
      var k = 0;
      afterMoves.forEach(function (m) { if (m.role === 'prime') m.codeIdx = 1 + (k++); });
    } else {
      afterMoves.forEach(function (m) { if (m.role === 'prime') m.codeIdx = -1; });
    }

    return pack(
      { code: entries, moves: before, stats: [stat('润笔', input.enabled ? '关（0 mm）' : '总开关关闭')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('润笔重复', len > 0 ? acc.toFixed(1) + ' mm · ' + primeMoves.length + ' 段' : '无', len > 0 ? 'cyan' : 'gray'),
          stat('长度设置', input.enabled ? Number(input.length).toFixed(0) + ' mm' : '总开关关闭', 'gray')
        ]
      },
      {
        legend: [
          { tone: 'cyan-line', label: '润笔重复段' },
          { tone: 'green-line', label: '正式涂胶' },
          { tone: 'gray-dash', label: '空走' }
        ],
        note: '润笔在切片里没有单独一段，这里用涂胶开头重复走 `prime_length` 毫米来表示（改编）；真实路径由后处理生成。'
      }
    );
  }

  function preparePasses(parsed, count) {
    var n = Math.max(1, Math.round(Number(count)));
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var baseMoves = collectMoves(parsed, ids, function (m) { return m.z <= 4.9 ? 'glue' : 'travel'; });
    bindMoves(baseMoves, entries);
    var before = baseMoves.map(cloneMove);
    var afterEntries = [];
    var afterMoves = [];
    for (var p = 0; p < n; p++) {
      if (p > 0) afterEntries.push({ text: '; 改编：第 ' + (p + 1) + ' 遍涂胶（重复前一遍路径）', tag: '第 ' + (p + 1) + ' 遍', cls: 'added', lineNo: 0 });
      var startIdx = afterEntries.length;
      entries.forEach(function (e) {
        afterEntries.push({ text: e.text, tag: p > 0 ? '第 ' + (p + 1) + ' 遍' : '', cls: p > 0 ? 'added' : '', lineNo: e.lineNo });
      });
      var lineMap = {};
      entries.forEach(function (e, i) { if (lineMap[e.lineNo] == null) lineMap[e.lineNo] = startIdx + i; });
      baseMoves.forEach(function (m) {
        var c = cloneMove(m);
        c.role = m.role === 'travel' ? 'travel' : (p % 2 === 0 ? 'glue' : 'raised');
        if (c.role === 'raised') c.role = 'glue'; // 同色，靠代码区分遍数
        c.codeIdx = lineMap[m.lineNo] != null ? lineMap[m.lineNo] : startIdx;
        afterMoves.push(c);
      });
    }
    return pack(
      { code: entries, moves: before, stats: [stat('涂胶遍数', '1 遍')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('涂胶遍数', n + ' 遍', n > 1 ? 'amber' : 'gray'),
          stat('总移动段', afterMoves.length + ' 段', 'gray')
        ]
      },
      {
        legend: [{ tone: 'green-line', label: '涂胶移动（同一路径重复）' }, { tone: 'gray-dash', label: '空走' }],
        note: '涂多遍就是同一块区域再走一遍（内核逐遍重发路径）；这里把切片里的整个涂胶组重复 N 遍，代码区叠加 N 份，好比较耗时。'
      }
    );
  }

  /* =========================================================
   * 12. 组末等待（G4 插入）
   * ========================================================= */

  function prepareWait(parsed, seconds, key) {
    var ids = ['glue'];
    var entries = collectEntries(parsed, ids);
    var baseMoves = collectMoves(parsed, ids, function (m) { return m.z <= 4.9 ? 'glue' : 'travel'; });
    bindMoves(baseMoves, entries);
    var before = baseMoves.map(cloneMove);
    var sec = Math.max(0, Number(seconds));
    var ms = Math.round(sec * 1000);
    // 找组结束标志行
    var groupEnds = [];
    entries.forEach(function (e, i) {
      if (e.text.indexOf(';MKP_GROUP_END') === 0) groupEnds.push({ lineNo: e.lineNo, idx: i });
    });
    var afterEntries = [];
    var lastGlueLineBefore = {};
    // 对每个组：找它在 entries 中最后一条移动行（role glue）
    groupEnds.forEach(function (ge) {
      var prevGlue = null;
      baseMoves.forEach(function (m) {
        if (m.role === 'glue' && m.lineNo < ge.lineNo) prevGlue = m.lineNo;
      });
      lastGlueLineBefore[ge.lineNo] = prevGlue;
    });

    var waitAtEntry = {}; // entry idx -> dwell ms
    entries.forEach(function (e, i) {
      afterEntries.push({ text: e.text, tag: '', cls: '', lineNo: e.lineNo });
      if (e.text.indexOf(';MKP_GROUP_END') === 0 && ms > 0) {
        afterEntries.push({ text: 'G4 P' + ms + ' ; 改编：组末等待 ' + sec.toFixed(1) + ' s', tag: '等待 ' + sec.toFixed(1) + 's', cls: 'added', lineNo: 0 });
      }
    });
    var map = lineIndexMap(afterEntries);
    var afterMoves = baseMoves.map(function (m) {
      var c = cloneMove(m);
      c.codeIdx = map[m.lineNo] != null ? map[m.lineNo] : 0;
      return c;
    });
    // 把 dwell 挂到每组最后一条 glue 移动上
    if (ms > 0) {
      Object.keys(lastGlueLineBefore).forEach(function (endNo) {
        var ln = lastGlueLineBefore[endNo] | 0;
        afterMoves.forEach(function (m) {
          if (m.lineNo === ln && m.role === 'glue' && !m.dwellMs) m.dwellMs = ms;
        });
      });
    }
    return pack(
      { code: entries, moves: before, stats: [stat('组末等待', '无')] },
      {
        code: afterEntries, moves: afterMoves,
        stats: [
          stat('每组等待', ms > 0 ? sec.toFixed(1) + ' s（G4 P' + ms + '）' : '0 → 不等', ms > 0 ? 'amber' : 'gray'),
          stat('等待组数', ms > 0 ? Object.keys(lastGlueLineBefore).length + ' 组' : '0 组', 'gray')
        ]
      },
      {
        legend: [{ tone: 'green-line', label: '涂胶移动' }, { tone: 'amber-line', label: '组末等待（G4 停顿）' }, { tone: 'gray-dash', label: '空走' }],
        note: '组末等待在真实产物里也是一条 G4 停顿（或按模式自动算）；这里在每个 MKP_GROUP_END 后插入 G4 P<秒×1000>，播放时会在组末停顿对应时间。'
      }
    );
  }

  /* ---------------- 注册 ---------------- */

  var DEMOS = {
    sparse: {
      sliceId: SLICE_HISTORY,
      read: function (state) { return Number(state['wiping.glue_sparse_ratio']); },
      prepare: prepareSparse
    },
    keepout: {
      sliceId: SLICE_LAYER,
      read: function (state) {
        return { mm: Number(state['wiping.ironing_keepout']), mode: state['wiping.ironing_keepout_mode'] };
      },
      prepare: prepareKeepout
    },
    edge: {
      sliceId: SLICE_LAYER,
      read: function (state) {
        return { lines: Number(state['wiping.glue_edge_lines']), lift: Number(state['wiping.glue_edge_lift']) };
      },
      prepare: prepareEdge
    },
    raise: {
      sliceId: SLICE_LAYER,
      read: function (state, key) { return Number(state[key]); },
      prepare: prepareRaise
    },
    offset: {
      sliceId: SLICE_LAYER,
      read: function (state, key) {
        return { x: Number(state['toolhead.offset.x']), y: Number(state['toolhead.offset.y']), axis: key.slice(-1) };
      },
      prepare: prepareOffset
    },
    zcomp: {
      sliceId: SLICE_LAYER,
      read: readZcomp,
      prepare: prepareZcomp
    },
    speed: {
      sliceId: SLICE_LAYER,
      read: function (state, key) { return Number(state[key]); },
      prepare: prepareSpeed
    },
    retract: {
      sliceId: SLICE_LAYER,
      read: function (state, key) {
        return { value: state[key], retract: Number(state['toolhead.MKP_retract']) };
      },
      prepare: prepareRetract
    },
    ironing: {
      sliceId: SLICE_LAYER,
      read: readIroning,
      prepare: prepareIroning
    },
    tower: {
      sliceId: SLICE_LAYER,
      read: function (state, key) { return Number(state[key]); },
      prepare: prepareTower
    },
    prime: {
      sliceId: SLICE_LAYER,
      read: readPrime,
      prepare: preparePrime
    },
    passes: {
      sliceId: SLICE_LAYER,
      read: function (state, key) { return Number(state[key]); },
      prepare: preparePasses
    },
    wait: {
      sliceId: SLICE_LAYER,
      read: function (state, key) { return Number(state[key]); },
      prepare: prepareWait
    }
  };

  window.GcodeDemos = {
    DEMOS: DEMOS,
    get: function (id) { return DEMOS[id] || null; },
    sliceIdFor: function (id) { var d = DEMOS[id]; return d ? d.sliceId : SLICE_LAYER; }
  };
})();
