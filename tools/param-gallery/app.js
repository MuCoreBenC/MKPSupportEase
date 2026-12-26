/*
 * 全量 125 项参数示例图：分类导航 + 搜索/形态筛选 + 懒挂载卡片 + 示意图 / 真实 G-code 切换。
 * 数据来自 data/gallery-data.js（由 tools/build-gallery-data.mjs 生成）。
 */
(function () {
  'use strict';

  var DATA = window.GALLERY_DATA;
  var sectionsEl = document.getElementById('sections');
  if (!DATA || !window.ParamDiagrams) {
    sectionsEl.innerHTML = '<div class="empty">数据未加载：缺少 <code>data/gallery-data.js</code> 或 <code>diagrams.js</code>，请先运行 <code>node tools/build-gallery-data.mjs</code>。</div>';
    return;
  }

  var DIAG = window.ParamDiagrams;
  var ITEMS = DATA.params;
  var BY_KEY = {};
  ITEMS.forEach(function (it) { BY_KEY[it.key] = it; });

  var GROUP_ORDER = ['glue', 'wiping', 'fan', 'offset', 'gcode', 'advanced', 'internal'];
  var GROUP_HINTS = {
    glue: '涂胶怎么画、涂多高、熨烫与留白',
    wiping: '擦料塔、擦嘴、圆盘与安全参数',
    fan: '风扇、降温与等待',
    offset: '笔尖偏移与涂胶速度',
    gcode: '收笔 / 落笔指令、点位与回抽',
    advanced: '涂胶分组/速度/等待、润笔、Z 抬升、校准、机型专属',
    internal: '离塔螺旋与回抽（开发者选项）'
  };
  var GROUP_LABELS = {};
  ITEMS.forEach(function (it) { if (!GROUP_LABELS[it.group]) GROUP_LABELS[it.group] = it.groupLabel; });
  // 分组顺序取 7 个页签；缺了也兜底按现有分组
  GROUP_ORDER = GROUP_ORDER.filter(function (g) { return ITEMS.some(function (it) { return it.group === g; }); });

  var SHAPE_FILTERS = [
    { id: 'all', label: '全部', shapes: null },
    { id: 'path', label: '路径走线', shapes: ['path', 'tower'] },
    { id: 'height', label: '高度空间', shapes: ['height'] },
    { id: 'gauge', label: '数值标尺', shapes: ['gauge'] },
    { id: 'switch', label: '开关 / 选项', shapes: ['switch', 'enum'] },
    { id: 'text', label: '模板 / 说明', shapes: ['template', 'text'] }
  ];

  /* ---------------- 状态 ---------------- */

  var state = {};
  ITEMS.forEach(function (it) {
    if (it.valueType === 'bool') state[it.key] = !!it.defaultValue;
    else if (it.valueType === 'string') state[it.key] = it.defaultValue;
    else state[it.key] = Number(it.defaultValue);
  });
  // 演示友好初值：让页面一打开、一切到真实 G-code 就能看到参数确实改了代码（注册表默认值仍显示在「注册表原文与参数信息」里）
  state['wiping.glue_sparse_ratio'] = 50;
  state['wiping.ironing_keepout'] = 5;
  state['wiping.ironing_keepout_mode'] = 'bbox';
  state['wiping.glue_edge_lines'] = 1;
  state['wiping.glue_edge_lift'] = 0.5;
  // 熨烫：开启 + 默认覆盖阈值 10% + 上限 0.5 mm → A 组保留、B 组回退，拖动任意一个阈值都能看到变化
  state['wiping.ironing_mode'] = 'on';
  state['wiping.ironing_e_sum_limit'] = 0.5;
  // 以下参数的注册表默认值在真实切片里正好等于“无变化”（0、1、1× 等），示例初值换成能看出改动的值
  state['toolhead.offset.x'] = 2;
  state['toolhead.offset.y'] = -1;
  state['toolhead.MKP_extrude_spread'] = true;
  state['toolhead.MKP_retract_speed'] = 30;
  state['toolhead.MKP_extrude_speed'] = 30;
  state['wiping.glue_pass_count'] = 2;
  state['wiping.small_feature_factor'] = 0.8;
  state['wiping.swap_hop_height'] = 1.5;
  state['wiping.tower_extrude_ratio'] = 1.15;
  state['wiping.tower_first_layer_flow'] = 1.2;
  state['wiping.tower_glue_layer_speed'] = 50;
  state['wiping.glue_z_compensation_bed_bl'] = 0.05;
  state['wiping.glue_z_compensation_bed_br'] = -0.03;
  state['wiping.glue_z_compensation_bed_fl'] = 0.02;
  state['wiping.glue_z_compensation_bed_fr'] = 0.04;
  state['wiping.glue_z_compensation_patch_bl'] = 0.04;
  state['wiping.glue_z_compensation_patch_br'] = -0.02;
  state['wiping.glue_z_compensation_patch_fl'] = 0.03;
  state['wiping.glue_z_compensation_patch_fr'] = 0.05;

  var view = { group: 'glue', query: '', shape: 'all' };
  var uiState = {}; // key -> { mode: 'diagram' | 'gcode' }
  var mounted = {}; // key -> rec
  var observer = null;

  /* ---------------- 小工具 ---------------- */

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function esc(s) {
    return String(s == null ? '' : s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  }

  function zeroBadge(z) {
    switch (z) {
      case 'LiteralZero': return { cls: 'badge-literal', text: '0 = 真实零值' };
      case 'Disabled': return { cls: 'badge-disabled', text: '0 = 关闭' };
      case 'NoEffect': return { cls: 'badge-disabled', text: '0 = 不等待 / 不补偿' };
      case 'Auto': return { cls: 'badge-literal', text: '0 = 自动按公式算' };
      case 'Unset': return { cls: 'badge-none', text: '0 = 未设置（回落默认）' };
      case 'Unknown': return { cls: 'badge-unknown', text: '0 含义待确认' };
      case 'NotApplicable': return { cls: 'badge-none', text: '0 语义不适用' };
      default: return { cls: 'badge-none', text: '0 语义：' + z };
    }
  }

  function normalizeNumber(raw, item) {
    if (!isFinite(raw)) return null;
    var v = Math.min(item.max, Math.max(item.min, raw));
    var step = item.step || 1;
    var q = Math.round((v - item.min) / step) * step + item.min;
    return Number(q.toFixed(4));
  }

  function numberInputText(v, item) {
    var step = item.step || 1;
    var d = step < 0.01 ? 3 : step < 0.1 ? 2 : step < 1 ? 1 : 0;
    return String(Number(Number(v).toFixed(d)));
  }

  function setState(key, value) {
    state[key] = value;
    refreshAll();
  }

  function refreshAll() {
    Object.keys(mounted).forEach(function (k) {
      if (mounted[k] && mounted[k].refresh) mounted[k].refresh();
    });
  }

  /* ---------------- 卡片：图例 ---------------- */

  function diagramLegend(item) {
    if (item.key === 'wiping.glue_sparse_ratio') {
      return [{ tone: 'green-line', label: '保留的移动' }, { tone: 'gray-dash', label: '被抽掉的移动' }, { tone: 'amber-line', label: '首尾强制保留' }];
    }
    if (item.key === 'wiping.ironing_keepout' || item.key === 'wiping.ironing_keepout_mode') {
      return [{ tone: 'blue-face', label: '熨烫面' }, { tone: 'green-line', label: '支撑涂胶线' }, { tone: 'amber-zone', label: '留白框' }, { tone: 'red-line', label: '整组跳过' }];
    }
    if (item.shape === 'height') {
      if (item.key.indexOf('glue_z_compensation_') >= 0) return [{ tone: 'amber-line', label: '当前角补偿' }, { tone: 'blue-face', label: '板面四角' }];
      return [{ tone: 'green-line', label: '低位涂胶' }, { tone: 'amber-line', label: '抬高 / 抬笔' }, { tone: 'gray-dash', label: 'Z 轴示意放大' }];
    }
    if (item.shape === 'tower') return [{ tone: 'blue-face', label: '擦料塔' }, { tone: 'amber-line', label: '出料 / 位置' }];
    if (item.shape === 'gauge') return [{ tone: 'green-line', label: '当前值' }, { tone: 'gray-dash', label: '量程范围' }];
    if (item.shape === 'switch') return [{ tone: 'green-line', label: '开启生效' }, { tone: 'gray-dash', label: '关闭不生效' }];
    if (item.shape === 'enum') return [{ tone: 'amber-zone', label: '当前选项' }];
    return [];
  }

  /* ---------------- 控件 ---------------- */

  function makeNumberControl(item, onRefresh) {
    var wrap = el('div', 'controls');
    var row = el('div', 'control-row');

    var slider = document.createElement('input');
    slider.type = 'range';
    slider.className = 'slider';
    slider.min = String(item.min);
    slider.max = String(item.max);
    slider.step = String(item.step || 1);
    slider.setAttribute('aria-label', item.newLabel);

    var numWrap = document.createElement('label');
    numWrap.className = 'num-wrap';
    var num = document.createElement('input');
    num.type = 'number';
    num.className = 'num-input';
    num.min = String(item.min);
    num.max = String(item.max);
    num.step = String(item.step || 1);
    num.setAttribute('aria-label', item.newLabel + ' 数值');
    var unit = el('span', 'num-unit', item.unit || '');
    numWrap.append(num, unit);
    row.append(slider, numWrap);

    var presetRow = el('div', 'preset-row');
    var presets = [];

    var typical = DIAG.typicalValue(item);
    var minLabel = item.zeroSemantics === 'Disabled' ? '0 关闭' : (item.key === 'wiping.glue_sparse_ratio' ? '0 不稀' : '最小');
    var defs = [
      { label: minLabel, value: item.min },
      { label: '典型', value: typical },
      { label: '最大', value: item.max }
    ];
    // 去重（典型等于最小/最大时少一个按钮）
    var seen = {};
    defs.forEach(function (d) {
      var id = String(d.value);
      if (seen[id]) return;
      seen[id] = true;
      var btn = el('button', 'preset', d.label);
      btn.type = 'button';
      btn.title = DIAG.formatValue(item, d.value);
      btn.addEventListener('click', function () {
        var v = normalizeNumber(d.value, item);
        if (v !== null) setState(item.key, v);
      });
      presetRow.append(btn);
      presets.push({ btn: btn, value: d.value });
    });

    slider.addEventListener('input', function () {
      var v = normalizeNumber(parseFloat(slider.value), item);
      if (v !== null) setState(item.key, v);
    });
    num.addEventListener('change', function () {
      var v = normalizeNumber(parseFloat(num.value), item);
      if (v !== null) setState(item.key, v);
      else onRefresh();
    });
    num.addEventListener('keydown', function (e) { if (e.key === 'Enter') num.blur(); });

    wrap.append(row, presetRow);

    return {
      el: wrap,
      refresh: function () {
        var v = Number(state[item.key]);
        slider.value = String(v);
        if (document.activeElement !== num) num.value = numberInputText(v, item);
        presets.forEach(function (p) {
          p.btn.classList.toggle('is-active', Math.abs(Number(p.value) - v) < 1e-6);
        });
      }
    };
  }

  function makeChoiceControl(item, legendLabel) {
    var wrap = el('div', 'controls');
    var seg = el('div', 'segmented');
    var btns = [];
    var options;
    if (item.valueType === 'bool') {
      options = [{ label: '关闭', value: false }, { label: '开启', value: true }];
    } else {
      options = (item.choices || []).map(function (c) { return { label: c.label, value: c.value, sub: c.value }; });
    }
    options.forEach(function (o) {
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'seg-btn';
      if (o.sub) {
        var s1 = el('span', '', o.label);
        var s2 = el('span', 'seg-sub', String(o.sub));
        b.append(s1, s2);
      } else {
        b.textContent = o.label;
      }
      b.addEventListener('click', function () {
        if (item.key === 'wiping.ironing_keepout_mode' && Number(state['wiping.ironing_keepout']) <= 0) return;
        setState(item.key, o.value);
      });
      seg.append(b);
      btns.push({ btn: b, value: o.value });
    });
    wrap.append(seg);
    if (item.key === 'wiping.ironing_keepout_mode') {
      var note = el('p', 'disabled-note', '熨烫周边留白 = 0，此项不显示（showWhen：留白 > 0 才可选）');
      wrap.append(note);
      wrap._note = note;
    }
    return {
      el: wrap,
      refresh: function () {
        var disabled = item.key === 'wiping.ironing_keepout_mode' && Number(state['wiping.ironing_keepout']) <= 0;
        wrap.classList.toggle('is-disabled', disabled);
        if (wrap._note) wrap._note.classList.toggle('is-on', disabled);
        var v = state[item.key];
        btns.forEach(function (it) {
          it.btn.disabled = disabled;
          it.btn.classList.toggle('is-active', !disabled && it.value === v);
        });
      }
    };
  }

  function makeTemplateControl(item) {
    var wrap = el('div', 'controls');
    var ta = document.createElement('textarea');
    ta.className = 'tpl-input';
    ta.rows = 3;
    ta.spellcheck = false;
    ta.setAttribute('aria-label', item.newLabel);
    ta.value = String(state[item.key] || '');
    ta.addEventListener('input', function () { setState(item.key, ta.value); });
    wrap.append(ta);
    return {
      el: wrap,
      refresh: function () {
        if (document.activeElement !== ta) ta.value = String(state[item.key] || '');
      }
    };
  }

  /* ---------------- 卡片构建 ---------------- */

  function buildCard(item) {
    var ui = uiState[item.key] || (uiState[item.key] = { mode: 'diagram' });
    var badge = zeroBadge(item.zeroSemantics);

    var card = el('article', 'card');
    card.dataset.key = item.key;
    card.dataset.shape = item.shape;
    if (item.demoId) card.dataset.demo = item.demoId;
    if (ui.mode === 'gcode') card.classList.add('is-gcode');

    // 头部
    var head = el('header', 'card-head');
    var title = el('div', 'card-title');
    var h3 = document.createElement('h3');
    var nl = el('span', 'new-label', item.newLabel);
    var ol = el('span', 'orig-label', '（' + item.originalLabel + '）');
    h3.append(nl, ol);
    title.append(h3);
    var keyLine = el('div', 'key-line');
    var code = el('code', '', item.key);
    keyLine.append(code);
    if (item.deprecated) keyLine.append(el('span', 'dep-tag', '已停用'));
    if (item.futureHook) keyLine.append(el('span', 'hook-tag', '以后可演示'));
    title.append(keyLine);
    head.append(title);

    var tools = el('div', 'card-tools');
    var bdg = el('span', 'badge ' + badge.cls, badge.text);
    bdg.title = 'zeroSemantics = ' + item.zeroSemantics + '（参数注册表口径）';
    tools.append(bdg);
    head.append(tools);
    card.append(head);

    // 图面区域
    var stageWrap = el('div', 'stage-wrap');
    var stageDiagram = el('div', 'stage stage-diagram');
    var diagramHost = el('div', 'stage-diagram-host');
    stageDiagram.append(diagramHost);
    var readout = el('div', 'readout');
    stageDiagram.append(readout);
    var watermark = el('div', 'watermark');
    stageDiagram.append(watermark);
    stageWrap.append(stageDiagram);
    var diagramLegendEl = el('div', 'legend diagram-legend');
    diagramLegend(item).forEach(function (it) {
      var span = el('span', 'legend-item');
      var sw = el('span', 'swatch swatch-' + it.tone);
      span.append(sw, document.createTextNode(it.label));
      diagramLegendEl.append(span);
    });
    var stageGcode = el('div', 'stage-gcode');
    stageGcode.hidden = true;
    stageWrap.append(diagramLegendEl, stageGcode);
    card.append(stageWrap);

    // 控件
    var control;
    if (item.shape === 'template') control = makeTemplateControl(item);
    else if (item.valueType === 'bool' || item.valueType === 'string') control = makeChoiceControl(item);
    else control = makeNumberControl(item, function () { rec.refresh(); });
    card.append(control.el);

    // 描述
    card.append(el('p', 'new-desc', item.newDesc));
    if (item.futureHook) {
      card.append(el('p', 'hook', '以后可演示：' + item.futureHook));
    }

    // 注册表原文
    var details = document.createElement('details');
    details.className = 'registry';
    var summary = document.createElement('summary');
    summary.textContent = '注册表原文与参数信息';
    details.append(summary);
    var orig = el('p', 'registry-orig');
    orig.innerHTML = '<b>注册表原描述：</b>' + esc(item.originalDesc);
    details.append(orig);
    var metaBits = [];
    metaBits.push('key: ' + item.key);
    metaBits.push('原分区: ' + (item.tabLabel || '') + ' / ' + (item.sectionLabel || ''));
    metaBits.push('类型: ' + item.valueType + ' / ' + item.uiComponent);
    if (item.min != null) metaBits.push('范围: ' + item.min + ' ~ ' + item.max + '（步进 ' + item.step + (item.unit ? '，单位 ' + item.unit : '') + '）');
    metaBits.push('默认值: ' + (item.defaultValue == null ? '—' : item.defaultValue));
    metaBits.push('zeroSemantics: ' + item.zeroSemantics);
    if (item.choices && item.choices.length) metaBits.push('选项: ' + item.choices.map(function (c) { return c.label + '(' + c.value + ')'; }).join(' / '));
    if (item.parentKey) {
      var parent = BY_KEY[item.parentKey];
      metaBits.push('受父项控制: ' + (parent ? parent.newLabel + '（' + parent.originalLabel + '）' : item.parentKey));
    }
    if (item.deprecated) metaBits.push('deprecated: true（旧预设仍可读）');
    var metaList = el('ul', 'meta-list');
    metaBits.forEach(function (t) { metaList.append(el('li', '', t)); });
    details.append(metaList);
    card.append(details);

    /* ---------- 图面初始化 ---------- */

    var diagram = DIAG.mount(diagramHost, item, {
      get: function (key) { return state[key]; },
      getState: function () { return state; }
    });

    var rec = {
      key: item.key,
      item: item,
      card: card,
      control: control,
      diagram: diagram,
      readout: readout,
      watermark: watermark,
      stageDiagram: stageDiagram,
      stageGcode: stageGcode,
      diagramLegendEl: diagramLegendEl,
      viewer: null,
      refresh: null,
      dispose: null
    };

    function edgeWatermark() {
      var lines = Number(state['wiping.glue_edge_lines']);
      var lift = Number(state['wiping.glue_edge_lift']);
      if (lines > 0 && lift > 0) return '';
      var missing = [];
      if (lines <= 0) missing.push('边缘带条数 = 0');
      if (lift <= 0) missing.push('边缘抬起高度 = 0.0 mm');
      return '未启用 · ' + missing.join(' 且 ');
    }

    function updateWatermark() {
      var text = '';
      if (item.key === 'wiping.ironing_keepout_mode' && Number(state['wiping.ironing_keepout']) <= 0) {
        text = '留白 = 0 · 本项不显示';
      } else if (item.key === 'wiping.glue_edge_lines' || item.key === 'wiping.glue_edge_lift') {
        text = edgeWatermark();
      }
      watermark.textContent = text;
      watermark.classList.toggle('is-on', !!text);
      if (item.key === 'wiping.ironing_keepout_mode') {
        control.el.classList.toggle('is-disabled', Number(state['wiping.ironing_keepout']) <= 0);
      }
    }

    function setMode(mode) {
      ui.mode = mode;
      card.classList.toggle('is-gcode', mode === 'gcode');
      if (card.parentNode && card.parentNode.classList) {
        card.parentNode.classList.toggle('is-gcode-slot', mode === 'gcode');
      }
      if (mode === 'gcode') {
        openViewer();
        stageDiagram.hidden = true;
        diagramLegendEl.hidden = true;
        stageGcode.hidden = false;
      } else {
        closeViewer();
        stageDiagram.hidden = false;
        diagramLegendEl.hidden = false;
        stageGcode.hidden = true;
      }
    }

    function openViewer() {
      if (rec.viewer) return;
      var demoId = item.demoId;
      var sliceId = window.GcodeDemos && window.GcodeDemos.sliceIdFor ? window.GcodeDemos.sliceIdFor(demoId) : null;
      var slice = sliceId ? DATA.slices[sliceId] : null;
      stageGcode.innerHTML = '';
      if (!slice) {
        stageGcode.innerHTML = '<div class="gv-missing">缺少 G-code 切片：' + esc(sliceId || '—') + '</div>';
        return;
      }
      try {
        rec.viewer = window.createGcodeViewer(stageGcode, {
          slice: slice,
          demoId: demoId,
          item: item,
          key: item.key,
          getState: function () { return state; }
        });
      } catch (e) {
        stageGcode.innerHTML = '<div class="gv-missing">G-code 演示初始化失败：' + esc(e.message || e) + '</div>';
        console.error(e);
      }
    }

    function closeViewer() {
      if (rec.viewer) {
        try { rec.viewer.dispose(); } catch (_) {}
        rec.viewer = null;
        stageGcode.innerHTML = '';
      }
    }

    if (item.demoId) {
      var modeSeg = el('div', 'segmented card-mode');
      var bDiag = document.createElement('button');
      bDiag.type = 'button';
      bDiag.className = 'seg-btn';
      bDiag.innerHTML = '<span>示意图</span>';
      var bGcode = document.createElement('button');
      bGcode.type = 'button';
      bGcode.className = 'seg-btn';
      bGcode.innerHTML = '<span>真实 G-code</span>';
      modeSeg.append(bDiag, bGcode);
      tools.append(modeSeg);

      function syncModeButtons() {
        bDiag.classList.toggle('is-active', ui.mode !== 'gcode');
        bGcode.classList.toggle('is-active', ui.mode === 'gcode');
      }
      bDiag.addEventListener('click', function () { if (ui.mode === 'gcode') { setMode('diagram'); syncModeButtons(); } });
      bGcode.addEventListener('click', function () { if (ui.mode !== 'gcode') { setMode('gcode'); syncModeButtons(); } });
      syncModeButtons();
      if (ui.mode === 'gcode') setMode('gcode');
    }

    rec.refresh = function () {
      control.refresh();
      diagram.update();
      updateWatermark();
      if (item.shape === 'template') readout.textContent = '模板';
      else if (item.shape === 'text') readout.textContent = '无图';
      else if (item.key === 'wiping.ironing_keepout_mode' && Number(state['wiping.ironing_keepout']) <= 0) readout.textContent = '不显示';
      else readout.textContent = DIAG.formatValue(item, state[item.key]);
      if (rec.viewer) rec.viewer.refresh();
    };

    rec.dispose = function () {
      closeViewer();
      try { diagram.dispose && diagram.dispose(); } catch (_) {}
      card.remove();
    };

    rec.refresh();
    return rec;
  }

  /* ---------------- 列表与筛选 ---------------- */

  function matchShape(item) {
    var f = SHAPE_FILTERS.filter(function (x) { return x.id === view.shape; })[0];
    if (!f || !f.shapes) return true;
    return f.shapes.indexOf(item.shape) >= 0;
  }

  function visibleItems() {
    var q = view.query.trim().toLowerCase();
    return ITEMS.filter(function (it) {
      if (!matchShape(it)) return false;
      if (!q) return it.group === view.group;
      var hay = [it.newLabel, it.originalLabel, it.key, it.newDesc, it.groupLabel, it.sectionLabel].join(' ').toLowerCase();
      return hay.indexOf(q) >= 0;
    });
  }

  function sectionOrder() {
    var order = {};
    var idx = 0;
    (DATA.tabs || []).forEach(function (tab) {
      (tab.sections || []).forEach(function (sec) {
        order[tab.id + '|' + sec.id] = idx++;
      });
    });
    return order;
  }
  var SEC_ORDER = sectionOrder();

  function groupBySection(items) {
    var map = {};
    items.forEach(function (it) {
      var k = it.group + '|' + it.sectionId;
      if (!map[k]) map[k] = { key: k, group: it.group, groupLabel: it.groupLabel, sectionId: it.sectionId, label: it.sectionLabel, items: [] };
      map[k].items.push(it);
    });
    var list = Object.keys(map).map(function (k) { return map[k]; });
    list.sort(function (a, b) {
      var ga = GROUP_ORDER.indexOf(a.group), gb = GROUP_ORDER.indexOf(b.group);
      if (ga !== gb) return ga - gb;
      return (SEC_ORDER[a.key] == null ? 999 : SEC_ORDER[a.key]) - (SEC_ORDER[b.key] == null ? 999 : SEC_ORDER[b.key]);
    });
    return list;
  }

  function teardownAll() {
    if (observer) { observer.disconnect(); observer = null; }
    Object.keys(mounted).forEach(function (k) {
      try { mounted[k].dispose(); } catch (e) { console.error(e); }
    });
    mounted = {};
  }

  function renderList() {
    teardownAll();
    sectionsEl.innerHTML = '';
    var items = visibleItems();
    updateToolbarState(items.length);
    if (!items.length) {
      sectionsEl.innerHTML = '<div class="empty">没有匹配的参数。换一个关键词，或把形态筛选切回「全部」。</div>';
      return;
    }
    var q = view.query.trim();
    var sections = groupBySection(items);
    var slots = [];

    observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) {
        if (en.isIntersecting) mountSlot(en.target);
      });
    }, { rootMargin: '320px 0px' });

    var frag = document.createDocumentFragment();
    sections.forEach(function (sec) {
      var secEl = document.createElement('section');
      secEl.className = 'param-section';
      var head = el('div', 'section-head');
      var h2 = document.createElement('h2');
      h2.textContent = (q ? sec.groupLabel + ' · ' : '') + sec.label;
      var sub = el('span', 'section-sub', sec.items.length + ' 项');
      head.append(h2, sub);
      if (GROUP_HINTS[sec.group]) {
        var hint = el('span', 'section-hint', GROUP_HINTS[sec.group]);
        head.append(hint);
      }
      var grid = el('div', 'grid grid-cards');
      sec.items.forEach(function (it) {
        var slot = el('div', 'card-slot');
        slot.dataset.key = it.key;
        slot._item = it;
        slot.innerHTML = '<div class="card-skeleton"><b>' + esc(it.newLabel) + '</b><span>' + esc(it.originalLabel) + '</span><small>' + esc(it.key) + '</small></div>';
        grid.append(slot);
        slots.push(slot);
      });
      secEl.append(head, grid);
      frag.append(secEl);
    });
    sectionsEl.append(frag);
    slots.forEach(function (s) { observer.observe(s); });
  }

  function mountSlot(slot) {
    if (slot.dataset.mounted === '1') return;
    slot.dataset.mounted = '1';
    var item = slot._item;
    var card;
    try {
      var rec = buildCard(item);
      mounted[item.key] = rec;
      card = rec.card;
    } catch (e) {
      console.error(e);
      slot.innerHTML = '<div class="card card-error">卡片构建失败（' + esc(item.key) + '）：' + esc(e.message || e) + '</div>';
      return;
    }
    slot.innerHTML = '';
    slot.append(card);
    if (card.classList.contains('is-gcode')) slot.classList.add('is-gcode-slot');
  }

  /* ---------------- 工具栏 ---------------- */

  var groupTabsEl = document.getElementById('group-tabs');
  var shapeFiltersEl = document.getElementById('shape-filters');
  var searchInput = document.getElementById('search');
  var resultCountEl = document.getElementById('result-count');
  var tabBtns = {};
  var shapeBtns = {};

  function buildToolbar() {
    GROUP_ORDER.forEach(function (g) {
      var list = ITEMS.filter(function (it) { return it.group === g; });
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'group-tab';
      b.dataset.group = g;
      b.setAttribute('role', 'tab');
      b.title = GROUP_HINTS[g] || '';
      var label = el('span', 'gt-label', GROUP_LABELS[g] || g);
      var count = el('span', 'gt-count', String(list.length));
      b.append(label, count);
      b.addEventListener('click', function () {
        view.group = g;
        view.query = '';
        searchInput.value = '';
        renderList();
      });
      groupTabsEl.append(b);
      tabBtns[g] = b;
    });

    SHAPE_FILTERS.forEach(function (f) {
      var count = f.shapes ? ITEMS.filter(function (it) { return f.shapes.indexOf(it.shape) >= 0; }).length : ITEMS.length;
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'shape-pill';
      b.dataset.shape = f.id;
      b.textContent = f.label + ' ' + count;
      b.addEventListener('click', function () {
        view.shape = f.id;
        renderList();
      });
      shapeFiltersEl.append(b);
      shapeBtns[f.id] = b;
    });
  }

  function updateToolbarState(count) {
    var q = view.query.trim();
    Object.keys(tabBtns).forEach(function (g) {
      var active = !q && g === view.group;
      tabBtns[g].classList.toggle('is-active', active);
      tabBtns[g].setAttribute('aria-selected', active ? 'true' : 'false');
    });
    Object.keys(shapeBtns).forEach(function (id) {
      shapeBtns[id].classList.toggle('is-active', id === view.shape);
    });
    if (q) {
      resultCountEl.textContent = '搜索「' + q + '」：命中 ' + count + ' 项';
    } else {
      var f = SHAPE_FILTERS.filter(function (x) { return x.id === view.shape; })[0];
      resultCountEl.textContent = (GROUP_LABELS[view.group] || view.group) + '：' + count + ' 项' + (f && f.id !== 'all' ? ' · 形态：' + f.label : '');
    }
  }

  searchInput.addEventListener('input', function () {
    view.query = searchInput.value;
    renderList();
  });

  buildToolbar();
  renderList();
})();
