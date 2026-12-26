/*
 * 125 项参数的「示意图」模板库。
 * 每张卡由 mount(host, item, ctx) 挂一个示意图，返回 { update(), dispose() }；
 * 数据取自 data/rename-map.json + data/params.snapshot.json，数值实时来自 ctx.get(key)。
 */
(function () {
  'use strict';

  var NS = 'http://www.w3.org/2000/svg';
  var SCALE = 6; // 平面示意：1 mm = 6 px

  /* ---------------- 通用 ---------------- */

  function decimalsFor(step) {
    if (!isFinite(step) || step <= 0) return 0;
    if (step < 0.01) return 3;
    if (step < 0.1) return 2;
    if (step < 1) return 1;
    return 0;
  }

  function formatValue(item, v) {
    if (item.valueType === 'bool') return v ? '开启' : '关闭';
    if (item.valueType === 'string') {
      if (item.uiComponent === 'gcode') return String(v == null ? '' : v);
      var c = (item.choices || []).filter(function (x) { return x.value === v; })[0];
      return c ? c.label : String(v == null ? '' : v);
    }
    var n = Number(v);
    if (!isFinite(n)) return '—';
    var s = n.toFixed(decimalsFor(item.step));
    var unit = item.unit || '';
    if (!unit) return s;
    return s + ' ' + unit;
  }

  function quantize(v, item) {
    var s = item.step || 1;
    var q = Math.round((v - item.min) / s) * s + item.min;
    var d = decimalsFor(item.step) + 1;
    return Number(q.toFixed(d));
  }

  function typicalValue(item) {
    var k = item.key;
    var overrides = {
      'wiping.glue_sparse_ratio': 50,
      'wiping.ironing_keepout': 5,
      'wiping.glue_edge_lines': 1,
      'wiping.glue_edge_lift': 0.5,
      // 真实切片里两组熨烫的覆盖是 18% / 43%、挤出量是 0.08 / 0.64 mm：
      // 典型档取能看出差别的值（30% 只回退 A 组；0.5 mm 只回退 B 组）
      'wiping.ironing_coverage_threshold': 30,
      'wiping.ironing_e_sum_limit': 0.5
    };
    if (overrides[k] != null) return quantize(overrides[k], item);
    var dv = Number(item.defaultValue);
    var zeroIsState = item.zeroSemantics === 'Disabled' || item.zeroSemantics === 'Unknown';
    if (!isFinite(dv) || (dv <= item.min && zeroIsState)) {
      if (item.zeroSemantics === 'Unset' && dv > 0) return dv;
      return quantize(item.min + (item.max - item.min) * 0.25, item);
    }
    return quantize(dv, item);
  }

  function wrapChars(str, perLine, maxLines) {
    var s = String(str || '');
    var out = [];
    for (var i = 0; i < s.length && out.length < maxLines; i += perLine) {
      out.push(s.slice(i, i + perLine));
    }
    return out;
  }

  function makeSvg(host, viewBox, aria) {
    var svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('viewBox', viewBox);
    svg.setAttribute('class', 'stage-svg');
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', aria || '示意图');
    host.append(svg);
    return svg;
  }

  function setText(node, text) {
    if (node) node.textContent = text;
  }

  /* =========================================================
   * 涂胶稀疏比（内核真实抽样：step = 100 / ratio）
   * ========================================================= */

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

  function mountSparse(host, item, ctx) {
    var N = 12;
    var ROW_Y0 = 48, ROW_DY = 15, X0 = 80, X1 = 458;
    var svg = makeSvg(host, '0 0 520 250', '涂胶稀疏比：12 段涂胶移动的保留与抽掉');
    var inner =
      '<defs><pattern id="pg-grid-' + item.index + '" width="20" height="20" patternUnits="userSpaceOnUse">' +
      '<path d="M20 0H0V20" fill="none" stroke="#24282c" stroke-width="1"/></pattern></defs>' +
      '<rect width="520" height="250" fill="url(#pg-grid-' + item.index + ')"/>' +
      '<text class="svg-note" x="16" y="22">12 段涂胶移动（G1 X/Y）· 仅喷嘴 ≤ 0.3 mm 时抽样</text>' +
      '<text class="svg-note-right" x="418" y="22" text-anchor="end">保留 <tspan class="keep-count">7</tspan> / ' + N + '</text>';
    for (var i = 0; i < N; i++) {
      var y = ROW_Y0 + i * ROW_DY;
      inner +=
        '<g class="sparse-row" data-i="' + i + '">' +
          '<text class="row-idx" x="58" y="' + (y + 4) + '" text-anchor="end">' + String(i).padStart(2, '0') + '</text>' +
          '<line class="sparse-line" x1="' + X0 + '" y1="' + y + '" x2="' + X1 + '" y2="' + y + '"/>' +
          '<circle class="sparse-dot" cx="' + X0 + '" cy="' + y + '" r="3"/>' +
          '<circle class="sparse-dot" cx="' + X1 + '" cy="' + y + '" r="3"/>' +
          (i === 0 || i === N - 1 ? '<text class="force-tag" x="' + (X1 + 8) + '" y="' + (y + 4) + '">强制</text>' : '') +
        '</g>';
    }
    inner += '<text class="svg-foot" x="16" y="241"></text>';
    svg.innerHTML = inner;
    var rows = [].slice.call(svg.querySelectorAll('.sparse-row'));
    var countEl = svg.querySelector('.keep-count');
    var footEl = svg.querySelector('.svg-foot');

    return {
      update: function () {
        var v = Number(ctx.get(item.key));
        var keep = sparseKeep(N, v);
        var kept = 0;
        rows.forEach(function (g, idx) {
          var on = !!keep[idx];
          if (on) kept++;
          g.classList.toggle('is-dropped', !on);
          g.querySelector('.sparse-line').classList.toggle('dropped', !on);
        });
        countEl.textContent = String(kept);
        footEl.textContent = v <= 0
          ? 'ratio = 0 → 不做抽样，全部保留'
          : 'step = 100 / ' + trimNum(v) + ' = ' + fmtNum(100 / v) + '；从第 0 条起每隔 step 取一条，并强制保留首尾';
      }
    };
  }

  function trimNum(v) {
    return Math.abs(v - Math.round(v)) < 1e-9 ? String(Math.round(v)) : String(Number(v.toFixed(2)));
  }
  var fmtNum = trimNum;

  /* =========================================================
   * 熨烫周边留白 / 留白方式（bbox 相交整组跳过、centroid 取框）
   * ========================================================= */

  var KEEP = {
    iron: { x: 168, y: 96, w: 84, h: 60 },
    groups: [
      { id: 'A', name: '支撑涂胶组 A', x: 264, y: 96, w: 72, h: 60 },
      { id: 'B', name: '支撑涂胶组 B', x: 168, y: 210, w: 84, h: 48 }
    ]
  };

  function regionRect(mode, mm) {
    var r = mm * SCALE;
    var iron = KEEP.iron;
    if (mode === 'centroid') {
      var cx = iron.x + iron.w / 2;
      var cy = iron.y + iron.h / 2;
      return { x: cx - r, y: cy - r, w: 2 * r, h: 2 * r };
    }
    return { x: iron.x - r, y: iron.y - r, w: iron.w + 2 * r, h: iron.h + 2 * r };
  }

  function setRect(node, r) {
    node.setAttribute('x', r.x);
    node.setAttribute('y', r.y);
    node.setAttribute('width', r.w);
    node.setAttribute('height', r.h);
  }

  function rectsOverlap(a, b) {
    return a.x <= b.x + b.w && a.x + a.w >= b.x && a.y <= b.y + b.h && a.y + a.h >= b.y;
  }

  function mountKeepout(host, item, ctx, variant) {
    var p = 'pg-k' + item.index;
    var iron = KEEP.iron;
    var svg = makeSvg(host, '0 0 440 300', variant === 'mode' ? '留白方式示意' : '熨烫周边留白示意');
    var groupsHtml = '';
    KEEP.groups.forEach(function (g) {
      var lines = '';
      [0.2, 0.4, 0.6, 0.8].forEach(function (t) {
        var y = g.y + g.h * t;
        lines += '<line class="support-line" x1="' + (g.x + 7) + '" y1="' + y + '" x2="' + (g.x + g.w - 7) + '" y2="' + y + '"/>';
      });
      groupsHtml +=
        '<g class="support-group" data-group="' + g.id + '">' +
          '<rect class="support-bbox" x="' + g.x + '" y="' + g.y + '" width="' + g.w + '" height="' + g.h + '" rx="2"/>' +
          lines +
          '<text class="group-label" x="' + g.x + '" y="' + (g.y - 6) + '">' + g.name + '</text>' +
          '<text class="group-status" x="' + (g.x + g.w / 2) + '" y="' + (g.y + g.h / 2 + 4) + '" text-anchor="middle">照常涂胶</text>' +
        '</g>';
    });
    svg.innerHTML =
      '<defs><pattern id="' + p + '" width="20" height="20" patternUnits="userSpaceOnUse">' +
      '<path d="M20 0H0V20" fill="none" stroke="#24282c" stroke-width="1"/></pattern>' +
      '<clipPath id="' + p + '-clip"><rect width="440" height="300"/></clipPath></defs>' +
      '<rect width="440" height="300" fill="url(#' + p + ')"/>' +
      '<g clip-path="url(#' + p + '-clip)">' +
        '<rect class="keepout-ghost" style="display:none"/>' +
        '<rect class="keepout-zone" style="display:none"/>' +
        '<g class="iron-group">' +
          '<rect class="iron-face" x="' + iron.x + '" y="' + iron.y + '" width="' + iron.w + '" height="' + iron.h + '" rx="3"/>' +
          '<rect class="iron-bbox" x="' + iron.x + '" y="' + iron.y + '" width="' + iron.w + '" height="' + iron.h + '" rx="3"/>' +
          '<text class="iron-label" x="' + iron.x + '" y="' + (iron.y - 8) + '">熨烫面（bbox）</text>' +
        '</g>' +
        groupsHtml +
      '</g>' +
      '<text class="svg-note" x="14" y="22"></text>' +
      '<text class="svg-foot" x="14" y="292">1 mm = ' + SCALE + ' px（示意）· 支撑涂胶组 bbox 与留白框相交即整组跳过</text>';

    var zone = svg.querySelector('.keepout-zone');
    var ghost = svg.querySelector('.keepout-ghost');
    var note = svg.querySelector('.svg-note');
    var nodes = [].slice.call(svg.querySelectorAll('.support-group'));

    return {
      update: function () {
        var mm = Number(ctx.get('wiping.ironing_keepout'));
        var mode = ctx.get('wiping.ironing_keepout_mode');
        var has = mm > 0;
        var zoneRect = regionRect(mode, mm);

        zone.style.display = has ? '' : 'none';
        if (has) setRect(zone, zoneRect);

        if (variant === 'mode') {
          var other = mode === 'bbox' ? 'centroid' : 'bbox';
          ghost.style.display = has ? '' : 'none';
          if (has) setRect(ghost, regionRect(other, mm));
        }

        nodes.forEach(function (node) {
          var id = node.getAttribute('data-group');
          var g = KEEP.groups.filter(function (x) { return x.id === id; })[0];
          var skipped = has && rectsOverlap(zoneRect, g);
          node.classList.toggle('is-skipped', skipped);
          node.querySelector('.group-status').textContent = skipped ? '整组跳过' : '照常涂胶';
        });

        if (!has) {
          note.textContent = '留白 = 0：关闭，不跳过任何支撑涂胶组';
        } else if (mode === 'centroid') {
          note.textContent = '按中心取框：以熨烫中心为心、半边长 ' + mm.toFixed(1) + ' mm 的方框';
        } else {
          note.textContent = '整块外扩：熨烫 bbox 四边各外扩 ' + mm.toFixed(1) + ' mm';
        }
      }
    };
  }

  /* =========================================================
   * 边缘带条数 / 抬升高度（three.js 3D，沿用 edge-scene.js）
   * ========================================================= */

  function edgeFallbackSvg() {
    function lerp(a, b, t) { return a + (b - a) * t; }
    var parts = [];
    parts.push('<rect width="360" height="170" fill="#16181a"/>');
    parts.push('<polygon points="60,117 250,117 250,124 60,124" fill="#20242a" stroke="#3b4148" stroke-width="1"/>');
    parts.push('<polygon points="60,112 250,112 320,58 130,58" fill="#24282d" stroke="#3b4148" stroke-width="1.2"/>');
    for (var i = 0; i < 6; i++) {
      var t = 0.18 + i * 0.128;
      var x1 = lerp(60, 130, t), y1 = lerp(112, 58, t), x2 = lerp(250, 320, t);
      var lifted = i === 0 || i === 5;
      if (lifted) {
        parts.push('<line x1="' + x1 + '" y1="' + y1 + '" x2="' + x2 + '" y2="' + y1 + '" stroke="#6b5a34" stroke-width="1.5" stroke-dasharray="3 4" opacity="0.65"/>');
        parts.push('<line x1="' + (x1 - 12) + '" y1="' + (y1 - 17) + '" x2="' + (x2 - 12) + '" y2="' + (y1 - 17) + '" stroke="#e0a83c" stroke-width="2.6" stroke-linecap="round"/>');
        parts.push('<line x1="' + x1 + '" y1="' + y1 + '" x2="' + (x1 - 12) + '" y2="' + (y1 - 17) + '" stroke="#a37c34" stroke-width="1" stroke-dasharray="2 3"/>');
        parts.push('<line x1="' + x2 + '" y1="' + y1 + '" x2="' + (x2 - 12) + '" y2="' + (y1 - 17) + '" stroke="#a37c34" stroke-width="1" stroke-dasharray="2 3"/>');
      } else {
        parts.push('<line x1="' + x1 + '" y1="' + y1 + '" x2="' + x2 + '" y2="' + y1 + '" stroke="#2f9e5b" stroke-width="2.4" stroke-linecap="round"/>');
      }
    }
    parts.push('<text x="12" y="22" fill="#8f949b" font-size="11">静态降级示意 · 边缘带照涂并抬笔</text>');
    return '<svg viewBox="0 0 360 170" preserveAspectRatio="xMidYMid meet" role="img" aria-label="边缘带静态示意">' + parts.join('') + '</svg>';
  }

  function mountEdge3D(host, item, ctx) {
    var holder = document.createElement('div');
    holder.className = 'edge3d-holder';
    var canvasHost = document.createElement('div');
    canvasHost.className = 'three-host';
    holder.append(canvasHost);
    host.append(holder);

    var scene = null;
    var fallbackOn = false;
    function showFallback() {
      if (fallbackOn) return;
      fallbackOn = true;
      holder.classList.add('is-fallback');
      var fb = document.createElement('div');
      fb.className = 'fallback';
      fb.innerHTML = edgeFallbackSvg() + '<div class="fallback-hint">3D 未加载：请运行 <code>node tools/param-gallery/serve.mjs</code> 后通过 <code>http://localhost:8765</code> 打开</div>';
      holder.append(fb);
    }

    if (typeof window.createEdgeScene === 'function') {
      scene = window.createEdgeScene(canvasHost);
      scene.ready.catch(showFallback);
    } else {
      showFallback();
    }
    var orbit = document.createElement('div');
    orbit.className = 'orbit-hint';
    orbit.textContent = '拖动旋转 · 滚轮缩放';
    holder.append(orbit);

    return {
      update: function () {
        if (!scene) return;
        scene.update({
          lines: Number(ctx.get('wiping.glue_edge_lines')),
          lift: Number(ctx.get('wiping.glue_edge_lift'))
        });
      },
      dispose: function () {
        if (scene) scene.dispose();
      }
    };
  }

  /* =========================================================
   * 偏移（X/Y 轴偏移）
   * ========================================================= */

  function mountOffset(host, item, ctx) {
    var svg = makeSvg(host, '0 0 360 190', '笔尖偏移示意');
    svg.innerHTML =
      '<defs><pattern id="pg-grid-' + item.index + '" width="18" height="18" patternUnits="userSpaceOnUse">' +
      '<path d="M18 0H0V18" fill="none" stroke="#23272b" stroke-width="1"/></pattern></defs>' +
      '<rect width="360" height="190" fill="url(#pg-grid-' + item.index + ')"/>' +
      '<rect x="34" y="28" width="292" height="134" rx="4" fill="#1b1e21" stroke="#343a40"/>' +
      '<text class="svg-note" x="16" y="18">灰线 = 喷嘴位置 · 绿线 = 偏完之后笔尖真实位置</text>' +
      '<g class="offset-ref" stroke="#6b7178" stroke-width="3" stroke-linecap="round" stroke-dasharray="5 5">' +
        '<line x1="96" y1="56" x2="216" y2="56"/><line x1="90" y1="74" x2="210" y2="74"/>' +
        '<line x1="84" y1="92" x2="204" y2="92"/><line x1="80" y1="110" x2="200" y2="110"/>' +
        '<line x1="84" y1="128" x2="204" y2="128"/><line x1="92" y1="146" x2="212" y2="146"/>' +
      '</g>' +
      '<g class="offset-moved" stroke="#2f9e5b" stroke-width="3" stroke-linecap="round">' +
        '<line x1="96" y1="56" x2="216" y2="56"/><line x1="90" y1="74" x2="210" y2="74"/>' +
        '<line x1="84" y1="92" x2="204" y2="92"/><line x1="80" y1="110" x2="200" y2="110"/>' +
        '<line x1="84" y1="128" x2="204" y2="128"/><line x1="92" y1="146" x2="212" y2="146"/>' +
      '</g>' +
      '<line class="offset-arrow" x1="150" y1="92" x2="150" y2="92" stroke="#e0a83c" stroke-width="1.5" stroke-dasharray="3 3"/>' +
      '<circle class="offset-dot" cx="150" cy="92" r="4" fill="#e0a83c"/>' +
      '<text class="svg-foot offset-cap" x="180" y="178" text-anchor="middle"></text>';
    var moved = svg.querySelector('.offset-moved');
    var arrow = svg.querySelector('.offset-arrow');
    var dot = svg.querySelector('.offset-dot');
    var cap = svg.querySelector('.offset-cap');
    var K = 2.4; // 1 mm = 2.4 px（示意缩放，±50mm 仍在板内）
    return {
      update: function () {
        var ox = Number(ctx.get('toolhead.offset.x')) || 0;
        var oy = Number(ctx.get('toolhead.offset.y')) || 0;
        var dx = ox * K;
        var dy = -oy * K;
        moved.setAttribute('transform', 'translate(' + dx.toFixed(1) + ',' + dy.toFixed(1) + ')');
        arrow.setAttribute('x2', (150 + dx).toFixed(1));
        arrow.setAttribute('y2', (92 + dy).toFixed(1));
        dot.setAttribute('cx', (150 + dx).toFixed(1));
        dot.setAttribute('cy', (92 + dy).toFixed(1));
        cap.textContent = 'X ' + ox.toFixed(2) + ' mm · Y ' + oy.toFixed(2) + ' mm（示意放大 2.4×）';
      }
    };
  }

  /* =========================================================
   * 高度示意（Z 偏移、抬升高度、四角补偿、换笔脱层）
   * ========================================================= */

  var CORNERS = [
    { id: 'bl', label: '后左', x: 70, y: 150 },
    { id: 'br', label: '后右', x: 290, y: 150 },
    { id: 'fl', label: '前左', x: 70, y: 50 },
    { id: 'fr', label: '前右', x: 290, y: 50 }
  ];

  function mountCornerComp(host, item, ctx) {
    var svg = makeSvg(host, '0 0 360 200', '四角高度补偿示意');
    var cornerKey = item.key.indexOf('glue_z_compensation_') >= 0;
    var bed = item.key.indexOf('_bed_') >= 0;
    var name = item.sectionId === 'glue_z_compensation' ? (bed ? '热床范围' : '涂胶面范围') : '';
    var pts = '180,40 310,100 180,160 50,100'; // 等距菱形板
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">' + name + ' · 四个角的高度可分别调（示意放大）</text>' +
      '<polygon points="' + pts + '" fill="#1c2126" stroke="#3b444e" stroke-width="1.2"/>' +
      '<line x1="50" y1="100" x2="310" y2="100" stroke="#2a3035" stroke-width="1" stroke-dasharray="3 4"/>' +
      '<line x1="180" y1="40" x2="180" y2="160" stroke="#2a3035" stroke-width="1" stroke-dasharray="3 4"/>' +
      '<g class="corner-marks"></g>' +
      '<text class="svg-foot" x="180" y="188" text-anchor="middle">负值往下压 · 正值往上抬 · 数字是当前角的高度补偿</text>';
    var marks = svg.querySelector('.corner-marks');
    var centers = { bl: { x: 180, y: 160 }, br: { x: 280, y: 130 }, fl: { x: 80, y: 70 }, fr: { x: 180, y: 40 } };
    // 菱形板四角对应的实际位置（近似）
    var pos = [
      { id: 'bl', x: 180, y: 154, label: '后左', bedKey: 'wiping.glue_z_compensation_bed_bl', patchKey: 'wiping.glue_z_compensation_patch_bl' },
      { id: 'br', x: 292, y: 102, label: '后右', bedKey: 'wiping.glue_z_compensation_bed_br', patchKey: 'wiping.glue_z_compensation_patch_br' },
      { id: 'fl', x: 68, y: 102, label: '前左', bedKey: 'wiping.glue_z_compensation_bed_fl', patchKey: 'wiping.glue_z_compensation_patch_fl' },
      { id: 'fr', x: 180, y: 48, label: '前右', bedKey: 'wiping.glue_z_compensation_bed_fr', patchKey: 'wiping.glue_z_compensation_patch_fr' }
    ];
    pos.forEach(function (c) {
      var g = document.createElementNS(NS, 'g');
      g.setAttribute('data-corner', c.id);
      g.innerHTML =
        '<line class="corner-bar" x1="' + c.x + '" y1="' + c.y + '" x2="' + c.x + '" y2="' + c.y + '" stroke="#e0a83c" stroke-width="3" stroke-linecap="round" opacity="0"/>' +
        '<circle class="corner-dot" cx="' + c.x + '" cy="' + c.y + '" r="7" fill="#2a3035" stroke="#4a535c" stroke-width="1.2"/>' +
        '<text class="corner-label" x="' + c.x + '" y="' + (c.y + 3.5) + '" text-anchor="middle" font-size="9" fill="#c3c8ce">' + c.label + '</text>' +
        '<text class="corner-val" x="' + c.x + '" y="' + (c.y + 22) + '" text-anchor="middle" font-size="11" fill="#8f949b"></text>';
      marks.append(g);
    });
    var cornerPos = {};
    pos.forEach(function (c) { cornerPos[c.id] = c; });
    return {
      update: function () {
        var activeId = item.key.slice(-2);
        var isBedItem = item.key.indexOf('_bed_') >= 0;
        var scale = Math.max(Math.abs(item.min), Math.abs(item.max)) || 0.2;
        pos.forEach(function (c) {
          var key = isBedItem ? c.bedKey : c.patchKey;
          var v = Number(ctx.get(key));
          if (!isFinite(v)) v = 0;
          var g = marks.querySelector('[data-corner="' + c.id + '"]');
          var isActive = activeId === c.id;
          var dot = g.querySelector('.corner-dot');
          var bar = g.querySelector('.corner-bar');
          var val = g.querySelector('.corner-val');
          var len = (v / scale) * 30;
          dot.setAttribute('fill', isActive ? 'rgba(224,168,60,.35)' : '#2a3035');
          dot.setAttribute('stroke', isActive ? '#e0a83c' : (v > 0 ? '#e0a83c' : (v < 0 ? '#6ea8ff' : '#4a535c')));
          dot.setAttribute('r', isActive ? '9' : '7');
          val.textContent = (v > 0 ? '+' : '') + v.toFixed(2) + ' mm';
          val.setAttribute('fill', isActive ? '#e9c27a' : (v !== 0 ? '#b8bec5' : '#8f949b'));
          bar.setAttribute('y2', (c.y - len).toFixed(1));
          bar.setAttribute('stroke', v >= 0 ? '#e0a83c' : '#6ea8ff');
          bar.setAttribute('opacity', Math.abs(len) > 0.8 ? '0.95' : '0');
        });
      }
    };
  }

  function mountHeightPen(host, item, ctx) {
    var svg = makeSvg(host, '0 0 360 200', '高度示意');
    var k = item.key;
    var downPositive = k === 'toolhead.glue_z_offset';
    var signed = item.min < 0;
    var isTravel = k.indexOf('z_lift_height') >= 0 || k === 'wiping.glue_inter_model_lift_height';
    var sub = isTravel
      ? '笔抬到这个高度再移动，不会碰到模型'
      : k === 'toolhead.glue_z_offset'
        ? '正数 = 涂胶时笔再往下压（示意放大）'
        : k === 'wiping.swap_hop_height'
          ? '换笔小螺旋脱层时笔尖离开表面（Z 轴放大）'
          : '笔尖相对底面的高度（Z 轴放大）';
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">' + sub + '</text>' +
      '<line x1="48" y1="158" x2="312" y2="158" stroke="#4b5259" stroke-width="2"/>' +
      '<rect x="48" y="158" width="264" height="10" fill="#1e2124" stroke="#30353a"/>' +
      '<g class="ghost-lines" stroke="#2f9e5b" stroke-width="3" stroke-linecap="round" opacity=".55">' +
        '<line x1="96" y1="152" x2="216" y2="152"/><line x1="104" y1="144" x2="224" y2="144"/>' +
        '<line x1="112" y1="136" x2="232" y2="136"/>' +
      '</g>' +
      '<line class="height-axis" x1="52" y1="158" x2="52" y2="40" stroke="#3a4046" stroke-width="1.5"/>' +
      '<g class="height-ticks"></g>' +
      '<g class="pen-group">' +
        '<line class="pen-needle" x1="180" y1="0" x2="180" y2="0" stroke="#e0a83c" stroke-width="2"/>' +
        '<polygon class="pen-tip" points="180,0 171,-12 189,-12" fill="#e9c27a" stroke="#e0a83c"/>' +
        '<rect class="pen-body" x="172" y="-40" width="16" height="28" rx="4" fill="#3a3f45" stroke="#6b737c"/>' +
      '</g>' +
      '<line class="height-ref" x1="300" y1="158" x2="300" y2="52" stroke="#4a5158" stroke-width="1" stroke-dasharray="3 3"/>' +
      '<text class="svg-foot height-cap" x="180" y="190" text-anchor="middle"></text>';
    var penGroup = svg.querySelector('.pen-group');
    var needle = svg.querySelector('.pen-needle');
    var tip = svg.querySelector('.pen-tip');
    var body = svg.querySelector('.pen-body');
    var cap = svg.querySelector('.height-cap');
    var ticks = svg.querySelector('.height-ticks');
    for (var i = 0; i < 5; i++) {
      var y = 158 - i * 28;
      var l = document.createElementNS(NS, 'line');
      l.setAttribute('x1', 44); l.setAttribute('x2', 56); l.setAttribute('y1', y); l.setAttribute('y2', y);
      l.setAttribute('stroke', '#3f464d');
      ticks.append(l);
      var t = document.createElementNS(NS, 'text');
      t.setAttribute('x', 40); t.setAttribute('y', y + 3.5); t.setAttribute('text-anchor', 'end');
      t.setAttribute('font-size', '9'); t.setAttribute('fill', '#7f858d');
      t.setAttribute('class', 'tick-label-' + i);
      ticks.append(t);
    }
    var penEls = [needle, tip, body];
    return {
      update: function () {
        var v = Number(ctx.get(item.key));
        var lo = item.min, hi = item.max;
        // 高度映射到 16..112 px
        var frac;
        if (downPositive) {
          frac = Math.max(0, v) / Math.max(hi, 0.001);
          frac = -(frac * 0.35); // 往下压：笔尖往下
        } else if (signed) {
          frac = (v - lo) / (hi - lo) - (0 - lo) / (hi - lo);
        } else {
          frac = (v - lo) / (hi - lo);
        }
        var hpx = signed
          ? (v / Math.max(Math.abs(lo), Math.abs(hi), 0.001)) * 56
          : (frac * 90 + 16);
        if (isTravel) hpx = frac * 96 + 22;
        var tipY = 158 - hpx;
        if (downPositive) tipY = 158 + clamp(v * 8, -40, 28);
        penGroup.setAttribute('transform', 'translate(0,' + tipY.toFixed(1) + ')');
        needle.setAttribute('y1', 0);
        needle.setAttribute('y2', 0);
        cap.textContent = '当前 ' + formatValue(item, v);
        // 刻度：在轴上标 min/中/max
        for (var i = 0; i < 5; i++) {
          var node = ticks.querySelector('.tick-label-' + i);
          var tv = lo + (hi - lo) * (i / 4);
          node.textContent = formatValue(item, quantize(tv, item)).replace(/\s*(mm\/s²|mm\/s|mm|°C|°|%|条|次|层|s)$/, '');
        }
      }
    };
  }

  function mountHeight(host, item, ctx) {
    if (item.key.indexOf('glue_z_compensation_') >= 0) return mountCornerComp(host, item, ctx);
    return mountHeightPen(host, item, ctx);
  }

  /* =========================================================
   * 擦料塔示意（位置、挤出倍率）
   * ========================================================= */

  function mountTower(host, item, ctx) {
    var k = item.key;
    var svg = makeSvg(host, '0 0 360 190', '擦料塔示意');
    if (k === 'wiping.wiper_x' || k === 'wiping.wiper_y') {
      svg.innerHTML =
        '<text class="svg-note" x="16" y="18">俯视热床：擦料塔左下角随 X / Y 坐标移动（10–226 mm 映射到板内）</text>' +
        '<rect x="40" y="34" width="240" height="130" rx="4" fill="#1b1e21" stroke="#3a4148"/>' +
        '<line x1="40" y1="164" x2="280" y2="164" stroke="#3a4148" stroke-width="1"/>' +
        '<line x1="40" y1="34" x2="40" y2="164" stroke="#3a4148" stroke-width="1"/>' +
        '<text class="svg-foot" x="280" y="180" text-anchor="end">X →</text>' +
        '<text class="svg-foot" x="28" y="42" text-anchor="end">Y ↑</text>' +
        '<rect class="tower-rect" x="60" y="60" width="34" height="34" rx="3" fill="rgba(58,123,213,.25)" stroke="#6ea8ff" stroke-width="1.5"/>' +
        '<line class="tower-hx" x1="40" y1="0" x2="60" y2="0" stroke="#e0a83c" stroke-width="1" stroke-dasharray="3 3"/>' +
        '<line class="tower-vy" x1="60" y1="34" x2="60" y2="60" stroke="#e0a83c" stroke-width="1" stroke-dasharray="3 3"/>' +
        '<text class="svg-foot tower-cap" x="180" y="182" text-anchor="middle"></text>';
      var rect = svg.querySelector('.tower-rect');
      var hx = svg.querySelector('.tower-hx');
      var vy = svg.querySelector('.tower-vy');
      var cap = svg.querySelector('.tower-cap');
      return {
        update: function () {
          var x = Number(ctx.get('wiping.wiper_x'));
          var y = Number(ctx.get('wiping.wiper_y'));
          var px = 40 + ((clamp(x, 10, 226) - 10) / 216) * 240;
          var py = 164 - ((clamp(y, 10, 226) - 10) / 216) * 130;
          rect.setAttribute('x', px.toFixed(1));
          rect.setAttribute('y', py.toFixed(1));
          hx.setAttribute('x2', px.toFixed(1)); hx.setAttribute('y1', py.toFixed(1)); hx.setAttribute('y2', py.toFixed(1));
          vy.setAttribute('x1', px.toFixed(1)); vy.setAttribute('y1', 164); vy.setAttribute('x2', px.toFixed(1)); vy.setAttribute('y2', py.toFixed(1));
          cap.textContent = '擦料塔左下角 X ' + x.toFixed(0) + ' · Y ' + y.toFixed(0) + ' mm';
        }
      };
    }
    // 挤出倍率 / 首层流量：塔片同心方环
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">塔片同心路径：数值越大，线越粗（出料越多）</text>' +
      '<g class="tower-loops" transform="translate(108 24) scale(0.82)">' +
        '<rect x="0" y="0" width="170" height="150" rx="3" fill="#1b1e21" stroke="#3a4148"/>' +
        '<rect class="loop loop-1" x="16" y="16" width="138" height="118" rx="3" fill="none" stroke="#2f9e5b" stroke-width="3"/>' +
        '<rect class="loop loop-2" x="34" y="34" width="102" height="82" rx="3" fill="none" stroke="#2f9e5b" stroke-width="3"/>' +
        '<rect class="loop loop-3" x="52" y="52" width="66" height="46" rx="3" fill="none" stroke="#2f9e5b" stroke-width="3"/>' +
        '<path class="loop-inner" d="M64 64 H106 M64 75 H106 M64 86 H106" stroke="#e0a83c" stroke-width="3" fill="none" stroke-linecap="round"/>' +
      '</g>' +
      '<text class="svg-foot tower-cap" x="180" y="182" text-anchor="middle"></text>';
    var loops = [].slice.call(svg.querySelectorAll('.loop, .loop-inner'));
    var cap2 = svg.querySelector('.tower-cap');
    return {
      update: function () {
        var v = Number(ctx.get(item.key));
        var f = item.max > item.min ? (v - item.min) / (item.max - item.min) : 0.5;
        var w = 1.2 + f * 4.2;
        loops.forEach(function (n) { n.setAttribute('stroke-width', w.toFixed(2)); });
        cap2.textContent = '当前 ' + formatValue(item, v) + '（示意放大线宽）';
      }
    };
  }

  function clamp(v, a, b) { return Math.max(a, Math.min(b, v)); }

  /* =========================================================
   * 数值标尺（多种变体）
   * ========================================================= */

  function gaugeVariant(item) {
    var k = item.key;
    if (k.indexOf('preheat_temp') >= 0) return 'thermo';
    if (k === 'wiping.fan_speed') return 'fan';
    if (item.unit === '°') return 'dial';
    if (item.unit === 's' || item.unit === '秒') return 'time';
    if (item.unit === 'mm/s' || item.unit === 'mm/min' || item.unit === 'mm/s²') return 'speed';
    if (k.indexOf('ratio') >= 0 || k.indexOf('factor') >= 0 || k.indexOf('multiplier') >= 0 || k.indexOf('flow') >= 0) return 'ratio';
    if (item.unit === 'mm' || item.unit === '条' || item.unit === '次' || item.unit === '层') return 'ruler';
    return 'bar';
  }

  function mountGauge(host, item, ctx) {
    var variant = gaugeVariant(item);
    var svg = makeSvg(host, '0 0 360 170', item.newLabel + '数值示意');

    function updateBar(v) {
      var frac = item.max > item.min ? clamp((v - item.min) / (item.max - item.min), 0, 1) : 0;
      var x = 44 + frac * 272;
      var cursor = svg.querySelector('.g-cursor');
      var fill = svg.querySelector('.g-fill');
      if (cursor) { cursor.setAttribute('cx', x.toFixed(1)); cursor.setAttribute('cy', 88); }
      if (fill) fill.setAttribute('width', Math.max(0, x - 44).toFixed(1));
    }

    if (variant === 'thermo') {
      svg.innerHTML =
        '<text class="svg-note" x="16" y="18">热床温度（℃）</text>' +
        '<rect x="92" y="34" width="20" height="98" rx="10" fill="#1c2024" stroke="#3d444b"/>' +
        '<rect class="g-fill" x="95" y="129" width="14" height="0" rx="7" fill="#e0a83c"/>' +
        '<circle cx="102" cy="138" r="12" fill="#e0a83c" opacity=".85"/>' +
        '<g class="g-ticks"></g>' +
        '<text class="g-big" x="220" y="86" text-anchor="middle" font-size="26" font-weight="600" fill="#eef0f2"></text>' +
        '<text class="svg-foot" x="220" y="110" text-anchor="middle">涂胶前把热床降到这个温度</text>' +
        '<text class="g-min" x="80" y="40" text-anchor="end" font-size="10" fill="#8f949b"></text>' +
        '<text class="g-max" x="80" y="130" text-anchor="end" font-size="10" fill="#8f949b"></text>';
      var ticks = svg.querySelector('.g-ticks');
      for (var i = 0; i <= 3; i++) {
        var y = 40 + i * 30;
        ticks.innerHTML += '<line x1="114" y1="' + y + '" x2="126" y2="' + y + '" stroke="#454c54"/><text x="132" y="' + (y + 3.5) + '" font-size="10" fill="#8f949b" class="g-tick-' + i + '"></text>';
      }
      return {
        update: function () {
          var v = Number(ctx.get(item.key));
          var frac = (v - item.min) / (item.max - item.min);
          var h = Math.max(2, frac * 94);
          svg.querySelector('.g-fill').setAttribute('y', (129 - h).toFixed(1));
          svg.querySelector('.g-fill').setAttribute('height', h.toFixed(1));
          svg.querySelector('.g-big').textContent = v.toFixed(0) + ' ℃';
          svg.querySelector('.g-min').textContent = item.min + '℃';
          svg.querySelector('.g-max').textContent = item.max + '℃';
          for (var i = 0; i <= 3; i++) {
            svg.querySelector('.g-tick-' + i).textContent = Math.round(item.min + (item.max - item.min) * (i / 3)) + '℃';
          }
        }
      };
    }

    if (variant === 'dial' || variant === 'speed') {
      var isDial = variant === 'dial';
      var cx = 180, cy = 128, r = 86;
      var start = isDial ? -210 : -190, end = isDial ? 30 : -10; // 角度制
      var pts = [];
      for (var a = start; a <= end; a += 6) {
        var rad = a * Math.PI / 180;
        pts.push((cx + Math.cos(rad) * r).toFixed(1) + ',' + (cy + Math.sin(rad) * r).toFixed(1));
      }
      var arcD = 'M' + pts.join(' L');
      var gaugeCap = isDial ? '角度越大，摆得越多' : (item.unit === 'mm/s²' ? '数值越大，起步越猛' : (item.unit === 'mm/min' ? '数值越大，推得越快' : '速度越大，笔走得越快'));
      svg.innerHTML =
        '<text class="svg-note" x="16" y="18">' + gaugeCap + '</text>' +
        '<path d="' + arcD + '" fill="none" stroke="#333a41" stroke-width="7" stroke-linecap="round"/>' +
        '<path class="g-arc" d="" fill="none" stroke="#2f9e5b" stroke-width="7" stroke-linecap="round" stroke-dasharray="0 999"/>' +
        '<line class="g-needle" x1="' + cx + '" y1="' + cy + '" x2="' + cx + '" y2="' + (cy - r + 12) + '" stroke="#e0a83c" stroke-width="2.5" stroke-linecap="round"/>' +
        '<circle cx="' + cx + '" cy="' + cy + '" r="6" fill="#3a3f45" stroke="#e0a83c" stroke-width="2"/>' +
        '<text class="g-big" x="' + cx + '" y="' + (cy - 18) + '" text-anchor="middle" font-size="24" font-weight="600" fill="#eef0f2"></text>' +
        '<text class="g-min" x="' + (cx - r) + '" y="' + (cy + 26) + '" text-anchor="middle" font-size="10" fill="#8f949b"></text>' +
        '<text class="g-max" x="' + (cx + r) + '" y="' + (cy + 26) + '" text-anchor="middle" font-size="10" fill="#8f949b"></text>';
      return {
        update: function () {
          var v = Number(ctx.get(item.key));
          var frac = clamp((v - item.min) / (item.max - item.min), 0, 1);
          var ang = (start + frac * (end - start)) * Math.PI / 180;
          var nx = cx + Math.cos(ang) * (r - 18);
          var ny = cy + Math.sin(ang) * (r - 18);
          svg.querySelector('.g-needle').setAttribute('x2', nx.toFixed(1));
          svg.querySelector('.g-needle').setAttribute('y2', ny.toFixed(1));
          svg.querySelector('.g-big').textContent = formatValue(item, v);
          svg.querySelector('.g-min').textContent = formatValue(item, item.min);
          svg.querySelector('.g-max').textContent = formatValue(item, item.max);
          // 用短弧段表示进度（分段折线）
          var arc = svg.querySelector('.g-arc');
          var seg = Math.max(2, Math.round(frac * 26));
          var p = [];
          for (var i = 0; i <= seg; i++) {
            var aa = (start + (end - start) * (i / seg)) * Math.PI / 180;
            p.push((cx + Math.cos(aa) * r).toFixed(1) + ',' + (cy + Math.sin(aa) * r).toFixed(1));
          }
          arc.setAttribute('d', 'M' + p.join(' L'));
          arc.setAttribute('stroke-dasharray', '0 999');
        }
      };
    }

    if (variant === 'fan') {
      svg.innerHTML =
        '<text class="svg-note" x="16" y="18">风扇强度 PWM（0–255）</text>' +
        '<g class="g-bars"></g>' +
        '<text class="g-big" x="180" y="152" text-anchor="middle" font-size="22" font-weight="600" fill="#eef0f2"></text>' +
        '<text class="svg-foot" x="180" y="168" text-anchor="middle">0 = 不转 · 255 = 最大</text>';
      var bars = svg.querySelector('.g-bars');
      for (var j = 0; j < 9; j++) {
        var bx = 70 + j * 26;
        bars.innerHTML += '<rect class="fan-bar" data-j="' + j + '" x="' + bx + '" y="124" width="16" height="4" rx="3" fill="#2f9e5b" opacity=".25"/>';
      }
      return {
        update: function () {
          var v = Number(ctx.get(item.key));
          var lit = Math.round((v / 255) * 9);
          [].slice.call(bars.querySelectorAll('.fan-bar')).forEach(function (b, j) {
            var on = j < lit;
            var h = 20 + j * 8;
            b.setAttribute('y', (124 - h).toFixed(1));
            b.setAttribute('height', h.toFixed(1));
            b.setAttribute('opacity', on ? '0.95' : '0.22');
            b.setAttribute('fill', on ? '#e0a83c' : '#2f9e5b');
          });
          svg.querySelector('.g-big').textContent = formatValue(item, v);
        }
      };
    }

    if (variant === 'time') {
      svg.innerHTML =
        '<text class="svg-note" x="16" y="18">等待时间（秒）—— 画的是涂完这组后要停多久</text>' +
        '<rect x="44" y="68" width="272" height="22" rx="6" fill="#23272b" stroke="#363c42"/>' +
        '<rect class="g-fill" x="46" y="70" width="0" height="18" rx="4" fill="#e0a83c"/>' +
        '<g class="g-timer">' +
          '<circle cx="52" cy="120" r="14" fill="#1b1e21" stroke="#4a5158"/>' +
          '<line class="hand" x1="52" y1="120" x2="52" y2="111" stroke="#e9c27a" stroke-width="2" stroke-linecap="round"/>' +
          '<circle cx="52" cy="120" r="2" fill="#e9c27a"/>' +
        '</g>' +
        '<text class="g-big" x="236" y="126" text-anchor="middle" font-size="22" font-weight="600" fill="#eef0f2"></text>' +
        '<text class="svg-foot g-min" x="44" y="152" font-size="10"></text>' +
        '<text class="svg-foot g-max" x="316" y="152" text-anchor="end" font-size="10"></text>';
      return {
        update: function () {
          var v = Number(ctx.get(item.key));
          var frac = clamp((v - item.min) / (item.max - item.min), 0, 1);
          svg.querySelector('.g-fill').setAttribute('width', Math.max(0, frac * 268).toFixed(1));
          svg.querySelector('.g-big').textContent = formatValue(item, v);
          svg.querySelector('.g-min').textContent = formatValue(item, item.min);
          svg.querySelector('.g-max').textContent = formatValue(item, item.max);
          var ang = -90 + frac * 360 * 1.0;
          var rad = ang * Math.PI / 180;
          svg.querySelector('.hand').setAttribute('x2', (52 + Math.cos(rad) * 9).toFixed(1));
          svg.querySelector('.hand').setAttribute('y2', (120 + Math.sin(rad) * 9).toFixed(1));
        }
      };
    }

    // bar / ruler / ratio
    var showRatio = variant === 'ratio';
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">' + (showRatio ? '倍数关系（1× 是基准线）' : '数值范围与当前位置') + '</text>' +
      '<rect x="44" y="80" width="272" height="14" rx="7" fill="#23272b" stroke="#363c42"/>' +
      '<rect class="g-fill" x="44" y="80" width="0" height="14" rx="7" fill="#2f9e5b"/>' +
      '<g class="g-ticks"></g>' +
      '<circle class="g-cursor" cx="44" cy="87" r="8" fill="#eef0f2" stroke="#2f9e5b" stroke-width="3"/>' +
      '<text class="g-big" x="180" y="54" text-anchor="middle" font-size="24" font-weight="600" fill="#eef0f2"></text>' +
      '<text class="g-min" x="44" y="114" font-size="10" fill="#8f949b"></text>' +
      '<text class="g-max" x="316" y="114" text-anchor="end" font-size="10" fill="#8f949b"></text>' +
      '<text class="g-hint" x="180" y="138" text-anchor="middle" font-size="10" fill="#8f949b"></text>';
    if (showRatio && item.min <= 1 && item.max >= 1) {
      var rx = 44 + ((1 - item.min) / (item.max - item.min)) * 272;
      svg.querySelector('.g-ticks').innerHTML = '<line x1="' + rx.toFixed(1) + '" y1="74" x2="' + rx.toFixed(1) + '" y2="102" stroke="#e0a83c" stroke-width="1.5" stroke-dasharray="3 3"/><text x="' + rx.toFixed(1) + '" y="122" text-anchor="middle" font-size="10" fill="#c9a35d">1× 基准</text>';
    }
    return {
      update: function () {
        var v = Number(ctx.get(item.key));
        updateBar(v);
        svg.querySelector('.g-big').textContent = formatValue(item, v);
        svg.querySelector('.g-min').textContent = formatValue(item, item.min);
        svg.querySelector('.g-max').textContent = formatValue(item, item.max);
        svg.querySelector('.g-hint').textContent = '共 ' + (item.choices && item.choices.length ? '' : '') + (item.parentKey ? '受父项控制' : '可连续拖动');
      }
    };
  }

  /* =========================================================
   * 开关 / 选项 / 模板 / 纯说明
   * ========================================================= */

  var SWITCH_FX = {
    'toolhead.MKP_extrude_spread': ['补的料摊到擦料路上', '补的料原地挤在笔尖'],
    'toolhead.first_pen_revitalization_flag': ['首层涂胶前先在塔上出胶', '首层涂胶不预出胶'],
    'wiping.disable_3rd_layer_clog_detect': ['移除第三层裹头检测', '保留第三层裹头检测'],
    'wiping.disable_front_cover_alarm': ['不再报前盖脱落', '保留前盖脱落报警'],
    'wiping.disable_timelapse': ['移除延时摄影', '保留延时摄影'],
    'wiping.glue_z_compensation_enabled': ['按四角值修正涂胶高度', '不做方向补偿'],
    'wiping.glue_edge_skip_enabled': ['下方支撑够远时免抬边缘', '边缘带一律抬笔'],
    'wiping.glue_contact_region_only': ['只涂模型压住的支撑区域', '整个涂胶区都涂'],
    'wiping.min_support_interface_enabled': ['过滤过小的支撑涂胶面', '保留所有支撑涂胶面'],
    'wiping.nozzle_cooling_flag': ['涂胶期间开风扇吹干', '涂胶期间不开风扇'],
    'wiping.prime_enabled': ['涂胶前先润笔', '不润笔（相关设置隐藏）'],
    'wiping.prime_every_layer': ['每层涂胶前都润笔', '按“隔层数”触发润笔'],
    'wiping.prime_per_model': ['每个模型都先润笔', '每层只润一次'],
    'wiping.rib_fillet_wall': ['斜肋外墙倒圆角', '斜肋外墙保持直角'],
    'wiping.tower_smooth_transition': ['相邻塔片层高缓缓变化', '塔片层高直接跳变'],
    'wiping.use_ironing_path': ['涂胶面优先走熨烫路径', '涂胶面走支撑面路径']
  };

  function mountSwitch(host, item, ctx) {
    var svg = makeSvg(host, '0 0 360 170', item.newLabel + '开关示意');
    var fx = SWITCH_FX[item.key] || ['执行这个功能', '不执行，保持原样'];
    var offLines = wrapChars(fx[1], 9, 2);
    var onLines = wrapChars(fx[0], 9, 2);
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">关 / 开 两种状态的差别（当前选中的会亮起来）</text>' +
      '<g class="sw-off">' +
        '<rect x="18" y="34" width="152" height="104" rx="10" fill="#1b1e21" stroke="#343a41"/>' +
        '<text x="94" y="62" text-anchor="middle" font-size="16" font-weight="600" fill="#9aa0a7">关闭</text>' +
        '<text x="94" y="86" text-anchor="middle" font-size="11" fill="#8f949b">' + (offLines[0] || '') + '</text>' +
        '<text x="94" y="102" text-anchor="middle" font-size="11" fill="#8f949b">' + (offLines[1] || '') + '</text>' +
      '</g>' +
      '<g class="sw-on">' +
        '<rect x="190" y="34" width="152" height="104" rx="10" fill="#1b1e21" stroke="#343a41"/>' +
        '<text x="266" y="62" text-anchor="middle" font-size="16" font-weight="600" fill="#cfd3d8">开启</text>' +
        '<text x="266" y="86" text-anchor="middle" font-size="11" fill="#8f949b">' + (onLines[0] || '') + '</text>' +
        '<text x="266" y="102" text-anchor="middle" font-size="11" fill="#8f949b">' + (onLines[1] || '') + '</text>' +
      '</g>' +
      '<text class="svg-foot sw-cap" x="180" y="158" text-anchor="middle"></text>';
    var off = svg.querySelector('.sw-off');
    var on = svg.querySelector('.sw-on');
    var cap = svg.querySelector('.sw-cap');
    return {
      update: function () {
        var v = !!ctx.get(item.key);
        off.querySelector('rect').setAttribute('fill', v ? '#1a1d20' : 'rgba(143,148,155,.12)');
        off.querySelector('rect').setAttribute('stroke', v ? '#343a41' : '#6f7680');
        on.querySelector('rect').setAttribute('fill', v ? 'rgba(47,158,91,.16)' : '#1a1d20');
        on.querySelector('rect').setAttribute('stroke', v ? '#2f9e5b' : '#343a41');
        cap.textContent = '当前：' + (v ? '开启' : '关闭');
      }
    };
  }

  function mountEnum(host, item, ctx) {
    var svg = makeSvg(host, '0 0 360 170', item.newLabel + '选项示意');
    var choices = item.choices || [];
    var n = Math.max(1, choices.length);
    var gap = 8;
    var w = (324 - gap * (n - 1)) / n;
    var tiles = choices.map(function (c, i) {
      var x = 18 + i * (w + gap);
      return '<g class="enum-tile" data-v="' + c.value + '">' +
        '<rect x="' + x.toFixed(1) + '" y="26" width="' + w.toFixed(1) + '" height="44" rx="8" fill="#1b1e21" stroke="#343a41"/>' +
        '<text x="' + (x + w / 2).toFixed(1) + '" y="53" text-anchor="middle" font-size="12" font-weight="600" fill="#c8cdd2">' + c.label + '</text>' +
        '</g>';
    }).join('');
    svg.innerHTML =
      '<text class="svg-note" x="16" y="18">选哪一个（黄色的就是当前选择）</text>' + tiles +
      '<rect x="18" y="84" width="324" height="64" rx="10" fill="#181b1e" stroke="#2f353b"/>' +
      '<text class="enum-current" x="30" y="108" font-size="13" font-weight="600" fill="#e9c27a"></text>' +
      '<text class="enum-line-1" x="30" y="126" font-size="10.5" fill="#a8aeb5"></text>' +
      '<text class="enum-line-2" x="30" y="141" font-size="10.5" fill="#a8aeb5"></text>';
    return {
      update: function () {
        var v = ctx.get(item.key);
        [].slice.call(svg.querySelectorAll('.enum-tile')).forEach(function (g) {
          var on = g.getAttribute('data-v') === String(v);
          g.querySelector('rect').setAttribute('fill', on ? 'rgba(224,168,60,.15)' : '#1b1e21');
          g.querySelector('rect').setAttribute('stroke', on ? '#e0a83c' : '#343a41');
          g.querySelector('text').setAttribute('fill', on ? '#f2d391' : '#a8aeb5');
        });
        var found = choices.filter(function (c) { return c.value === v; })[0];
        svg.querySelector('.enum-current').textContent = '当前：' + (found ? found.label : v);
        var lines = wrapChars(item.newDesc, 26, 2);
        svg.querySelector('.enum-line-1').textContent = lines[0] || '';
        svg.querySelector('.enum-line-2').textContent = lines[1] || '';
      }
    };
  }

  function mountTemplate(host, item, ctx) {
    var wrap = document.createElement('div');
    wrap.className = 'diagram-template';
    wrap.innerHTML =
      '<div class="tpl-head">' + (item.key === 'toolhead.custom_mount_gcode' ? '落笔指令' : '收笔指令') + ' 在换笔段落中的位置</div>' +
      '<pre class="tpl-code"></pre>' +
      '<div class="tpl-note"></div>';
    host.append(wrap);
    var codeEl = wrap.querySelector('.tpl-code');
    var noteEl = wrap.querySelector('.tpl-note');
    return {
      update: function () {
        var v = String(ctx.get(item.key));
        var auto = v.indexOf('[AUTO]') >= 0;
        codeEl.innerHTML =
          '<span class="c-dim">; MKP_BEGIN swap</span>\n' +
          '<span class="c-dim">G1 Z10.7</span>\n' +
          '<span class="' + (auto ? 'c-amber' : 'c-green') + '">' + escapeHtml(v || '(空)') + '</span>\n' +
          '<span class="c-dim">; MKP_END swap</span>';
        noteEl.textContent = auto
          ? '含 [AUTO]：运行时由软件填入' + (item.key === 'toolhead.custom_mount_gcode' ? '落笔' : '收笔') + '动作。'
          : '不含 [AUTO]：原样发出这段指令。';
      }
    };
  }

  function escapeHtml(s) {
    return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  function mountText(host, item) {
    var wrap = document.createElement('div');
    wrap.className = 'diagram-noimg';
    wrap.innerHTML =
      '<div class="noimg-tag">无图可画</div>' +
      '<div class="noimg-title">' + item.newLabel + '</div>' +
      '<div class="noimg-desc">' + escapeHtml(item.newDesc) + '</div>' +
      '<div class="noimg-orig">注册表原文：' + escapeHtml(item.originalDesc) + '</div>';
    host.append(wrap);
    return { update: function () {} };
  }

  /* ---------------- 分派 ---------------- */

  window.ParamDiagrams = {
    mount: function (host, item, ctx) {
      if (item.key === 'wiping.glue_sparse_ratio') return mountSparse(host, item, ctx);
      if (item.key === 'wiping.ironing_keepout') return mountKeepout(host, item, ctx, 'keepout');
      if (item.key === 'wiping.ironing_keepout_mode') return mountKeepout(host, item, ctx, 'mode');
      if (item.key === 'wiping.glue_edge_lines' || item.key === 'wiping.glue_edge_lift') return mountEdge3D(host, item, ctx);
      if (item.shape === 'path') return mountOffset(host, item, ctx);
      if (item.shape === 'height') return mountHeight(host, item, ctx);
      if (item.shape === 'tower') return mountTower(host, item, ctx);
      if (item.shape === 'gauge') return mountGauge(host, item, ctx);
      if (item.shape === 'switch') return mountSwitch(host, item, ctx);
      if (item.shape === 'enum') return mountEnum(host, item, ctx);
      if (item.shape === 'template') return mountTemplate(host, item, ctx);
      return mountText(host, item);
    },
    formatValue: formatValue,
    typicalValue: typicalValue,
    quantize: quantize
  };
})();
