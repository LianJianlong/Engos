"""Engos optional geometry worker. All geometry passed to the desktop uses mm."""
import json
import hashlib
import os
from pathlib import Path
import sys
import tempfile

from OCP.gp import gp_Pnt, gp_Vec, gp_Ax2, gp_Dir
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakePolygon, BRepBuilderAPI_MakeFace
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRep import BRep_Tool, BRep_Builder
from OCP.BRepTools import BRepTools
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS, TopoDS_Shape
from OCP.TopExp import TopExp_Explorer
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID, TopAbs_REVERSED
from OCP.STEPControl import STEPControl_Reader, STEPControl_Writer, STEPControl_AsIs
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static


def walk(shape, kind):
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield it.Current()
        it.Next()


def prism(rings, xyz, height):
    x, y, z = xyz
    result = None
    for ring in rings:
        wire = BRepBuilderAPI_MakePolygon()
        for u, v in (ring[:-1] if ring[0] == ring[-1] else ring):
            wire.Add(gp_Pnt(x + u, y + v, z))
        wire.Close()
        face = BRepBuilderAPI_MakeFace(wire.Wire()).Face()
        solid = BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, height)).Shape()
        result = solid if result is None else BRepAlgoAPI_Cut(result, solid).Shape()
    return result


def solids(item):
    x, y, z = item["origin"]
    l, w, h = item["size"]
    if item.get("mesh"):
        raise ValueError("Reference mesh cannot be converted to a parametric solid")
    if item.get("kernel_brep"):
        ev = item["kernel_brep"]
        brep = ev["brep"].encode("utf-8")
        if hashlib.sha256(brep).hexdigest() != ev["brep_sha256"]:
            raise ValueError("FreeCAD BRep hash mismatch")
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "shape.brep"
            path.write_bytes(brep)
            shape = TopoDS_Shape()
            if not BRepTools.Read_s(shape, str(path), BRep_Builder()):
                raise ValueError("FreeCAD BRep readback failed")
        if not BRepCheck_Analyzer(shape).IsValid() or len(list(walk(shape, TopAbs_SOLID))) != 1:
            raise ValueError("FreeCAD BRep readback invalid")
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(shape, props)
        if abs(props.Mass()-ev["volume_mm3"]) > max(1e-6, ev["volume_mm3"]*1e-8):
            raise ValueError("FreeCAD BRep material volume mismatch")
        yield shape
        return
    if item.get("layers"):
        for lo, hi, polygons in item["layers"]:
            for rings in polygons:
                yield prism(rings, (x, y, z + lo), hi - lo)
        return
    if item.get("pipe"):
        diameter, thickness, length = item["pipe"]
        r = diameter / 2
        axis = gp_Ax2(gp_Pnt(x, y + r, z + r), gp_Dir(1, 0, 0))
        shape = BRepPrimAPI_MakeCylinder(axis, r, length).Shape()
        if 0 < thickness < r:
            shape = BRepAlgoAPI_Cut(shape, BRepPrimAPI_MakeCylinder(axis, r-thickness, length).Shape()).Shape()
    else:
        shape = BRepPrimAPI_MakeBox(gp_Pnt(x, y, z), l, w, h).Shape()
        for opening in item.get("openings", []):
            origin = [float(v) for v in opening["origin"]]
            dims = [float(v) for v in opening["dims"]]
            axis = opening["through_axis"]
            if axis not in (1, 2):
                raise ValueError("Unsupported native opening orientation")
            # Extend the actual through-axis only to avoid coincident Boolean faces.
            origin[axis] -= 1
            dims[axis] += 2
            tool = BRepPrimAPI_MakeBox(gp_Pnt(x+origin[0], y+origin[1], z+origin[2]), *dims).Shape()
            cut = BRepAlgoAPI_Cut(shape, tool)
            cut.Build()
            if not cut.IsDone():
                raise ValueError("Native through opening cut failed")
            shape = cut.Shape()
    yield shape


def triangulate(shape):
    if not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError("Invalid BRep")
    BRepMesh_IncrementalMesh(shape, 0.25, False, 0.25, False).Perform()
    points, faces = [], []
    for raw in walk(shape, TopAbs_FACE):
        face = (TopoDS.Face_s(raw) if hasattr(TopoDS, "Face_s") else TopoDS.Face(raw))
        loc = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face, loc)
        if mesh is None:
            raise ValueError("Face tessellation failed")
        start = len(points)-1
        for i in range(1, mesh.NbNodes()+1):
            points.append(mesh.Node(i).Transformed(loc.Transformation()).Coord())
        for i in range(1, mesh.NbTriangles()+1):
            tri = [start + k for k in mesh.Triangle(i).Get()]
            if face.Orientation() == TopAbs_REVERSED:
                tri.reverse()
            faces.append(tri)
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return dict(points=points, faces=faces, volume=abs(props.Mass())/1e9)


def read_step(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.TransferRoots():
        raise ValueError("STEP read failed")
    return [dict(name=f"STEP {i}", **triangulate(s))
            for i, s in enumerate(walk(reader.OneShape(), TopAbs_SOLID), 1)]


def volume_m3(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return abs(props.Mass())/1e9


def write_step(path, items):
    writer = STEPControl_Writer()
    if not Interface_Static.SetCVal_s("write.step.schema", "AP242DIS"):
        raise ValueError("Installed CAD adapter cannot select AP242")
    expected = 0.0
    solid_count = 0
    for item in items:
        item_expected = float(item["expected_geometry_volume_m3"])
        actual = 0.0
        for shape in solids(item):
            actual += volume_m3(shape)
            solid_count += sum(1 for _ in walk(shape, TopAbs_SOLID))
            if not BRepCheck_Analyzer(shape).IsValid() or writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone:
                raise ValueError("STEP transfer failed: " + item["name"])
        if abs(actual-item_expected) > max(1e-8, abs(item_expected)*1e-6):
            raise ValueError("STEP solid source volume mismatch: " + item["name"])
        expected += item_expected
    if not solid_count or writer.Write(str(path)) != IFSelect_RetDone:
        raise ValueError("STEP write failed")
    with open(path, "r", encoding="ascii", errors="replace") as exported:
        if "AP242" not in exported.read(16384):
            raise ValueError("STEP writer did not emit AP242 schema")
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.TransferRoots():
        raise ValueError("STEP written file cannot be reopened")
    reopened = list(walk(reader.OneShape(), TopAbs_SOLID))
    actual = sum(volume_m3(s) for s in reopened)
    if len(reopened) != solid_count or abs(actual-expected)>max(1e-8, abs(expected)*1e-6):
        raise ValueError("STEP reopened solid count/volume mismatch")


def read_ifc(path):
    import ifcopenshell as ifc
    import ifcopenshell.geom as geom
    import ifcopenshell.util.element as element
    f = ifc.open(str(path))
    settings = geom.settings()
    settings.set("use-world-coords", True)
    items = []
    for product in f.by_type("IfcElement"):
        if not product.Representation or product.is_a("IfcOpeningElement"):
            continue
        shape = geom.create_shape(settings, product)
        vertices, faces = shape.geometry.verts, shape.geometry.faces
        if not faces:
            continue
        props = element.get_psets(product).get("Engos", {})
        items.append(dict(name=product.Name or product.is_a(),
                          points=[[v*1000 for v in vertices[i:i+3]] for i in range(0,len(vertices),3)],
                          faces=[faces[i:i+3] for i in range(0,len(faces),3)],
                          pbs=str(props.get("PBS","")), cbs=str(props.get("CBS",""))))
    return items


def read_dxf(path):
    import ezdxf
    from ezdxf import units
    from ezdxf.path import make_path
    doc = ezdxf.readfile(path)
    if any(layer.dxf.name.startswith("ENGOS_R10_") for layer in doc.layers):
        raise ValueError("Engos horizontal section linework is not a solid import; use original confirmed geometry")
    factor = units.conversion_factor(doc.units or units.MM,units.MM)
    items = []
    groups = {}
    for ent in doc.modelspace().query("LWPOLYLINE POLYLINE CIRCLE ELLIPSE SPLINE"):
        curve = make_path(ent)
        if not curve.is_closed:
            continue
        pts = [p*factor for p in curve.flattening(0.25/factor)]
        if any(abs(p.z-pts[0].z)>1e-5 for p in pts):
            raise ValueError("Only horizontal DXF profiles are supported")
        layer=ent.dxf.layer
        ring=[[p.x,p.y] for p in pts]
        group,_,kind=layer.rpartition("_")
        if group.startswith("ENGOS_") and kind in ("HOLE","OUTER"):
            row=groups.setdefault(group,dict(name=group,holes=[],z=pts[0].z))
            if kind=="HOLE":
                row["holes"].append(ring)
            elif "ring" in row:
                raise ValueError("Duplicate DXF contour group")
            else:
                row["ring"]=ring
        else:
            items.append(dict(name=layer,ring=ring,z=pts[0].z))
    for row in groups.values():
        if "ring" not in row:
            raise ValueError("Missing DXF outer contour")
        items.append(row)
    return items


def run(mode, path, items):
    if mode.startswith("read"):
        result = {"read_step":read_step,"read_ifc":read_ifc,"read_dxf":read_dxf}[mode](path)
        if not result or len(result)>1000 or sum(len(i.get("faces",[])) for i in result)>150000:
            raise ValueError("Expected 1-1000 objects and at most 150000 triangles")
        return result
    if mode=="write_dxf":
        raise ValueError("Legacy DXF envelope export disabled; use validated native horizontal section export")
    if not items:
        raise ValueError("Empty project")
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        target = Path(tmp)/path.name
        {"write_step":write_step}[mode](target,items)
        # Only publish a complete file and never replace an existing target.
        os.link(target,path)
    return []


if __name__ == "__main__":
    result = run(sys.argv[1],Path(sys.argv[2]),json.load(sys.stdin.buffer))
    print("ENGOS_JSON="+json.dumps(result,allow_nan=False))
