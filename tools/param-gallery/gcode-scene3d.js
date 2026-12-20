/*
 * 真实 G-code 演示的 3D 视图（three.js）：
 * 路径按角色着色、Z 轴放大（Z_SCALE），支持拖拽旋转 / 滚轮缩放；只在切到 3D 视图时创建。
 */
(function () {
  'use strict';

  var THREE_PROMISE = null;
  function loadThree() {
    if (!THREE_PROMISE) THREE_PROMISE = import('./vendor/three.module.js');
    return THREE_PROMISE;
  }

  var Z_SCALE = 3.0;
  var ROLE_HEX = {
    glue: 0x2f9e5b,
    raised: 0xe0a83c,
    lower: 0x3a7bd5,
    ironing: 0x3a7bd5,
    support: 0x3fa66a,
    skipped: 0xd95d5d,
    travel: 0x5b626a,
    tower: 0xa987d8,
    prime: 0x5bc0be
  };

  window.createGcode3D = function createGcode3D(container) {
    var THREE = null;
    var renderer = null, scene = null, camera = null;
    var lines = null, marker = null, grid = null;
    var disposed = false;
    var cameraFitted = false;
    var moves = [];
    var currentMove = null;
    var bbox = null;
    var view = { theta: 0.68, phi: 0.95, radius: 50, target: null };
    var ro = null;

    function applyCamera() {
      if (!camera || !view.target) return;
      var sp = Math.sin(view.phi);
      camera.position.set(
        view.target.x + view.radius * sp * Math.sin(view.theta),
        view.target.y + view.radius * Math.cos(view.phi),
        view.target.z + view.radius * sp * Math.cos(view.theta)
      );
      camera.lookAt(view.target);
    }

    function render() {
      if (!renderer || disposed) return;
      renderer.render(scene, camera);
    }

    function resize() {
      if (!renderer) return;
      var w = container.clientWidth, h = container.clientHeight;
      if (w <= 0 || h <= 0) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      render();
    }

    function mapPoint(x, y, z) {
      var cx = bbox ? (bbox.minX + bbox.maxX) / 2 : 0;
      var cy = bbox ? (bbox.minY + bbox.maxY) / 2 : 0;
      var zmin = bbox ? bbox.minZ : 0;
      return new THREE.Vector3(x - cx, (z - zmin) * Z_SCALE, -(y - cy));
    }

    function rebuild() {
      if (!renderer) return;
      if (lines) { scene.remove(lines); lines.geometry.dispose(); lines.material.dispose(); lines = null; }
      if (grid) { scene.remove(grid); grid = null; }
      if (!moves.length || !bbox) { render(); return; }

      var pos = new Float32Array(moves.length * 2 * 3);
      var col = new Float32Array(moves.length * 2 * 3);
      var c = new THREE.Color();
      moves.forEach(function (m, i) {
        var a = mapPoint(m.x1, m.y1, m.z);
        var b = mapPoint(m.x2, m.y2, m.z);
        pos[i * 6] = a.x; pos[i * 6 + 1] = a.y; pos[i * 6 + 2] = a.z;
        pos[i * 6 + 3] = b.x; pos[i * 6 + 4] = b.y; pos[i * 6 + 5] = b.z;
        var hex = ROLE_HEX[m.role] || 0x2f9e5b;
        c.setHex(hex);
        if (m.role === 'travel' || m.role === 'skipped') c.multiplyScalar(0.62);
        for (var v = 0; v < 2; v++) {
          col[i * 6 + v * 3] = c.r; col[i * 6 + v * 3 + 1] = c.g; col[i * 6 + v * 3 + 2] = c.b;
        }
      });
      var geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      geo.setAttribute('color', new THREE.BufferAttribute(col, 3));
      lines = new THREE.LineSegments(geo, new THREE.LineBasicMaterial({ vertexColors: true, transparent: true, opacity: 0.95 }));
      scene.add(lines);

      // 底部网格参照
      var size = Math.max(bbox.maxX - bbox.minX, bbox.maxY - bbox.minY, 4) * 1.3;
      grid = new THREE.GridHelper(size, 10, 0x39424b, 0x252b31);
      grid.position.set(0, -0.02, 0);
      scene.add(grid);

      // 相机：只首次适配；之后刷新数据保留用户旋转/缩放/位置
      var zr = Math.max((bbox.maxZ - bbox.minZ) * Z_SCALE, 1);
      view.target = new THREE.Vector3(0, zr / 2, 0);
      if (!cameraFitted) {
        view.radius = Math.max(size * 0.82, zr * 1.15) + 4.5;
        cameraFitted = true;
      }
      applyCamera();
      render();
    }

    function setBoxAndData(nextMoves) {
      moves = nextMoves || [];
      bbox = null;
      if (moves.length) {
        bbox = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity, minZ: Infinity, maxZ: -Infinity };
        moves.forEach(function (m) {
          bbox.minX = Math.min(bbox.minX, m.x1, m.x2); bbox.maxX = Math.max(bbox.maxX, m.x1, m.x2);
          bbox.minY = Math.min(bbox.minY, m.y1, m.y2); bbox.maxY = Math.max(bbox.maxY, m.y1, m.y2);
          bbox.minZ = Math.min(bbox.minZ, m.z); bbox.maxZ = Math.max(bbox.maxZ, m.z);
        });
      }
      if (THREE) rebuild();
    }

    function setCurrent(move) {
      currentMove = move || null;
      if (!THREE || !marker) return;
      if (!currentMove || !bbox) { marker.visible = false; return; }
      marker.visible = true;
      var p = mapPoint(currentMove.x2, currentMove.y2, currentMove.z);
      marker.position.copy(p);
    }

    function init() {
      THREE = arguments[0];
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.setClearColor(0x000000, 0);
      container.appendChild(renderer.domElement);

      scene = new THREE.Scene();
      camera = new THREE.PerspectiveCamera(40, 1, 0.1, 800);
      scene.add(new THREE.HemisphereLight(0xe4ebf2, 0x15171a, 1.2));
      var key = new THREE.DirectionalLight(0xffffff, 1.6);
      key.position.set(30, 50, 25);
      scene.add(key);

      marker = new THREE.Mesh(
        new THREE.SphereGeometry(0.5, 16, 12),
        new THREE.MeshStandardMaterial({ color: 0xfff1d0, emissive: 0xe0a83c, emissiveIntensity: 0.9, roughness: 0.4 })
      );
      marker.visible = false;
      scene.add(marker);

      var dom = renderer.domElement;
      var dragging = false, lx = 0, ly = 0;
      dom.addEventListener('pointerdown', function (e) { dragging = true; lx = e.clientX; ly = e.clientY; try { dom.setPointerCapture(e.pointerId); } catch (_) {} });
      dom.addEventListener('pointermove', function (e) {
        if (!dragging) return;
        var dx = e.clientX - lx, dy = e.clientY - ly;
        lx = e.clientX; ly = e.clientY;
        view.theta -= dx * 0.006;
        view.phi = Math.min(1.42, Math.max(0.22, view.phi - dy * 0.006));
        applyCamera(); render();
      });
      function end(e) { dragging = false; try { dom.releasePointerCapture(e.pointerId); } catch (_) {} }
      dom.addEventListener('pointerup', end);
      dom.addEventListener('pointercancel', end);
      dom.addEventListener('wheel', function (e) {
        e.preventDefault();
        view.radius = Math.min(400, Math.max(8, view.radius * (1 + e.deltaY * 0.0009)));
        applyCamera(); render();
      }, { passive: false });

      ro = new ResizeObserver(resize);
      ro.observe(container);
      resize();
      rebuild();
      setCurrent(currentMove);
    }

    var ready = loadThree().then(function (TH) {
      if (disposed) return;
      init(TH);
    });

    return {
      ready: ready,
      setData: function (moves) { setBoxAndData(moves); },
      setCurrent: function (move) { setCurrent(move); render(); },
      render: render,
      dispose: function () {
        disposed = true;
        if (ro) ro.disconnect();
        if (renderer) {
          if (renderer.domElement.parentNode) renderer.domElement.parentNode.removeChild(renderer.domElement);
          renderer.dispose();
        }
      }
    };
  };
})();
