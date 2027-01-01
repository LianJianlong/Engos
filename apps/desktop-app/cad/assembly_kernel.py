"""Original Engos local FreeCAD shared-ground fixed-frame adapter.
Explicit independent zero-turn boxes, one grounded anchor, no loop or duplicated mover.
The native solve status is never the sole proof of constraint consistency.
"""
import json, math, sys, pathlib
req_path,out_path,module_dir=map(pathlib.Path,sys.argv[1:]);sys.path.insert(0,str(module_dir))
req=json.loads(req_path.read_text(encoding="utf-8"));root=pathlib.Path(req["assembly_dir"]);ext=pathlib.Path(req["ext_dir"])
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
prior=req.get('prior',[]);require(isinstance(prior,list) and len(prior)<=15,'fixed star capacity 16 relations')
rows=[req['grounded']]+[r['moving'] for r in prior]+[req['moving']];ids=[r['id'] for r in rows]
require(len(set(ids))==len(ids),'duplicate moving endpoint or grounded loop');require(len(set(r['id'] for r in prior))==len(prior),'duplicate prior relation ID')
D=A.newDocument("EngosLocalFixedStar");asm=D.addObject("Assembly::AssemblyObject","Asm");group=asm.newObject("Assembly::JointGroup","Constraints")
parts=[]
for i,row in enumerate(rows):
    dims=vec(row["dims"]);require(min(dims)>0,"invalid material box dimensions")
    p=asm.newObject("Part::Box","Participant"+str(i));p.Length=dims.x;p.Width=dims.y;p.Height=dims.z;p.Placement=A.Placement(vec(row["world"]),A.Rotation());parts.append(p)
D.recompute();a=parts[0];before=a.Placement;moving_before=[tuple(p.Placement.Base)for p in parts[1:]]
g=group.newObject("App::FeaturePython","Ground");JointObject.GroundedJoint(g,a)
# Actual ephemeral topology identifies participants only; detached local JCS
# coordinates and Engos stable instance IDs are the authoritative frames.
def ref(p):
    require(p.Shape.isValid() and len(p.Shape.Solids)==1 and len(p.Shape.Faces)==6 and len(p.Shape.Vertexes)==8,"invalid actual box topology")
    local=p.Placement.inverse();origin=[i for i,v in enumerate(p.Shape.Vertexes,1) if local.multVec(v.Point).Length<1e-7];faces=[i for i,f in enumerate(p.Shape.Faces,1) if all(abs(local.multVec(v.Point).x)<1e-7 for v in f.Vertexes)]
    require(len(origin)==1 and len(faces)==1,"actual source origin/negative-X face could not be resolved uniquely")
    return [asm,[p.Name+".Face"+str(faces[0]),p.Name+".Vertex"+str(origin[0])]]
offsets=[r['offset'] for r in prior]+[req['offset']]
for i,(b,offset) in enumerate(zip(parts[1:],offsets)):
    joint=group.newObject("App::FeaturePython","Fixed"+str(i));JointObject.Joint(joint,0)
    joint.Reference1=ref(a);joint.Reference2=ref(b);joint.Detach1=True;joint.Detach2=True
    joint.Placement1=A.Placement(vec(offset),A.Rotation());joint.Placement2=A.Placement(V(),A.Rotation())
status=asm.solve(True)
require(status==0 and a.Placement.isSame(before,1e-7),"actual FreeCAD Assembly solve failed or moved ground")
require(all(p.Placement.Rotation.isSame(A.Rotation(),1e-8)for p in parts),"orientation outside zero-turn scope")
for b,offset in zip(parts[1:],offsets):
    require((b.Placement.Base-(a.Placement.Base+vec(offset))).Length<1e-6,"actual solver placement violates explicit anchor frame")
verified=[{'id':r['id'],'moving_id':r['moving']['id'],'moving_before':moving_before[i],'moving_world':tuple(parts[i+1].Placement.Base),'moving_volume_mm3':parts[i+1].Shape.Volume} for i,r in enumerate(prior)]
b=parts[-1];result={k:req[k]for k in ("schema","operation","units","request_id","source_uuid","source_sha256","source_revision")}
result.update({"backend_version":".".join(A.Version()[:3]),"solver_status":status,"grounded_id":req["grounded"]["id"],"moving_id":req["moving"]["id"],"moving_before":moving_before[-1],"grounded_world":tuple(a.Placement.Base),"moving_world":tuple(b.Placement.Base),"grounded_volume_mm3":a.Shape.Volume,"moving_volume_mm3":b.Shape.Volume,"verified_prior":verified,"fixed_relation_count":len(offsets)})
out_path.write_text(json.dumps(result,allow_nan=False),encoding="utf-8");A.closeDocument(D.Name)
