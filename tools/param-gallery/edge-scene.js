/*
 * 边缘带 3D 示意场景：一块涂胶面 + 12 条平行涂胶线。
 * 边缘带内的线「照涂但抬笔」：抬到 lift 对应高度并变琥珀色，两端用竖线投影到板面。
 * 高度按视觉放大（高度示意 · Z 轴放大），不是真实比例。
 */
(function () {
  'use strict';

  var threePromise = null;
  function loadThree() {
    if (!threePromise) threePromise = import('./vendor/three.module.js');
    return threePromise;
  }

  var LINE_COUNT = 12;
  var PITCH = 1.8;
  var LINE_HALF_X = 11;
  var BOARD = { w: 27, h: 0.5, d: 23 };

  window.createEdgeScene = function createEdgeScene(container) {
    var disposed = false;
    var THREE = null;
    var renderer = null;
    var scene = null;
    var camera = null;
    var target = null;
    var lineMeshes = [];
    var greenMat = null;
    var amberMat = null;
    var bandTop = null;
    var bandBottom = null;
    var connectors = null;
    var connGeo = null;
    var connPos = null;
    var resizeObserver = null;

    var state = { lines: 0, lift: 0 };
    var view = { theta: 0.68, phi: 0.95, radius: 42 };

    function applyCamera() {
      if (!camera || !target) return;
      var sinPhi = Math.sin(view.phi);
      camera.position.set(
        target.x + view.radius * sinPhi * Math.sin(view.theta),
        target.y + view.radius * Math.cos(view.phi),
        target.z + view.radius * sinPhi * Math.cos(view.theta)
      );
      camera.lookAt(target);
    }

    function render() {
      if (!renderer || disposed) return;
      renderer.render(scene, camera);
    }

    function resize() {
      if (!renderer) return;
      var w = container.clientWidth;
      var h = container.clientHeight;
      if (w <= 0 || h <= 0) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      render();
    }

    function apply(next) {
      state = { lines: next.lines, lift: next.lift };
      if (!renderer) return;

      var active = state.lines > 0 && state.lift > 0;
      var eff = Math.min(Math.floor(state.lines), Math.ceil(LINE_COUNT / 2));
      var liftY = active ? Math.min(1.2 + state.lift * 0.32, 8.2) : 0;

      var liftedCount = 0;
      var p = 0;
      for (var i = 0; i < LINE_COUNT; i++) {
        var mesh = lineMeshes[i];
        var lifted = active && (i < eff || i >= LINE_COUNT - eff);
        mesh.material = lifted ? amberMat : greenMat;
        mesh.position.y = lifted ? 0.42 + liftY : 0.14;
        if (lifted) {
          liftedCount++;
          var z = mesh.userData.z;
          for (var e = 0; e < 2; e++) {
            var x = e === 0 ? -LINE_HALF_X : LINE_HALF_X;
            connPos[p++] = x; connPos[p++] = 0.1; connPos[p++] = z;
            connPos[p++] = x; connPos[p++] = 0.42 + liftY; connPos[p++] = z;
          }
        }
      }
      connGeo.setDrawRange(0, liftedCount * 4);
      connGeo.attributes.position.needsUpdate = true;

      var bandW = eff > 0 ? Math.min(eff * PITCH, BOARD.d / 2) : 0;
      var bandOpacity = active ? 0.15 : 0.06;
      [bandTop, bandBottom].forEach(function (band, idx) {
        if (!band) return;
        band.visible = bandW > 0;
        if (bandW <= 0) return;
        band.scale.y = bandW;
        band.position.z = (idx === 0 ? 1 : -1) * (BOARD.d / 2 - bandW / 2);
        band.material.opacity = bandOpacity;
      });
    }

    function init(TH) {
      THREE = TH;
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.setClearColor(0x000000, 0);
      container.appendChild(renderer.domElement);

      scene = new THREE.Scene();
      camera = new THREE.PerspectiveCamera(38, 1, 0.1, 200);
      target = new THREE.Vector3(0, 1.4, 0);

      scene.add(new THREE.HemisphereLight(0xdfe8f0, 0x14161a, 1.05));
      var key = new THREE.DirectionalLight(0xffffff, 2.1);
      key.position.set(14, 24, 12);
      scene.add(key);
      var fill = new THREE.DirectionalLight(0x6ea8ff, 0.55);
      fill.position.set(-16, 9, -14);
      scene.add(fill);

      var boardGeo = new THREE.BoxGeometry(BOARD.w, BOARD.h, BOARD.d);
      var boardMat = new THREE.MeshStandardMaterial({ color: 0x24282d, roughness: 0.88, metalness: 0.05 });
      var board = new THREE.Mesh(boardGeo, boardMat);
      board.position.y = -BOARD.h / 2;
      scene.add(board);

      var edges = new THREE.LineSegments(
        new THREE.EdgesGeometry(boardGeo),
        new THREE.LineBasicMaterial({ color: 0x3d444c, transparent: true, opacity: 0.9 })
      );
      edges.position.y = -BOARD.h / 2;
      scene.add(edges);

      var bandGeo = new THREE.PlaneGeometry(BOARD.w - 1, 1);
      bandGeo.rotateX(-Math.PI / 2);
      var bandMat = new THREE.MeshBasicMaterial({ color: 0xe0a83c, transparent: true, opacity: 0.15, depthWrite: false });
      bandTop = new THREE.Mesh(bandGeo, bandMat);
      bandTop.position.y = 0.012;
      bandBottom = new THREE.Mesh(bandGeo, bandMat.clone());
      bandBottom.position.y = 0.012;
      scene.add(bandTop, bandBottom);

      greenMat = new THREE.MeshStandardMaterial({
        color: 0x2f9e5b, roughness: 0.5, metalness: 0.05, emissive: 0x0e3a20, emissiveIntensity: 0.65
      });
      amberMat = new THREE.MeshStandardMaterial({
        color: 0xe0a83c, roughness: 0.42, metalness: 0.05, emissive: 0x4b3108, emissiveIntensity: 0.7
      });

      var lineGeo = new THREE.BoxGeometry(LINE_HALF_X * 2, 0.2, 0.36);
      for (var i = 0; i < LINE_COUNT; i++) {
        var z = (i - (LINE_COUNT - 1) / 2) * PITCH;
        var mesh = new THREE.Mesh(lineGeo, greenMat);
        mesh.position.set(0, 0.14, z);
        mesh.userData.z = z;
        scene.add(mesh);
        lineMeshes.push(mesh);
      }

      connGeo = new THREE.BufferGeometry();
      connPos = new Float32Array(LINE_COUNT * 4 * 3);
      connGeo.setAttribute('position', new THREE.BufferAttribute(connPos, 3));
      connectors = new THREE.LineSegments(
        connGeo,
        new THREE.LineBasicMaterial({ color: 0xb78a3c, transparent: true, opacity: 0.9 })
      );
      scene.add(connectors);

      var dom = renderer.domElement;
      var dragging = false;
      var lastX = 0;
      var lastY = 0;

      dom.addEventListener('pointerdown', function (e) {
        dragging = true;
        lastX = e.clientX;
        lastY = e.clientY;
        try { dom.setPointerCapture(e.pointerId); } catch (_) {}
      });
      dom.addEventListener('pointermove', function (e) {
        if (!dragging) return;
        var dx = e.clientX - lastX;
        var dy = e.clientY - lastY;
        lastX = e.clientX;
        lastY = e.clientY;
        view.theta -= dx * 0.006;
        view.phi = Math.min(1.36, Math.max(0.26, view.phi - dy * 0.006));
        applyCamera();
        render();
      });
      function endDrag(e) {
        dragging = false;
        try { dom.releasePointerCapture(e.pointerId); } catch (_) {}
      }
      dom.addEventListener('pointerup', endDrag);
      dom.addEventListener('pointercancel', endDrag);
      dom.addEventListener('wheel', function (e) {
        e.preventDefault();
        view.radius = Math.min(72, Math.max(26, view.radius * (1 + e.deltaY * 0.0009)));
        applyCamera();
        render();
      }, { passive: false });

      resizeObserver = new ResizeObserver(resize);
      resizeObserver.observe(container);
      resize();
      apply(state);
      applyCamera();
      render();
    }

    var ready = loadThree()
      .then(function (TH) {
        if (disposed) return;
        init(TH);
      })
      .catch(function (err) {
        throw err;
      });

    return {
      ready: ready,
      update: function (next) {
        apply(next);
        render();
      },
      dispose: function () {
        disposed = true;
        if (resizeObserver) resizeObserver.disconnect();
        if (renderer) {
          if (renderer.domElement.parentNode) renderer.domElement.parentNode.removeChild(renderer.domElement);
          renderer.dispose();
        }
      }
    };
  };
})();
