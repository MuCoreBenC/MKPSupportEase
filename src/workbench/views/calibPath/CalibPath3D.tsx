/**
 * 校准路径的 3D 视图（three + OrbitControls）。
 *
 * · 只在切到 3D 视图时挂载；卸载时 dispose 几何 / 材质 / 控制器并释放 WebGL 上下文。
 * · 网格来自 3MF 解析结果（归零坐标：x∈[0,W]、y∈[0,H]、z∈[0,zMax]），
 *   映射到 Three 坐标：X=x−W/2，Y=z·zScale（高度放大），Z=−(y−H/2)。
 * · 相机只在 OrbitControls 的 `change` 事件里重绘（不跑 rAF 空转）；
 *   ResizeObserver 处理容器尺寸变化；颜色读页面 CSS 变量（跟随浅/深主题）。
 */
import { useEffect, useRef } from 'react'
import * as THREE from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import type { PlateModel } from './mesh3mf'
import type { Step, WalkKind } from './strokes'
import p from '../CalibPathPage.module.css'

export interface WalkRun {
  kind: WalkKind
  steps: Step[]
}

export interface CalibPath3DProps {
  plate: PlateModel
  runs: WalkRun[]
  zScale: number
  /** 递增一次 → 复位视角 */
  resetKey: number
  playHead: { x: number; y: number; z?: number } | null
  themeDark: boolean
}

interface SceneState {
  renderer: THREE.WebGLRenderer
  scene: THREE.Scene
  camera: THREE.PerspectiveCamera
  controls: OrbitControls
  root: THREE.Group
  playDot: THREE.Mesh
}

function readCss(host: HTMLElement | null, name: string): string {
  if (!host) return '#888888'
  const v = getComputedStyle(host).getPropertyValue(name).trim()
  return v || '#888888'
}

function disposeObject(o: THREE.Object3D): void {
  o.traverse((c) => {
    const m = c as THREE.Mesh
    m.geometry?.dispose()
    const mat = (m as unknown as { material?: THREE.Material | THREE.Material[] }).material
    if (Array.isArray(mat)) for (const x of mat) x.dispose()
    else mat?.dispose()
  })
}

function clearGroup(group: THREE.Group): void {
  while (group.children.length) {
    const o = group.children.pop()
    if (o) disposeObject(o)
  }
}

export default function CalibPath3D({
  plate,
  runs,
  zScale,
  resetKey,
  playHead,
  themeDark,
}: CalibPath3DProps) {
  const hostRef = useRef<HTMLDivElement | null>(null)
  const stRef = useRef<SceneState | null>(null)

  /* 初始化渲染器 / 相机 / 控制器（只一次） */
  useEffect(() => {
    const host = hostRef.current
    if (!host) return
    const renderer = new THREE.WebGLRenderer({ antialias: true })
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2))
    renderer.setSize(Math.max(1, host.clientWidth), Math.max(1, host.clientHeight))
    renderer.domElement.className = p.canvas3dEl
    host.appendChild(renderer.domElement)

    const scene = new THREE.Scene()
    scene.add(new THREE.AmbientLight(0xffffff, 0.95))
    const key = new THREE.DirectionalLight(0xffffff, 1.2)
    key.position.set(60, 100, 40)
    scene.add(key)
    const fill = new THREE.DirectionalLight(0xaac4ee, 0.45)
    fill.position.set(-60, 30, -50)
    scene.add(fill)

    const camera = new THREE.PerspectiveCamera(
      40,
      Math.max(1, host.clientWidth) / Math.max(1, host.clientHeight),
      0.1,
      4000,
    )
    const controls = new OrbitControls(camera, renderer.domElement)
    controls.enableDamping = false
    controls.screenSpacePanning = true
    controls.mouseButtons = {
      LEFT: THREE.MOUSE.ROTATE,
      MIDDLE: THREE.MOUSE.DOLLY,
      RIGHT: THREE.MOUSE.PAN,
    }
    controls.touches = { ONE: THREE.TOUCH.ROTATE, TWO: THREE.TOUCH.DOLLY_PAN }

    const root = new THREE.Group()
    scene.add(root)

    const playDot = new THREE.Mesh(
      new THREE.SphereGeometry(1, 14, 14),
      new THREE.MeshBasicMaterial({ color: 0xffffff }),
    )
    playDot.visible = false
    scene.add(playDot)

    const render = (): void => renderer.render(scene, camera)
    controls.addEventListener('change', render)

    const ro = new ResizeObserver(() => {
      const w = host.clientWidth
      const h = host.clientHeight
      if (w < 2 || h < 2) return
      renderer.setSize(w, h)
      camera.aspect = w / h
      camera.updateProjectionMatrix()
      render()
    })
    ro.observe(host)

    stRef.current = { renderer, scene, camera, controls, root, playDot }
    render()

    return () => {
      ro.disconnect()
      controls.removeEventListener('change', render)
      controls.dispose()
      clearGroup(root)
      disposeObject(playDot)
      scene.remove(playDot)
      renderer.dispose()
      renderer.forceContextLoss()
      if (renderer.domElement.parentElement === host) host.removeChild(renderer.domElement)
      stRef.current = null
    }
  }, [])

  /* 网格 + 路径 + 主题颜色（plate / runs / zScale / themeDark 变化时重建） */
  useEffect(() => {
    const st = stRef.current
    if (!st) return
    const { scene, camera, controls, root, renderer } = st
    scene.background = new THREE.Color(readCss(hostRef.current, '--cp-3d-bg'))
    clearGroup(root)

    /* 模型：位置映射（与旧独立编辑器同一套坐标系），显示层焊接共享顶点以平滑法线 */
    const src = plate.positions
    const srcIdx = plate.indices
    const vid = new Map<string, number>()
    const pos: number[] = []
    const idx = new Uint32Array(srcIdx.length)
    for (let k = 0; k < srcIdx.length; k++) {
      const o = srcIdx[k] * 3
      const key = `${Math.round(src[o] * 10000)}_${Math.round(src[o + 1] * 10000)}_${Math.round(src[o + 2] * 10000)}`
      let v = vid.get(key)
      if (v === undefined) {
        v = pos.length / 3
        vid.set(key, v)
        pos.push(src[o] - plate.W / 2, src[o + 2] * zScale, -(src[o + 1] - plate.H / 2))
      }
      idx[k] = v
    }
    const geo = new THREE.BufferGeometry()
    geo.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
    geo.setIndex(new THREE.BufferAttribute(idx, 1))
    geo.computeVertexNormals()
    const boardMat = new THREE.MeshStandardMaterial({
      color: new THREE.Color(readCss(hostRef.current, '--cp-3d-board')),
      roughness: 0.82,
      metalness: 0.04,
      side: THREE.DoubleSide,
    })
    root.add(new THREE.Mesh(geo, boardMat))

    const to3 = (x: number, y: number, z = 0): THREE.Vector3 =>
      new THREE.Vector3(x - plate.W / 2, z * zScale, -(y - plate.H / 2))

    const addSeg = (
      a: THREE.Vector3,
      b: THREE.Vector3,
      colorHex: string,
      radius: number,
      opacity: number,
    ): void => {
      const lineGeo = new THREE.BufferGeometry().setFromPoints([a, b])
      const lineMat = new THREE.LineBasicMaterial({
        color: new THREE.Color(colorHex),
        transparent: opacity < 1,
        opacity,
      })
      root.add(new THREE.Line(lineGeo, lineMat))
      const len = a.distanceTo(b)
      const curve = new THREE.LineCurve3(a, b)
      const tube = new THREE.TubeGeometry(curve, Math.max(2, Math.round(len * 0.9)), radius, 4, false)
      const tubeMat = new THREE.MeshBasicMaterial({
        color: new THREE.Color(colorHex),
        transparent: opacity < 1,
        opacity,
      })
      root.add(new THREE.Mesh(tube, tubeMat))
    }

    const cEase = readCss(hostRef.current, '--cp-ease')
    const cLegacy = readCss(hostRef.current, '--cp-legacy')
    const cTravel = readCss(hostRef.current, '--cp-3d-travel')
    const cDown = readCss(hostRef.current, '--cp-3d-down')
    for (const run of runs) {
      const col = run.kind === 'legacy' ? cLegacy : cEase
      for (const s of run.steps) {
        if (!s.from) continue
        const a = to3(s.from.x, s.from.y, s.from.z || 0)
        const b = to3(s.x, s.y, s.z || 0)
        if (s.k === 'travel') addSeg(a, b, cTravel, 0.045, 0.4)
        else if (s.k === 'glue' || s.k === 'slant') addSeg(a, b, col, run.kind === 'legacy' ? 0.1 : 0.085, 0.95)
        else if (s.k === 'down') addSeg(a, b, cDown, 0.06, 0.85)
      }
    }

    controls.update()
    renderer.render(scene, camera)
  }, [plate, runs, zScale, themeDark])

  /* 复位视角（换盘 / 点复位 / 换 z 放大时） */
  useEffect(() => {
    const st = stRef.current
    if (!st) return
    const { camera, controls, renderer, scene } = st
    const maxDim = Math.max(plate.W, plate.H, 10)
    const dist = maxDim * 1.55
    controls.target.set(0, 0, 0)
    camera.position.set(dist * 0.6, dist * 0.66, dist * 0.56)
    camera.lookAt(0, 0, 0)
    controls.update()
    renderer.render(scene, camera)
  }, [plate, resetKey])

  /* 播放头 */
  useEffect(() => {
    const st = stRef.current
    if (!st) return
    const { playDot, renderer, scene, camera } = st
    if (!playHead) {
      playDot.visible = false
    } else {
      const r = Math.max(0.5, Math.min(plate.W, plate.H) * 0.012)
      playDot.scale.setScalar(r)
      playDot.position.set(
        playHead.x - plate.W / 2,
        (playHead.z || 0) * zScale,
        -(playHead.y - plate.H / 2),
      )
      playDot.visible = true
    }
    renderer.render(scene, camera)
  }, [playHead, plate, zScale])

  return <div ref={hostRef} className={p.canvas3dHost} />
}
