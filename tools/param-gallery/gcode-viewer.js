/*
 * 真实 G-code 片段播放器（参考 tools/gcode-lab 的 2D/3D/层视图 + 代码同步高亮）。
 * 每个 demo 给出改动前 / 改动后两套 code + moves；播放时左右联动高亮当前移动对应的代码行。
 */
(function () {
  'use strict';

  var ROLE_COLORS = {
    glue: '#2f9e5b', raised: '#e0a83c', lower: '#6ea8ff', ironing: '#3a7bd5',
    support: '#4fb57c', skipped: '#d95d5d', travel: '#6b727a', tower: '#b48ad8', prime: '#5bc0be'
  };
  var ROLE_MS = {
    glue: 85, raised: 85, lower: 85, ironing: 60, support: 80, skipped: 45,
    travel: 22, tower: 70, prime: 75
  };
  // 每类移动的基准进给 F：回放耗时 = 基准时长 ×（基准 F / 当前移动 F）→ 改速度参数时回放真的变快/变慢
  var REF_F = {
    glue: 3900, raised: 3900, lower: 3900, ironing: 1800, support: 1800,
    skipped: 3900, travel: 42000, tower: 2100, prime: 3900
  };
  function moveDuration(m) {
    var base = ROLE_MS[m.role] || 70;
    var f = Number(m.f);
    var ref = REF_F[m.role] || 3900;
    if (!isFinite(f) || f <= 0) return base;
    return Math.max(4, Math.min(600, base * (ref / Math.max(f, 60))));
  }
  var DEFAULT_LEGEND = [
    { tone: 'green-line', label: '涂胶线' }, { tone: 'amber-line', label: '抬笔 / 抬升' },
    { tone: 'gray-dash', label: '空走 / 跳转' }
  ];

  function esc(s) {
    return String(s == null ? '' : s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  function roleColor(role) { return ROLE_COLORS[role] || ROLE_COLORS.glue; }

  window.createGcodeViewer = function createGcodeViewer(host, opts) {
    var slice = opts.slice;
    var key = opts.key;
    var demo = window.GcodeDemos.get(opts.demoId);
    if (!slice) throw new Error('切片未加载：' + opts.demoId);
    if (!demo) throw new Error('未知 G-code 演示: ' + opts.demoId);
    var parsed = window.GcodeParse.parse(slice);

    var disposed = false;
    var view = '2d';
    var compare = 'after';
    var speed = 1;
    var playing = false;
    var raf = 0;
    var lastTs = 0;
    var pos = 0;
    var total = 0;
    var cum = [];
    var result = null;
    var codeEls = [];
    var lastCodeIdx = -1;
    var currentCodeEl = null;

    var cw = 0, ch = 0, dpr = 1;
    var view2d = { scale: 1, tx: 0, ty: 0 };
    var viewUserMoved = false;
    var activeMoves = [];
    var threeScene = null, threeFailed = false;

    /* ---------- DOM ---------- */
    var root = document.createElement('div');
    root.className = 'gv';
    root.innerHTML =
      '<div class="gv-bar">' +
        '<div class="gv-group" role="group" aria-label="视图切换">' +
          '<button type="button" class="gv-tab is-active" data-view="2d">2D 俯视</button>' +
          '<button type="button" class="gv-tab" data-view="3d">3D 视角</button>' +
          '<button type="button" class="gv-tab" data-view="layer">层视图</button>' +
        '</div>' +
        '<div class="gv-group" role="group" aria-label="前后对比">' +
          '<button type="button" class="gv-tab is-active" data-cmp="after">改动后</button>' +
          '<button type="button" class="gv-tab" data-cmp="before">改动前</button>' +
        '</div>' +
        '<div class="gv-play">' +
          '<button type="button" class="gv-btn gv-playbtn">▶ 播放</button>' +
          '<button type="button" class="gv-btn gv-stepbtn" title="前进一段">单步 ›</button>' +
          '<select class="gv-speed" aria-label="播放倍速"><option value="0.5">0.5×</option><option value="1" selected>1×</option><option value="2">2×</option><option value="4">4×</option></select>' +
          '<button type="button" class="gv-btn gv-resetbtn" title="回到开头">重播</button>' +
        '</div>' +
      '</div>' +
      '<div class="gv-body">' +
        '<div class="gv-left">' +
          '<div class="gv-canvas-wrap">' +
            '<canvas class="gv-canvas" aria-label="G-code 路径回放"></canvas>' +
            '<div class="gv-three"></div>' +
            '<div class="gv-overlay" hidden></div>' +
            '<div class="gv-orbit-hint" hidden>拖动旋转 · 滚轮缩放</div>' +
          '</div>' +
          '<div class="gv-stats"></div>' +
          '<div class="gv-legend legend"></div>' +
          '<div class="gv-note"></div>' +
        '</div>' +
        '<div class="gv-right">' +
          '<div class="gv-code-head"><span>G-code 片段</span><span class="gv-code-src"></span></div>' +
          '<div class="gv-code" tabindex="0"></div>' +
        '</div>' +
      '</div>' +
      '<div class="gv-scrub"><input type="range" class="gv-progress" min="0" max="1000" value="1000" aria-label="回放进度"><span class="gv-dur"></span></div>';

    host.append(root);
    var canvas = root.querySelector('.gv-canvas');
    var canvasWrap = root.querySelector('.gv-canvas-wrap');
    var threeHost = root.querySelector('.gv-three');
    var overlay = root.querySelector('.gv-overlay');
    var orbitHint = root.querySelector('.gv-orbit-hint');
    var codeEl = root.querySelector('.gv-code');
    var statsEl = root.querySelector('.gv-stats');
    var legendEl = root.querySelector('.gv-legend');
    var noteEl = root.querySelector('.gv-note');
    var srcEl = root.querySelector('.gv-code-src');
    var playBtn = root.querySelector('.gv-playbtn');
    var stepBtn = root.querySelector('.gv-stepbtn');
    var resetBtn = root.querySelector('.gv-resetbtn');
    var speedSel = root.querySelector('.gv-speed');
    var progress = root.querySelector('.gv-progress');
    var durEl = root.querySelector('.gv-dur');
    var ctx = canvas.getContext('2d');

    srcEl.textContent = slice.id + ' · 源码行 ' + slice.source.lineStart + '–' + slice.source.lineEnd;
    srcEl.title = slice.source.file;
    root.title = slice.title + '：' + slice.note;

    /* ---------- 计算 / 构建 ---------- */

    function activeSide() {
      return compare === 'before' ? result.before : result.after;
    }

    function compute() {
      var input = demo.read(opts.getState(), key);
      return demo.prepare(parsed, input, key);
    }

    function buildCum() {
      activeMoves = activeSide().moves || [];
      cum = [];
      var t = 0;
      for (var i = 0; i < activeMoves.length; i++) {
        cum.push(t);
        var m = activeMoves[i];
        t += moveDuration(m) + (m.dwellMs || 0);
      }
      total = Math.max(t, 1);
      if (durEl) durEl.textContent = '回放时长 ' + (total / 1000).toFixed(2) + ' s';
    }

    function currentIndex() {
      if (!activeMoves.length) return -1;
      if (pos >= total) return activeMoves.length - 1;
      var lo = 0, hi = activeMoves.length - 1, ans = 0;
      while (lo <= hi) {
        var mid = (lo + hi) >> 1;
        if (cum[mid] <= pos) { ans = mid; lo = mid + 1; } else hi = mid - 1;
      }
      return ans;
    }

    function renderCode() {
      var side = activeSide();
      var entries = side.code || [];
      var html = '';
      for (var i = 0; i < entries.length; i++) {
        var e = entries[i];
        var cls = 'gv-line';
        if (e.cls) cls += ' is-' + e.cls;
        if (e.text.trim() === '') cls += ' is-blank';
        var ln = e.cls === 'added' ? '+' : String(e.lineNo || '');
        html += '<div class="' + cls + '" data-i="' + i + '">' +
          '<span class="gv-ln">' + esc(ln) + '</span>' +
          '<span class="gv-tx">' + esc(e.text.replace(/^\s+/, '')) + '</span>' +
          (e.tag ? '<span class="gv-ltag">' + esc(e.tag) + '</span>' : '') +
          '</div>';
      }
      codeEl.innerHTML = html || '<div class="gv-code-empty">这一段没有可展示的代码行</div>';
      codeEls = [].slice.call(codeEl.querySelectorAll('.gv-line'));
      lastCodeIdx = -1;
      currentCodeEl = null;
    }

    function renderStats() {
      var side = activeSide();
      var stats = side.stats || [];
      statsEl.innerHTML = stats.map(function (s) {
        return '<span class="gv-stat' + (s.tone ? ' tone-' + s.tone : '') + '"><em>' + esc(s.label) + '</em>' + esc(s.value) + '</span>';
      }).join('');
    }

    function renderLegend() {
      var items = (result && result.legend) || DEFAULT_LEGEND;
      legendEl.innerHTML = items.map(function (it) {
        return '<span class="legend-item"><span class="swatch swatch-' + it.tone + '"></span>' + esc(it.label) + '</span>';
      }).join('');
    }

    function fit2d() {
      if (!activeMoves.length) { view2d = { scale: 1, tx: 0, ty: 0 }; return; }
      var b = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity };
      activeMoves.forEach(function (m) {
        b.minX = Math.min(b.minX, m.x1, m.x2); b.maxX = Math.max(b.maxX, m.x1, m.x2);
        b.minY = Math.min(b.minY, m.y1, m.y2); b.maxY = Math.max(b.maxY, m.y1, m.y2);
      });
      var w = cw || 360, h = ch || 250;
      var pad = 26;
      var bw = Math.max(b.maxX - b.minX, 0.5), bh = Math.max(b.maxY - b.minY, 0.5);
      var s = Math.min((w - pad * 2) / bw, (h - pad * 2) / bh);
      view2d.scale = s;
      view2d.tx = w / 2 - (b.minX + b.maxX) / 2 * s;
      view2d.ty = h / 2 + (b.minY + b.maxY) / 2 * s;
    }

    function resizeCanvas() {
      var w = canvasWrap.clientWidth || 360;
      var h = canvasWrap.clientHeight || 250;
      if (w === cw && h === ch) return;
      var oldW = cw, oldH = ch;
      cw = w; ch = h; dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      if (!viewUserMoved || !oldW) {
        // 用户没动过缩放/平移时自动适配；动过就保留当前视图，只把中心挪到新尺寸中心
        fit2d();
      } else {
        view2d.tx += (w - oldW) / 2;
        view2d.ty += (h - oldH) / 2;
      }
      renderAll(false);
    }

    /* ---------- 2D 绘制 ---------- */

    function drawPolyline(m, transform) {
      ctx.beginPath();
      ctx.moveTo(transform(m.x1), transform.y(m.y1));
      ctx.lineTo(transform(m.x2), transform.y(m.y2));
      ctx.stroke();
    }

    function drawGrid() {
      ctx.save();
      ctx.strokeStyle = '#202428';
      ctx.lineWidth = 1;
      for (var x = 0.5; x < cw; x += 40) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, ch); ctx.stroke(); }
      for (var y = 0.5; y < ch; y += 40) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(cw, y); ctx.stroke(); }
      ctx.restore();
    }

    function drawPathView() {
      drawGrid();
      if (!activeMoves.length) {
        ctx.fillStyle = '#8f949b'; ctx.font = '12px sans-serif'; ctx.textAlign = 'center';
        ctx.fillText('这一段没有路径', cw / 2, ch / 2);
        return;
      }
      var s = view2d.scale, tx = view2d.tx, ty = view2d.ty;
      var cur = currentIndex();
      var txfn = function (x) { return tx + x * s; };
      var out = { y: function (y) { return ty - y * s; } };
      function X(x) { return tx + x * s; }
      function Y(y) { return ty - y * s; }

      // 未执行的部分先画淡色
      for (var i = 0; i < activeMoves.length; i++) {
        var m = activeMoves[i];
        var isTravel = m.role === 'travel' || m.role === 'skipped';
        ctx.save();
        ctx.strokeStyle = roleColor(m.role);
        ctx.lineWidth = i <= cur ? 2.2 : 1.4;
        ctx.globalAlpha = i <= cur ? 1 : 0.2;
        if (isTravel) ctx.setLineDash(m.role === 'skipped' ? [5, 4] : [3, 4]);
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(X(m.x1), Y(m.y1));
        ctx.lineTo(X(m.x2), Y(m.y2));
        ctx.stroke();
        ctx.restore();
      }
      // 当前移动加重
      if (cur >= 0 && cur < activeMoves.length) {
        var cm = activeMoves[cur];
        ctx.save();
        ctx.strokeStyle = '#fff2d2';
        ctx.lineWidth = 3.2;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(X(cm.x1), Y(cm.y1));
        ctx.lineTo(X(cm.x2), Y(cm.y2));
        ctx.stroke();
        // 当前位置点
        var px = X(cm.x2), py = Y(cm.y2);
        ctx.fillStyle = 'rgba(255, 242, 210, 0.22)';
        ctx.beginPath(); ctx.arc(px, py, 9, 0, Math.PI * 2); ctx.fill();
        ctx.fillStyle = '#fff2d2';
        ctx.beginPath(); ctx.arc(px, py, 3.4, 0, Math.PI * 2); ctx.fill();
        ctx.restore();
      }
    }

    function drawLayerView() {
      drawGrid();
      if (!activeMoves.length) {
        ctx.fillStyle = '#8f949b'; ctx.font = '12px sans-serif'; ctx.textAlign = 'center';
        ctx.fillText('这一段没有路径', cw / 2, ch / 2);
        return;
      }
      // 按 Z 分层（保留两位小数）
      var groups = {};
      activeMoves.forEach(function (m, i) {
        var k = Number(m.z).toFixed(2);
        if (!groups[k]) groups[k] = [];
        groups[k].push({ m: m, i: i });
      });
      var keys = Object.keys(groups).sort(function (a, b) { return Number(b) - Number(a); });
      var cur = currentIndex();
      var curZ = cur >= 0 ? Number(activeMoves[cur].z).toFixed(2) : null;
      var n = keys.length;
      var cols = n <= 1 ? 1 : n <= 4 ? 2 : 3;
      var rows = Math.ceil(n / cols);
      var gap = 8;
      var W = (cw - gap * (cols + 1)) / cols;
      var H = (ch - gap * (rows + 1)) / rows;
      keys.forEach(function (k, idx) {
        var col = idx % cols, row = Math.floor(idx / cols);
        var x0 = gap + col * (W + gap), y0 = gap + row * (H + gap);
        ctx.save();
        ctx.fillStyle = '#111417';
        ctx.strokeStyle = k === curZ ? '#e0a83c' : '#2b3238';
        ctx.lineWidth = k === curZ ? 1.5 : 1;
        ctx.beginPath();
        if (ctx.roundRect) ctx.roundRect(x0, y0, W, H, 6); else ctx.rect(x0, y0, W, H);
        ctx.fill(); ctx.stroke();

        var ms = groups[k];
        var b = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity };
        ms.forEach(function (it) {
          b.minX = Math.min(b.minX, it.m.x1, it.m.x2); b.maxX = Math.max(b.maxX, it.m.x1, it.m.x2);
          b.minY = Math.min(b.minY, it.m.y1, it.m.y2); b.maxY = Math.max(b.maxY, it.m.y1, it.m.y2);
        });
        var padT = 20, pad = 8;
        var bw = Math.max(b.maxX - b.minX, 0.4), bh = Math.max(b.maxY - b.minY, 0.4);
        var s = Math.min((W - pad * 2) / bw, (H - padT - pad) / bh);
        var tx = x0 + W / 2 - (b.minX + b.maxX) / 2 * s;
        var ty = y0 + padT + (H - padT - pad) / 2 + (b.minY + b.maxY) / 2 * s;
        ms.forEach(function (it) {
          var m = it.m;
          ctx.strokeStyle = roleColor(m.role);
          ctx.lineWidth = it.i <= cur ? 1.8 : 1.2;
          ctx.globalAlpha = it.i <= cur ? 0.95 : 0.25;
          if (m.role === 'travel' || m.role === 'skipped') ctx.setLineDash(m.role === 'skipped' ? [4, 3] : [2, 3]);
          else ctx.setLineDash([]);
          ctx.beginPath();
          ctx.moveTo(tx + m.x1 * s, ty - m.y1 * s);
          ctx.lineTo(tx + m.x2 * s, ty - m.y2 * s);
          ctx.stroke();
        });
        ctx.globalAlpha = 1;
        ctx.fillStyle = k === curZ ? '#f0cf92' : '#9aa0a7';
        ctx.font = '10.5px ui-monospace, Menlo, monospace';
        ctx.textAlign = 'left';
        ctx.fillText('Z ' + k + ' mm · ' + ms.length + ' 段', x0 + 8, y0 + 14);
        ctx.restore();
      });
    }

    function draw() {
      if (view === '3d') return;
      if (!cw || !ch) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, cw, ch);
      if (view === 'layer') drawLayerView();
      else drawPathView();
    }

    /* ---------- 代码 / 3D 同步 ---------- */

    function scrollCodeTo(el) {
      // 只滚代码面板内部；绝不调用 el.scrollIntoView()，否则会把整页滚回这张卡
      var cr = codeEl.getBoundingClientRect();
      var er = el.getBoundingClientRect();
      var top = er.top - cr.top + codeEl.scrollTop;
      var bottom = top + er.height;
      if (top < codeEl.scrollTop + 4) {
        codeEl.scrollTop = Math.max(0, top - 10);
      } else if (bottom > codeEl.scrollTop + codeEl.clientHeight - 4) {
        codeEl.scrollTop = bottom - codeEl.clientHeight + 10;
      }
    }

    function highlightCode(idx, autoScroll) {
      if (idx < 0) {
        if (currentCodeEl) { currentCodeEl.classList.remove('is-current'); currentCodeEl = null; }
        lastCodeIdx = -1;
        return;
      }
      if (idx === lastCodeIdx) return;
      lastCodeIdx = idx;
      if (currentCodeEl) currentCodeEl.classList.remove('is-current');
      var el = codeEls[idx] || null;
      currentCodeEl = el;
      if (el) {
        el.classList.add('is-current');
        if (autoScroll) scrollCodeTo(el);
      }
    }

    function sync3d() {
      if (!threeScene || threeFailed) return;
      var cur = currentIndex();
      threeScene.setData(activeMoves);
      threeScene.setCurrent(cur >= 0 ? activeMoves[cur] : null);
    }

    function renderAll(autoScroll) {
      var cur = currentIndex();
      var side = activeSide();
      var moves = activeMoves;
      var v = total > 0 ? Math.round((pos / total) * 1000) : 1000;
      progress.value = String(v);
      if (view === '3d') {
        if (threeScene) {
          threeScene.setCurrent(cur >= 0 ? moves[cur] : null);
        }
      } else {
        draw();
      }
      var codeIdx = cur >= 0 && moves[cur] ? moves[cur].codeIdx : -1;
      highlightCode(codeIdx, !!autoScroll);
      // 底部状态只改进度
      playBtn.textContent = playing ? '暂停' : (pos >= total && total > 0 ? '▶ 重播' : '▶ 播放');
    }

    /* ---------- 3D 懒加载 ---------- */

    function setOverlay(text) {
      if (!text) { overlay.hidden = true; overlay.textContent = ''; return; }
      overlay.hidden = false;
      overlay.textContent = text;
    }

    function fail3d(err) {
      threeFailed = true;
      view = '2d';
      [].slice.call(root.querySelectorAll('.gv-tab[data-view]')).forEach(function (b) {
        b.classList.toggle('is-active', b.getAttribute('data-view') === '2d');
      });
      canvas.hidden = false;
      threeHost.hidden = true;
      orbitHint.hidden = true;
      var b = root.querySelector('.gv-tab[data-view="3d"]');
      if (b) { b.disabled = true; b.title = '3D 需要本地 HTTP 服务'; }
      noteEl.textContent = (result && result.note ? result.note + ' · ' : '') + '3D 未加载：请通过本地服务打开（node tools/param-gallery/serve.mjs → http://localhost:8765），当前显示 2D。';
      draw();
      console.warn('gcode 3D unavailable', err && err.message ? err.message : err);
    }

    function ensure3d() {
      if (threeScene || threeFailed) return;
      if (typeof window.createGcode3D !== 'function') { fail3d('createGcode3D 未加载'); return; }
      threeScene = window.createGcode3D(threeHost);
      threeScene.ready.then(function () {
        if (disposed) return;
        sync3d();
      }).catch(fail3d);
    }

    function setView(v) {
      if (v === '3d' && threeFailed) return;
      view = v;
      [].slice.call(root.querySelectorAll('.gv-tab[data-view]')).forEach(function (b) {
        b.classList.toggle('is-active', b.getAttribute('data-view') === v);
      });
      canvas.hidden = v === '3d';
      threeHost.hidden = v !== '3d';
      orbitHint.hidden = v !== '3d';
      if (v === '3d') {
        setOverlay('');
        ensure3d();
        if (threeScene) { sync3d(); }
      } else {
        if (v === '2d') setOverlay('');
        draw();
      }
    }

    /* ---------- 播放 ---------- */

    function tick(ts) {
      if (!playing || disposed) return;
      if (!lastTs) lastTs = ts;
      var dt = Math.min(80, ts - lastTs);
      lastTs = ts;
      pos = Math.min(total, pos + dt * speed);
      renderAll(true);
      if (pos >= total) { pause(); return; }
      raf = requestAnimationFrame(tick);
    }

    function play() {
      if (playing) return;
      if (pos >= total) pos = 0;
      playing = true;
      lastTs = 0;
      renderAll(false);
      raf = requestAnimationFrame(tick);
    }

    function pause() {
      playing = false;
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      renderAll(false);
    }

    function stepForward() {
      if (playing) pause();
      var cur = currentIndex();
      if (cur < 0) { pos = 0; renderAll(false); return; }
      var next = cur + 1;
      pos = next >= activeMoves.length ? total : cum[next];
      renderAll(true);
    }

    /* ---------- 事件 ---------- */

    [].slice.call(root.querySelectorAll('.gv-tab[data-view]')).forEach(function (b) {
      b.addEventListener('click', function () { setView(b.getAttribute('data-view')); });
    });
    [].slice.call(root.querySelectorAll('.gv-tab[data-cmp]')).forEach(function (b) {
      b.addEventListener('click', function () {
        var c = b.getAttribute('data-cmp');
        if (c === compare) return;
        compare = c;
        if (playing) pause();
        [].slice.call(root.querySelectorAll('.gv-tab[data-cmp]')).forEach(function (x) { x.classList.toggle('is-active', x === b); });
        var codeScroll = codeEl.scrollTop;
        buildCum();
        if (!viewUserMoved) fit2d();
        pos = total;
        renderCode();
        codeEl.scrollTop = codeScroll;
        renderStats();
        if (threeScene && !threeFailed) sync3d();
        renderAll(false);
      });
    });
    playBtn.addEventListener('click', function () { if (playing) pause(); else play(); });
    stepBtn.addEventListener('click', stepForward);
    resetBtn.addEventListener('click', function () {
      if (playing) pause();
      pos = 0; renderAll(true); play();
    });
    speedSel.addEventListener('change', function () { speed = Number(speedSel.value) || 1; });
    progress.addEventListener('input', function () {
      if (playing) pause();
      pos = (Number(progress.value) / 1000) * total;
      renderAll(true);
    });
    codeEl.addEventListener('click', function (e) {
      var line = e.target.closest('.gv-line');
      if (!line) return;
      var idx = Number(line.getAttribute('data-i'));
      for (var i = 0; i < activeMoves.length; i++) {
        if (activeMoves[i].codeIdx === idx) {
          if (playing) pause();
          pos = cum[i] + 0.001;
          renderAll(true);
          break;
        }
      }
    });

    // 2D 画布：拖拽平移、滚轮缩放、双击回正
    var dragging = false, dragX = 0, dragY = 0;
    canvas.addEventListener('pointerdown', function (e) {
      if (view !== '2d') return;
      dragging = true; dragX = e.clientX; dragY = e.clientY;
      try { canvas.setPointerCapture(e.pointerId); } catch (_) {}
    });
    canvas.title = '拖动平移 · 滚轮缩放 · 双击恢复适配';
    canvas.addEventListener('pointermove', function (e) {
      if (!dragging || view !== '2d') return;
      var dx = e.clientX - dragX, dy = e.clientY - dragY;
      if (dx || dy) viewUserMoved = true;
      view2d.tx += dx;
      view2d.ty += dy;
      dragX = e.clientX; dragY = e.clientY;
      draw();
    });
    function endDrag(e) { dragging = false; try { canvas.releasePointerCapture(e.pointerId); } catch (_) {} }
    canvas.addEventListener('pointerup', endDrag);
    canvas.addEventListener('pointercancel', endDrag);
    canvas.addEventListener('wheel', function (e) {
      if (view !== '2d') return;
      e.preventDefault();
      var r = canvas.getBoundingClientRect();
      var mx = e.clientX - r.left, my = e.clientY - r.top;
      var k = e.deltaY < 0 ? 1.12 : 1 / 1.12;
      viewUserMoved = true;
      view2d.tx = mx - (mx - view2d.tx) * k;
      view2d.ty = my - (my - view2d.ty) * k;
      view2d.scale *= k;
      draw();
    }, { passive: false });
    canvas.addEventListener('dblclick', function () { fit2d(); viewUserMoved = false; draw(); });

    var ro = new ResizeObserver(resizeCanvas);
    ro.observe(canvasWrap);

    /* ---------- 对外 ---------- */

    function refresh() {
      if (disposed) return;
      var frac = total > 0 ? pos / total : 1;
      var wasFull = Math.abs(frac - 1) < 0.001;
      var codeScroll = codeEl.scrollTop;
      result = compute();
      if (result.error) {
        setOverlay(result.error);
      }
      renderLegend();
      noteEl.textContent = result.note || '';
      renderCode();
      // 背景刷新别的卡时保持代码面板的滚动位置，不跳回第一行
      codeEl.scrollTop = codeScroll;
      renderStats();
      buildCum();
      pos = wasFull ? total : Math.min(total, frac * total);
      // 用户调过的 2D 缩放/平移保留；没动过才重新适配
      if (!viewUserMoved) fit2d();
      if (threeScene && !threeFailed) sync3d();
      resizeCanvas();
      renderAll(false);
    }

    function dispose() {
      disposed = true;
      if (playing) pause();
      if (raf) cancelAnimationFrame(raf);
      ro.disconnect();
      if (threeScene) { try { threeScene.dispose(); } catch (_) {} threeScene = null; }
      root.remove();
    }

    // 初始化为完成态（整条路径全亮、代码高亮最后一行）
    result = compute();
    renderLegend();
    noteEl.textContent = result.note || '';
    renderCode();
    renderStats();
    buildCum();
    pos = total;
    resizeCanvas();
    renderAll();

    return {
      root: root,
      refresh: refresh,
      pause: pause,
      dispose: dispose
    };
  };
})();
