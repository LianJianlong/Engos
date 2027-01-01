"""Engos original local fixed-frame adapter for actual FreeCAD Assembly.
Only verified rectangular material participants, no project macros or external documents.
"""
import json, math, sys, pathlib
req_path,out_path,module_dir=map(pathlib.Path,sys.argv[1:])
sys.path.insert(0,str(module_dir))
req=json.loads(req_path.read_text(encoding="utf-8"))
root=pathlib.Path(req["assembly_dir"])
ext=pathlib.Path(req["ext_dir"])
if not root.is_dir() or not ext.is_dir():raise ValueError("FreeCAD Assembly/Ext module directories not installed")
sys.path.insert(0,str(ext));sys.path.insert(0,str(root))
import FreeCAD as A, Part, AssemblyApp, JointObject
V=A.Vector
def require(ok,msg):
    if not ok:raise ValueError(msg)
def vec(raw):
    require(len(raw)==3 and all(math.isfinite(float(x)) and abs(float(x))<=1e7 for x in raw),"invalid coordinate")
    return V(*map(float,raw))
require(req["schema"]==1 and req["operation"]=="assembly_fixed_frame" and req["units"]=="mm","unsupported request")
D=A.newDocument("EngosLocalFixedJoint");asm=D.addObject("Assembly::AssemblyObject","Asm");group=asm.newObject("Assembly::JointGroup","Constraints")
parts=[]
for key,name in (("grounded","Grounded"),("moving","Moving")):
    row=req[key];dims=vec(row["dims"]);require(min(dims)>0,"invalid material box dimensions")
    p=asm.newObject("Part::Box",name);p.Length=dims.x;p.Width=dims.y;p.Height=dims.z;p.Placement=A.Placement(vec(row["world"]),A.Rotation());parts.append(p)
a,b=parts;D.recompute();before=a.Placement;moving_before=tuple(b.Placement.Base)
g=group.newObject("App::FeaturePython","Ground");JointObject.GroundedJoint(g,a)
joint=group.newObject("App::FeaturePython","Fixed");JointObject.Joint(joint,0)
# Resolve a current actual nondegenerate face/vertex only to identify each
# ephemeral part to the installed API. Detached explicit local JCS positions
# are the authoritative frame, never the temporary topology labels.
def ref(p):
    require(p.Shape.isValid() and len(p.Shape.Solids)==1 and len(p.Shape.Faces)==6 and len(p.Shape.Vertexes)==8,"invalid actual box topology")
    local=p.Placement.inverse()
    origin=[i for i,v in enumerate(p.Shape.Vertexes,1) if local.multVec(v.Point).Length<1e-7]
    faces=[i for i,f in enumerate(p.Shape.Faces,1) if all(abs(local.multVec(v.Point).x)<1e-7 for v in f.Vertexes)]
    require(len(origin)==1 and len(faces)==1,"actual source origin/negative-X face could not be resolved uniquely")
    return [asm,[p.Name+".Face"+str(faces[0]),p.Name+".Vertex"+str(origin[0])]]
joint.Reference1=ref(a);joint.Reference2=ref(b);joint.Detach1=True;joint.Detach2=True
joint.Placement1=A.Placement(vec(req["offset"]),A.Rotation());joint.Placement2=A.Placement(V(),A.Rotation())
status=asm.solve(True)
require(status==0 and a.Placement.isSame(before,1e-7),"actual FreeCAD Assembly solve failed or moved ground")
require(a.Placement.Rotation.isSame(A.Rotation(),1e-8) and b.Placement.Rotation.isSame(A.Rotation(),1e-8),"orientation outside zero-turn scope")
expected=a.Placement.Base+vec(req["offset"])
require((b.Placement.Base-expected).Length<1e-6,"actual solver placement does not match explicit anchor frames")
result={k:req[k]for k in ("schema","operation","units","request_id","source_uuid","source_sha256","source_revision")}
result.update({"backend_version":".".join(A.Version()[:3]),"solver_status":status,"grounded_id":req["grounded"]["id"],"moving_id":req["moving"]["id"],"moving_before":moving_before,"grounded_world":tuple(a.Placement.Base),"moving_world":tuple(b.Placement.Base),"grounded_volume_mm3":a.Shape.Volume,"moving_volume_mm3":b.Shape.Volume})
out_path.write_text(json.dumps(result,allow_nan=False),encoding="utf-8");A.closeDocument(D.Name)
