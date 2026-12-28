"""Run with blender -b -P make_plate.py. No 3MF add-on required."""
import math
import sys
from collections import Counter
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile

import bpy
from mathutils import Vector
from mathutils.geometry import delaunay_2d_cdt

sys.path.insert(0, str(Path(__file__).resolve().parent))
from plate import SPEC_PATH, boundaries, load_spec


def inside(point, polygon):
    x, y = point
    odd = False
    for (ax, ay), (bx, by) in zip(polygon, polygon[1:] + polygon[:1]):
        if (ay > y) != (by > y) and x < ax + (y - ay) * (bx - ax) / (by - ay):
            odd = not odd
    return odd


def signed_area(points):
    return sum(x*v - y*u for (x, y), (u, v) in zip(points, points[1:] + points[:1])) / 2


def solid(spec):
    # Constrain every cut edge. No coplanar booleans or separate overlapping shells.
    outer, *cuts = boundaries(spec)
    points, constraints = [], []
    for loop in [outer, *cuts]:
        start = len(points)
        points.extend(Vector(p) for p in loop)
        constraints.extend((start + i, start + (i + 1) % len(loop)) for i in range(len(loop)))
    vertices, _, faces, *_ = delaunay_2d_cdt(points, constraints, [], 0, 1e-6)
    n = len(vertices)
    top, rim = [], set()
    area = 0
    for a, b, c in faces:
        tri = [vertices[a], vertices[b], vertices[c]]
        center = (tri[0] + tri[1] + tri[2]) / 3
        if any(inside(center, cut) for cut in cuts):
            continue
        signed = signed_area(tri)
        area += abs(signed)
        if signed < 0:
            b, c = c, b
        top.append((a, b, c))
        for i, j in ((a, b), (b, c), (c, a)):
            if (j, i) in rim:
                rim.remove((j, i))
            else:
                rim.add((i, j))

    expected = signed_area(outer) - sum(signed_area(p) for p in cuts)
    if not math.isclose(area, expected, abs_tol=0.005) or len(rim) != len(constraints):
        raise ValueError("平面三角化与 CAD 孔边或面积不一致")
    xyz = [(x, y, z) for z in (0, spec["plate"]["thickness"]) for x, y in vertices]
    triangles = [(c, b, a) for a, b, c in top]
    triangles.extend((a+n, b+n, c+n) for a, b, c in top)
    for a, b in sorted(rim):
        triangles.extend([(a, b, b+n), (a, b+n, a+n)])
    edges = Counter((i, j) for t in triangles for i, j in zip(t, t[1:] + t[:1]))
    if any(count != 1 or edges[j, i] != 1 for (i, j), count in edges.items()):
        raise ValueError("网格未闭合或面方向不一致")
    if len(xyz) - len(edges)//2 + len(triangles) != 2 - 2*len(cuts):
        raise ValueError("贯穿孔数量错误")
    return xyz, triangles


def write_3mf(mesh, path):
    model = ET.Element("model", unit="millimeter",
                       xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02")
    obj = ET.SubElement(ET.SubElement(model, "resources"), "object", id="1", type="model")
    body = ET.SubElement(obj, "mesh")
    vertices = ET.SubElement(body, "vertices")
    for v in mesh.vertices:
        ET.SubElement(vertices, "vertex", **{k: f"{t:.6f}" for k, t in zip("xyz", v.co)})
    triangles = ET.SubElement(body, "triangles")
    for f in mesh.polygons:
        a, b, c = f.vertices
        ET.SubElement(triangles, "triangle", v1=str(a), v2=str(b), v3=str(c))
    ET.SubElement(ET.SubElement(model, "build"), "item", objectid="1")
    with ZipFile(path, "w", ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", """<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
<Default Extension="json" ContentType="application/json"/>
</Types>""")
        archive.writestr("_rels/.rels", """<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>""")
        archive.writestr("3D/3dmodel.model", ET.tostring(model, encoding="utf-8", xml_declaration=True))
        archive.write(SPEC_PATH, "Metadata/plate_spec.json")


def main():
    spec = load_spec()
    xyz, faces = solid(spec)
    scene = bpy.context.scene
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 0.001  # one coordinate unit = 1 mm
    mesh = bpy.data.meshes.new("XY calibration plate")
    mesh.from_pydata(xyz, [], faces)
    if mesh.validate() or any(face.area <= 0 for face in mesh.polygons):
        raise ValueError("Blender 网格检查失败")
    mesh.update()
    scene.collection.objects.link(bpy.data.objects.new(mesh.name, mesh))
    path = SPEC_PATH.with_name("plate.3mf")
    write_3mf(mesh, path)
    print(f"已导出 {path}，配套坐标表 {SPEC_PATH}")


if __name__ == "__main__":
    main()
