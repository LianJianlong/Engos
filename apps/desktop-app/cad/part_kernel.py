"""Original Engos local FreeCAD Part worker using actual closed material rings.
No external project/macro input, only validated data.
"""
import json, math, sys, pathlib, hashlib
if len(sys.argv)!=4:raise SystemExit('usage: worker INPUT OUTPUT FREECAD_MODULE_DIR')
req_path,out_path,module_dir=map(pathlib.Path,sys.argv[1:]);sys.path.insert(0,str(module_dir))
import FreeCAD as App,Part
V=App.Vector

def require(ok,msg):
    if not ok:raise ValueError(msg)

def num(v,limit=1e7):
    v=float(v);require(math.isfinite(v) and abs(v)<=limit,'invalid finite coordinate/parameter');return v

def point(x,y,z,plane):
    return {'XY':V(x,y,z),'XZ':V(x,z,y),'YZ':V(z,x,y)}[plane]

def wire(r,z,plane):
    require(isinstance(r,list) and 4<=len(r)<=4000 and r[0]==r[-1],'invalid closed planar wire')
    points=[point(num(x),num(y),z,plane) for x,y in r];require(all((b-a).Length>1e-7 for a,b in zip(points,points[1:])),'degenerate wire')
    w=Part.makePolygon(points);require(w.isValid() and w.isClosed(),'FreeCAD invalid closed wire');return w

req=json.loads(req_path.read_text(encoding='utf-8'));require(req['schema']==1 and req['operation'] in ('part_extrude','part_revolve_x') and req['units']=='mm','unsupported protocol');z=num(req['z_mm']);plane=req.get('plane','XY');require(plane in ('XY','XZ','YZ'),'unsupported sketch plane');require(plane=='XY' or req['operation']=='part_extrude','vertical revolution unsupported');rings=req['rings'];require(1<=len(rings)<=64,'invalid profile ring count');face=Part.Face(wire(rings[0],z,plane));require(face.isValid(),'invalid outer face')
for hole in rings[1:]:face=face.cut(Part.Face(wire(hole,z,plane)))
require(face.isValid() and len(face.Faces)==1 and face.Area>0,'profile must be one real material face')
if req['operation']=='part_extrude':
    depth=num(req['depth_mm']);require(depth>0,'extrusion height must be positive');body=face.extrude({'XY':V(0,0,depth),'XZ':V(0,-depth,0),'YZ':V(depth,0,0)}[plane])
else:
    axis_y=num(req['axis_y_mm']);require(abs(num(req['angle_deg'])-360)<1e-8,'only full 360 degree supported here');body=face.revolve(V(0,axis_y,z),V(1,0,0),360)
body=body.removeSplitter();require(body.isValid() and len(body.Solids)==1 and body.Volume>0 and body.Area>0,'FreeCAD returned invalid single solid')
brep=body.exportBrepToString();require(0<len(brep.encode('utf-8'))<=1024*1024,'native BRep outside candidate storage limit');reopened=Part.Shape();reopened.importBrepFromString(brep);require(reopened.isValid() and len(reopened.Solids)==1 and abs(reopened.Volume-body.Volume)<=max(1e-6,body.Volume*1e-10),'native BRep readback failed')
box=body.BoundBox
# Tessellate the actual reopened persisted BRep, not a substitute envelope.
# Coordinates are canonical decimal strings in local mm; volume of triangles
# is display-approximate and never used as an engineering quantity.
tol=min(.05,max(.000001,min(box.XLength,box.YLength,box.ZLength)*.0005))
vertices,triangles=reopened.tessellate(tol);origin=V(box.XMin,box.YMin,box.ZMin)
points=[v-origin for v in vertices]
require(4<=len(points)<=12000 and 4<=len(triangles)<=24000,"BRep display mesh outside bounded capacity")
mesh_volume=abs(sum(points[a].dot(points[b].cross(points[c]))/6 for a,b,c in triangles))
require(abs(mesh_volume-body.Volume)<=max(1e-6,body.Volume*.005),"BRep display tessellation volume mismatch")
display_mesh={"schema":1,"deflection_mm":format(tol,'.17g'),"points_mm":[[format(float(v),'.17g') for v in p]for p in points],"triangles":[list(t)for t in triangles],"approx_volume_mm3":format(mesh_volume,'.17g')}
display_mesh["sha256"]=hashlib.sha256(json.dumps([display_mesh["deflection_mm"],display_mesh["points_mm"],display_mesh["triangles"],display_mesh["approx_volume_mm3"]],separators=(',',':'),ensure_ascii=False).encode()).hexdigest()
result={k:req[k]for k in ('schema','operation','units','request_id','source_uuid','source_sha256','source_revision')};result.update({'plane':plane,'backend_version':'.'.join(App.Version()[:3]),'occt_version':str(Part.OCC_VERSION),'solid_count':len(body.Solids),'valid':body.isValid(),'profile_area_mm2':face.Area,'volume_mm3':body.Volume,'surface_mm2':body.Area,'bounds_mm':[box.XMin,box.YMin,box.ZMin,box.XMax,box.YMax,box.ZMax],'brep':brep,'brep_sha256':hashlib.sha256(brep.encode('utf-8')).hexdigest(),'brep_readback_mm3':reopened.Volume,'display_mesh':display_mesh})
out_path.write_text(json.dumps(result,ensure_ascii=False,allow_nan=False,separators=(',',':')),encoding='utf-8')
