"""Engos original local FEM adapter: actual FreeCAD mesh and mechanical result
objects, scikit-fem/SciPy real 3-D linear-elastic tetrahedral analysis.
No macro or user project execution.
"""
import json,sys,pathlib,math,hashlib
req_path,out_path,module_dir=map(pathlib.Path,sys.argv[1:]);sys.path.insert(0,str(module_dir))
req=json.loads(req_path.read_text(encoding="utf-8"))
for key in ("ext_dir","fem_dir","solver_dir"):
    p=pathlib.Path(req[key])
    if not p.is_absolute() or not p.is_dir():raise ValueError("required local FEM module directory missing: "+key)
    sys.path.insert(0,str(p))
import FreeCAD as A,Fem,ObjectsFem
import skfem as sf,numpy as np,scipy
from skfem.models.elasticity import linear_elasticity,lame_parameters

def require(ok,msg):
    if not ok:raise ValueError(msg)
require(req["schema"]==1 and req["operation"]=="fem_axial_linear_tet4" and req["units"]=="N-mm-MPa","invalid request")
L,W,H=map(float,req["dims_mm"]);E,nu,traction,limit=map(float,(req["young_mpa"],req["poisson"],req["traction_mpa"],req["displacement_limit_mm"]))
nx,ny,nz=map(int,req["mesh_divisions"])
require(all(math.isfinite(x)and 0<x<=1e7 for x in (L,W,H,E,traction,limit)) and 0<=nu<.49 and 2<=nx<=32 and 1<=ny<=8 and 1<=nz<=8,"invalid physical/mesh parameters")
require(traction/E<0.005,"outside small-strain scope")
# Use actual FreeCAD FemMesh and its independently returned node/volume connectivity.
seed=sf.MeshTet.init_tensor(np.linspace(0,L,nx+1),np.linspace(0,W,ny+1),np.linspace(0,H,nz+1)).oriented()
mesh=Fem.FemMesh()
for k,x in enumerate(seed.p.T,1):mesh.addNode(*map(float,x),k)
for k,row in enumerate(seed.t.T,1):mesh.addVolume([int(v)+1 for v in row],k)
nodes=mesh.Nodes;ids=sorted(nodes);vol_ids=sorted(mesh.Volumes)
require(ids==list(range(1,seed.p.shape[1]+1)) and mesh.NodeCount==len(ids) and mesh.VolumeCount==len(vol_ids)==seed.t.shape[1],"native FEM mesh readback count mismatch")
p=np.array([tuple(nodes[k])for k in ids],dtype=float).T;t=np.array([list(mesh.getElementNodes(k))for k in vol_ids],dtype=np.int32).T-1
vol=[]
for e in t.T:
    q=p[:,e];vol.append(abs(np.linalg.det(q[:,1:]-q[:,[0]]))/6)
require(all(v>0 for v in vol) and abs(sum(vol)-L*W*H)<=max(1e-5,L*W*H*1e-9),"independent tetra material volume mismatch")
m=sf.MeshTet(p,t)
element=sf.ElementVector(sf.ElementTetP1());basis=sf.Basis(m,element)
K=sf.asm(linear_elasticity(*lame_parameters(E,nu)),basis)
right=m.facets_satisfying(lambda x:np.isclose(x[0],L,rtol=0,atol=1e-9));fb=sf.FacetBasis(m,element,facets=right)
@sf.LinearForm
def axial_traction(v,w):return traction*v[0]
F=sf.asm(axial_traction,fb)
D=basis.get_dofs(lambda x:np.isclose(x[0],0,rtol=0,atol=1e-9)).all()
u=sf.solve(*sf.condense(K,F,D=D))
disp=u[basis.nodal_dofs].T
residual=K@u-F
fixed_nodes=np.isclose(p[0],0,rtol=0,atol=1e-9);load_nodes=np.isclose(p[0],L,rtol=0,atol=1e-9)
free=np.setdiff1d(np.arange(len(u)),D)
loads=np.array([F[basis.nodal_dofs[i]].sum()for i in range(3)])
reactions=np.array([residual[basis.nodal_dofs[i][fixed_nodes]].sum()for i in range(3)])
require(np.isfinite(disp).all() and np.max(np.abs(disp[fixed_nodes]))<1e-10,"invalid solved displacement/support")
require(abs(loads[0]-traction*W*H)<max(1e-7,loads[0]*1e-9) and np.max(np.abs(loads+reactions))<max(1e-6,loads[0]*1e-7),"external load/reaction imbalance")
require(np.max(np.abs(residual[free]))<max(1e-6,loads[0]*1e-7),"unconstrained residual too large")
max_disp=float(np.linalg.norm(disp,axis=1).max());end_x=float(disp[load_nodes,0].mean())
# Actual FreeCAD mechanical result object receives exact native node IDs and
# solver displacements; re-read actual object data before emitting evidence.
doc=A.newDocument("EngosFemResult");analysis=ObjectsFem.makeAnalysis(doc);obj=doc.addObject("Fem::FemMeshObject","ActualMesh");obj.FemMesh=mesh;analysis.addObject(obj)
res=ObjectsFem.makeResultMechanical(doc);res.Mesh=obj;res.NodeNumbers=ids;res.DisplacementVectors=[A.Vector(*map(float,v)) for v in disp];analysis.addObject(res);doc.recompute()
require(list(res.NodeNumbers)==ids and len(res.DisplacementVectors)==len(ids),"native FEM result readback failed")
native_disp=np.array([tuple(v)for v in res.DisplacementVectors],dtype=float);require(np.max(np.abs(native_disp-disp))<1e-12,"native FEM result displacement differs")
out={k:req[k]for k in ("schema","operation","units","request_id","source_uuid","source_sha256","source_revision")}
out.update(dict(freecad_version=".".join(A.Version()[:3]),solver_version=sf.__version__,scipy_version=scipy.__version__,result_type=res.TypeId,nodes=p.T.tolist(),tetrahedra=t.T.tolist(),displacements_mm=native_disp.tolist(),fixed_node_ids=[int(x)+1 for x in np.flatnonzero(fixed_nodes)],load_node_ids=[int(x)+1 for x in np.flatnonzero(load_nodes)],material_volume_mm3=sum(vol),force_n=loads.tolist(),reaction_n=reactions.tolist(),free_residual_n=float(np.max(np.abs(residual[free]))),end_mean_x_mm=end_x,max_displacement_mm=max_disp,displacement_limit_mm=limit,passed=max_disp<=limit,solver="scikit-fem linear elasticity / SciPy sparse direct"))
out_path.write_text(json.dumps(out,allow_nan=False),encoding="utf-8");A.closeDocument(doc.Name)
