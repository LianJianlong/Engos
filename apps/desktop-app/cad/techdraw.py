"""Original Engos local FreeCAD adapter. Fixed JSON operation; no macros/FCStd input.
Backend supplies real kernel projection and planar sections; never creates a bbox substitute.
"""
import json, math, sys, pathlib, hashlib
# The Rust caller passes a user-selected/local installation module directory;
# interpreter starts isolated (-I), and no third-party source is bundled.
if len(sys.argv) != 4:
    raise SystemExit('usage: worker INPUT OUTPUT FREECAD_MODULE_DIR')
request_path, output_path, module_path = map(pathlib.Path, sys.argv[1:])
if module_path.is_dir():
    sys.path.insert(0,str(module_path))
import FreeCAD as App
import Part
import TechDraw
V=App.Vector
MAX_EDGES=20000
TOL=1e-5

def require(ok,message):
    if not ok: raise ValueError(message)

def number(v):
    q=float(v); require(math.isfinite(q) and abs(q)<=1e9,'invalid model millimetre coordinate');return q

def vec(values):return V(*map(number,values))

def make_body(data):
    o=vec(data['origin']);l,w,h=map(number,data['size']);require(min(l,w,h)>0,'nonpositive body dimension')
    require(data.get('mesh') is None,'reference mesh cannot use TechDraw physical path')
    if data.get('kernel_brep') is not None:
        ev=data['kernel_brep'];brep=ev['brep'];require(hashlib.sha256(brep.encode('utf-8')).hexdigest()==ev['brep_sha256'],'native FreeCAD BRep SHA mismatch');body=Part.Shape();body.importBrepFromString(brep);require(body.isValid() and len(body.Solids)==1,'native BRep readback invalid');require(abs(body.Volume-float(ev['volume_mm3']))<=max(1e-6,body.Volume*1e-8),'native BRep readback volume mismatch');require(not data.get('openings'),'external BRep with unverified additional native openings');
    elif data.get('pipe') is not None:
        d,t,length=map(number,data['pipe']);r=d/2;require(r>0 and length>0 and t>=0,'invalid analytic pipe')
        c=o+V(0,r,r);body=Part.makeCylinder(r,length,c,V(1,0,0))
        if 0<t<r:body=body.cut(Part.makeCylinder(r-t,length,c,V(1,0,0)))
    elif data.get('layers') is not None:
        solids=[];require(0<len(data['layers'])<=512,'unsupported layer count')
        for lo,hi,polys in data['layers']:
            lo,hi=number(lo),number(hi);require(hi>lo,'invalid material layer')
            for rings in polys:
                require(rings and all(4<=len(r)<=50000 and r[0]==r[-1] for r in rings),'invalid section wire')
                def wire(r):return Part.makePolygon([o+V(number(x),number(y),lo) for x,y in r])
                face=Part.Face(wire(rings[0]));
                for ring in rings[1:]:face=face.cut(Part.Face(wire(ring)))
                require(face.isValid() and len(face.Faces)>0,'invalid actual planar material face')
                solids.append(face.extrude(V(0,0,hi-lo)))
        require(solids and len(solids)<=512,'unsupported solid count')
        body=solids[0].multiFuse(solids[1:]) if len(solids)>1 else solids[0]
    else:
        # Only Rust validated native rectangular material semantics reach here.
        body=Part.makeBox(l,w,h,o)
    for op in data.get('openings',[]):
        a,b,c=map(number,op['dims']);require(min(a,b,c)>0,'invalid physical opening');body=body.cut(Part.makeBox(a,b,c,o+vec(op['origin'])))
    body=body.removeSplitter();require(body.isValid() and len(body.Solids)>0 and body.Volume>0,'FreeCAD returned invalid material body')
    bb=body.BoundBox;expected=list(map(number,data['origin']))+[o.x+l,o.y+w,o.z+h];actual=[bb.XMin,bb.YMin,bb.ZMin,bb.XMax,bb.YMax,bb.ZMax]
    require(all(abs(a-b)<=max(TOL,abs(b)*1e-10) for a,b in zip(actual,expected)),'kernel source bounds differ from verified source')
    vol=number(data['expected_volume_mm3']) if abs(float(data['expected_volume_mm3']))<=1e9 else float(data['expected_volume_mm3'])
    require(math.isfinite(vol) and vol>0 and abs(body.Volume-vol)<=max(1000,vol*1e-6),'kernel source volume disagrees with Engos validated physical material')
    return body

ROT={
 'Top':[(1,0,0),(0,1,0),(0,0,1)],'Front':[(1,0,0),(0,0,1),(0,-1,0)],'Right':[(0,1,0),(0,0,1),(1,0,0)],
 'Bottom':[(1,0,0),(0,-1,0),(0,0,-1)],'Back':[(-1,0,0),(0,0,1),(0,1,0)],'Left':[(0,-1,0),(0,0,1),(-1,0,0)],
 'Section':[(1,0,0),(0,1,0),(0,0,1)],'SectionX':[(0,1,0),(0,0,1),(1,0,0)],'SectionY':[(1,0,0),(0,0,1),(0,-1,0)]}

def orient(s,view,coordinate=None,angle=0.):
    rows=ROT[view];m=App.Matrix();m.A11,m.A12,m.A13=rows[0];m.A21,m.A22,m.A23=rows[1];m.A31,m.A32,m.A33=rows[2];q=s.copy();q.transformShape(m)
    if angle==0.: return q,None
    require(view.startswith('Section') and math.isfinite(angle) and abs(angle)<=80.,'invalid tilt angle')
    # Positive angle: oriented normal coordinate increases with oriented v.
    # Pivot is the source bbox centre along v, on the selected base coordinate.
    pivot=(q.BoundBox.YMin+q.BoundBox.YMax)/2;cutoff=number(coordinate)*(-1 if view=='SectionY' else 1);a=math.radians(angle);c=math.cos(a);t=math.sin(a)
    rot=App.Matrix();rot.A22=c;rot.A23=t;rot.A32=-t;rot.A33=c;rot.A24=pivot*(1-c)-t*cutoff;rot.A34=cutoff*(1-c)+t*pivot
    q.transformShape(rot);return q,pivot

def xy(p):return [number(p.x),number(-p.y)]
def keypoint(p):return tuple(round(x/TOL) for x in p)
def same(a,b):return keypoint(a)==keypoint(b)

def edge_data(edge):
    c=edge.Curve;kind=type(c).__name__;ends=[xy(edge.valueAt(edge.FirstParameter)),xy(edge.valueAt(edge.LastParameter))]
    if kind in ('Line','LineSegment'):
        if same(*ends):return None
        return {'kind':'line','points':ends,'exact_vertices':ends,'basis':'analytic line'}
    if kind=='Circle':
        cen=xy(c.Center);r=number(c.Radius);span=abs(float(edge.LastParameter)-float(edge.FirstParameter));require(r>0,'invalid radius')
        if abs(span-2*math.pi)<=1e-6:return {'kind':'circle','center':cen,'radius':r,'exact_vertices':[],'basis':'analytic full circle'}
        mid=xy(edge.valueAt((edge.FirstParameter+edge.LastParameter)*0.5));return {'kind':'arc','center':cen,'radius':r,'points':[ends[0],mid,ends[1]],'exact_vertices':ends,'basis':'analytic circular arc'}
    # Genuine HLR may return BSplines for analytic source silhouettes; do not
    # claim lines/arcs are exact when they are sampled. Use actual kernel
    # discretization with explicit requested chord deflection (not certified error).
    pts=[xy(p) for p in edge.discretize(Deflection=0.01)];require(2<=len(pts)<=10000,'unsupported sampled curve complexity');pts=[p for i,p in enumerate(pts) if i==0 or not same(p,pts[i-1])];require(len(pts)>=2,'degenerate sampled kernel curve')
    return {'kind':'sampled','points':pts,'exact_vertices':[],'basis':kind+' kernel sampling, requested deflection 0.01 mm'}

def key(e):
    k=e['kind']
    if k=='circle':return(k,keypoint(e['center']),round(e['radius']/TOL))
    p=tuple(keypoint(x) for x in e['points']);return (k,min(p,p[::-1]))

def line_interval(row):
    # A sampled BSpline that is collinear at its returned sampled points is
    # still sampled evidence. Use the line interval only for masking projected
    # coincident segments, never claim the source curve was analytic.
    if row['kind'] not in ('line','sampled'):return None
    a,b=row['points'][0],row['points'][-1];dx=b[0]-a[0];dy=b[1]-a[1];span=math.hypot(dx,dy)
    if span<=TOL:return None
    u=(dx/span,dy/span)
    for p in row['points']:
        q=(p[0]-a[0],p[1]-a[1]);t=q[0]*u[0]+q[1]*u[1]
        if abs(q[0]*u[1]-q[1]*u[0])>TOL or t<-TOL or t>span+TOL:return None
    return a,b,u,span

def subtract_collinear(row,covered):
    """Suppress coincident hidden intervals, with visible linework priority.
    Preserve sampled vs analytic source evidence even for straight samples.
    """
    interval=line_interval(row)
    if interval is None:return [row]
    a,b,u,span=interval;intervals=[(0.,span)]
    for other in covered:
        oth=line_interval(other)
        if oth is None:continue
        pp=oth[:2];off=[(p[0]-a[0],p[1]-a[1]) for p in pp]
        if any(abs(q[0]*u[1]-q[1]*u[0])>TOL for q in off):continue
        lo,hi=sorted(q[0]*u[0]+q[1]*u[1] for q in off);remain=[]
        for l,h in intervals:
            if hi<=l+TOL or lo>=h-TOL:remain.append((l,h));continue
            if lo>l+TOL:remain.append((l,min(lo,h)))
            if hi<h-TOL:remain.append((max(hi,l),h))
        intervals=remain
        if not intervals:return []
    if intervals==[(0.,span)]:return [row]
    out=[]
    for l,h in intervals:
        if h-l<=TOL:continue
        pts=[[a[0]+u[0]*t,a[1]+u[1]*t] for t in (l,h)];out.append({**row,'points':pts,'exact_vertices':pts if row['kind']=='line' else [],'basis':row['basis']+'; coincident interval suppressed'})
    return out

def project(s,view,coordinate,angle=0.):
    require(view in ROT,'unsupported projection direction')
    angle=float(angle);require(math.isfinite(angle) and abs(angle)<=80.,'invalid tilt angle');q,pivot=orient(s,view,coordinate,angle);section=view.startswith('Section');area=None;loops=[]
    if section:
        # World plane transformed to oriented +Z projection, not a bbox slice.
        cutoff=number(coordinate)*( -1 if view=='SectionY' else 1);bb=q.BoundBox
        require(bb.ZMin+TOL<cutoff<bb.ZMax-TOL,'section plane must be inside verified body (not boundary)')
        margin=1.;plane=Part.makePlane(bb.XLength+2*margin,bb.YLength+2*margin,V(bb.XMin-margin,bb.YMin-margin,cutoff),V(0,0,1));cut=q.common(plane);require(cut.isValid() and len(cut.Faces)>0 and cut.Area>TOL,'no real planar section faces');area=cut.Area
        for f in cut.Faces:
            for w in f.Wires:
                # Actual material boundary wire; explicitly sampled hatch loops only.
                pts=[xy(p) for p in w.discretize(Deflection=0.01)];require(3<=len(pts)<=10000,'invalid hatch boundary');
                if same(pts[0],pts[-1]):pts[-1]=pts[0]
                else:pts.append(pts[0]);
                loops.append(pts)
        q=cut
    # projectEx groups V,V1,VN,VO,VI,H,H1,HN,HO,HI. Include hard, smooth
    # and apparent outline edges; intentionally suppress seam and iso curves.
    outputs=TechDraw.projectEx(q,V(0,0,1));require(len(outputs)==10,'unexpected TechDraw projection contract')
    visible=[];hidden=[];see=set();hide=set();raw=[len(g.Edges) for g in outputs]
    for group in (outputs[0],outputs[1],outputs[3]):
        for edge in group.Edges:
            row=edge_data(edge)
            if row is not None:
                k=key(row)
                if k not in see:visible.append(row);see.add(k)
    if not section:
        for group in (outputs[5],outputs[6],outputs[8]):
            for edge in group.Edges:
                row=edge_data(edge)
                if row is not None:
                    k=key(row)
                    if k not in see and k not in hide:
                        for rem in subtract_collinear(row,visible+hidden):
                            rk=key(rem)
                            if rk not in see and rk not in hide:hidden.append(rem);hide.add(rk)
    require(0<len(visible)<=MAX_EDGES and len(hidden)<=MAX_EDGES,'empty or excessive actual projection')
    result={'view':view,'coordinate_mm':coordinate,'raw_groups':raw,'visible':visible,'hidden':hidden,'section_area_mm2':area,'hatch_loops':loops}
    if angle!=0.:result.update(tilt_deg=angle,pivot_v_mm=pivot)
    return result

req=json.loads(request_path.read_text(encoding='utf-8'));require(req['schema']==1 and req['operation']=='techdraw' and req['units']=='mm','unsupported request protocol');body=make_body(req['geometry']);views=req['views'];require(0<len(views)<=7,'unsupported view count')
response={'schema':1,'operation':'techdraw','units':'mm','request_id':req['request_id'],'source_uuid':req['source_uuid'],'source_sha256':req['source_sha256'],'source_revision':req['source_revision'],'backend_version':'.'.join(App.Version()[:3]),'occt_version':str(Part.OCC_VERSION),'volume_mm3':body.Volume,'views':[project(body,v['view'],v.get('coordinate_mm'),v.get('tilt_deg',0.)) for v in views]}
output_path.write_text(json.dumps(response,ensure_ascii=False,allow_nan=False,separators=(',',':')),encoding='utf-8')
