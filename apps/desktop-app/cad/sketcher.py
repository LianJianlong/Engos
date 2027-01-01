"""Original Engos local FreeCAD Sketcher/PlaneGCS adapter (line constraints).
It only consumes a validated data request; no macros or project files.
"""
import json, math, sys, pathlib
if len(sys.argv)!=4:raise SystemExit('usage: worker INPUT OUTPUT FREECAD_MODULE_DIR')
req_path,out_path,module_dir=map(pathlib.Path,sys.argv[1:]);sys.path.insert(0,str(module_dir))
import FreeCAD as App,Part,Sketcher
V=App.Vector

def require(ok,msg):
    if not ok:raise ValueError(msg)

def number(v):
    v=float(v);require(math.isfinite(v) and abs(v)<=1e7,'invalid finite millimetre value');return v

def vec(p):require(isinstance(p,list) and len(p)==2,'invalid 2D coordinate');return V(number(p[0]),number(p[1]),0)

r=json.loads(req_path.read_text(encoding='utf-8'));require(r['schema']==1 and r['operation']=='sketcher' and r['units']=='mm','unsupported protocol');curves=r['curves'];rules=r['constraints'];require(1<=len(curves)<=128 and len(rules)<=256,'unsupported sketch scope')
ids=[c['id'] for c in curves];require(len(set(ids))==len(ids),'duplicate curve identities');index={id:i for i,id in enumerate(ids)};rule_ids=[j['id'] for j in rules];require(len(set(rule_ids))==len(rule_ids),'duplicate constraint identities')
D=App.newDocument('EngosSketcherTask');s=D.addObject('Sketcher::SketchObject','Sketch');maps={};result={k:r[k] for k in ('schema','operation','units','request_id','source_uuid','source_sha256','source_revision')};result.update({'backend_version':'.'.join(App.Version()[:3]),'occt_version':str(Part.OCC_VERSION),'solve_status':-5,'dof':None,'conflicts':[],'redundant':[],'lines':[],'profile_area_mm2':None,'message':''})
try:
    for c in curves:
        a,b=map(vec,c['points']);require((a-b).Length>1e-6,'degenerate line');s.addGeometry(Part.LineSegment(a,b),False)
    def endpoint(rule,key,pos):
        i=index[rule[key]];p=int(rule[pos]);require(p in (1,2),'invalid endpoint');return i,p
    for rule in rules:
        typ=rule['kind'];i=index[rule['a']];one=(i,);args=None
        if typ in ('Horizontal','Vertical'):args=(typ,*one)
        elif typ in ('Parallel','Perpendicular','Equal'):j=index[rule['b']];require(i!=j,'same geometry relation');args=(typ,i,j)
        elif typ=='Coincident':
            i,p=endpoint(rule,'a','a_end');j,q=endpoint(rule,'b','b_end');require(i!=j,'same line coincidence unsupported');args=('Coincident',i,p,j,q)
        elif typ=='FixOrigin':i,p=endpoint(rule,'a','a_end');args=('Coincident',i,p,-1,1)
        elif typ=='Length':
            q=number(rule['value_mm']);require(q>=0.001,'invalid driving length');args=('Distance',i,q)
        else:raise ValueError('unsupported explicit constraint kind')
        # FreeCAD reports constraint positions one-based. Map to the stable
        # Engos UUID rather than persisting the temporary backend index.
        ci=s.addConstraint(Sketcher.Constraint(*args));maps[int(ci)+1]=rule['id']
    status=int(s.solve());result['solve_status']=status;result['dof']=int(s.DoF) if s.DoF>=0 else None
    result['conflicts']=[maps[int(i)] for i in s.ConflictingConstraints if int(i) in maps];result['redundant']=[maps[int(i)] for i in s.RedundantConstraints if int(i) in maps]
    if status==0:
        D.recompute();require(len(s.Geometry)==len(curves),'solver changed geometry count')
        result['lines']=[{'id':i,'points':[[number(g.StartPoint.x),number(g.StartPoint.y)],[number(g.EndPoint.x),number(g.EndPoint.y)]]} for i,g in zip(ids,s.Geometry)]
        # Actual Part face from solved line geometry if it forms one closed wire.
        # Failure here does not turn an open sketch into a solid.
        try:
            wire=Part.Wire([g.toShape() for g in s.Geometry]);
            if wire.isClosed() and wire.isValid():
                face=Part.Face(wire)
                if face.isValid() and face.Area>0:result['profile_area_mm2']=number(face.Area) if face.Area<=1e7 else float(face.Area)
        except Exception:pass
    else:result['message']='FreeCAD Sketcher returned status '+str(status)
except Exception as exc:
    result['solve_status']=-5;result['lines']=[];result['message']=str(exc)[:500]
finally:App.closeDocument(D.Name)
out_path.write_text(json.dumps(result,ensure_ascii=False,allow_nan=False,separators=(',',':')),encoding='utf-8')
