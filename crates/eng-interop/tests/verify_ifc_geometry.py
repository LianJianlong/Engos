"""Independent IFC geometry smoke test; requires ifcopenshell 0.9.0.post1.
Generate synthetic I01_actual.ifc via ENGOS_IFC_TEST_OUTPUT cargo test -p eng-interop actual_ifc_entities_opening_axes_and_guid_stable.
Run: python verify_ifc_geometry.py I01_actual.ifc [report.json]
"""
import json, math, sys
import ifcopenshell, ifcopenshell.geom, ifcopenshell.validate, ifcopenshell.guid
from ifcopenshell.util import shape, unit, element
f=ifcopenshell.open(sys.argv[1]); logger=ifcopenshell.validate.json_logger()
ifcopenshell.validate.validate(f,logger,express_rules=False)
assert f.schema_identifier=='IFC4X3_ADD2' and not logger.statements, logger.statements
assert unit.calculate_unit_scale(f)==.001
roots=f.by_type('IfcRoot'); assert len({x.GlobalId for x in roots})==len(roots) and all(len(x.GlobalId)==22 for x in roots)
settings=ifcopenshell.geom.settings();settings.set('use-world-coords',True);settings.set('mesher-linear-deflection',.00001);settings.set('mesher-angular-deflection',.01)
expected={1:('IfcWall',"墙 Wall 'A'",'L01',3.0,[1,2,0],[5,2.3,3]),2:('IfcSlab','板 Slab Ø','L02',2.875,[7,2,4],[11,5,4.25]),3:('IfcBuildingElementProxy','偏心孔 Layer 🐐','L01',.116,[-2,1,2],[-1,1.6,2.2]),4:('IfcPipeSegment','圆管 Pipe X','L01',math.pi*(.1**2-.09**2)*2,[1,-1,2],[3,-.8,2.2]),5:('IfcColumn','列 Column','L01',.6,[0,0,0],[1,.6,1])}
def geometry(e):
    obj=ifcopenshell.geom.create_shape(settings,e);g=obj.geometry;verts=shape.get_vertices(g);lo=verts.min(axis=0).tolist();hi=verts.max(axis=0).tolist();return shape.get_volume(g),lo,hi

def close(a,b,tol): assert all(abs(x-y)<=tol for x,y in zip(a,b)),(a,b)
rows=[]
objects=[e for e in f.by_type('IfcElement') if not e.is_a('IfcOpeningElement')];assert len(objects)==5
for e in objects:
    id=int(ifcopenshell.guid.expand(e.GlobalId),16);kind,name,storey,vol,lo,hi=expected[id]
    assert e.is_a(kind) and e.Name==name and element.get_container(e).Name==storey,(e,kind)
    actual,low,high=geometry(e);tol=1e-6 if id==4 else 1e-8;assert abs(actual-vol)<tol,(name,actual,vol);close(low,lo,2e-6);close(high,hi,2e-6)
    p=element.get_psets(e);assert p['Engos']['SourceUUID'].replace('-','')==ifcopenshell.guid.expand(e.GlobalId)
    assert abs(p['Engos_PhysicalQuantities']['NetVolume']-vol)<1e-8
    rows.append(dict(id=id,kind=kind,name=name,storey=storey,actual_m3=actual,expected_m3=vol,bbox_m=[low,high],guid=e.GlobalId))
openings=f.by_type('IfcRelVoidsElement');assert len(openings)==2
for rel in openings:
    host=int(ifcopenshell.guid.expand(rel.RelatingBuildingElement.GlobalId),16);assert host in [1,2]
    vol,lo,hi=geometry(rel.RelatedOpeningElement)
    target=([1.5,2,.5],[2.5,2.3,2.5],.6) if host==1 else ([8,2.5,4],[9,3,4.25],.125)
    close(lo,target[0],1e-8);close(hi,target[1],1e-8);assert abs(vol-target[2])<1e-8
    rows.append(dict(opening_host=host,actual_m3=vol,bbox_m=[lo,hi]))
report=dict(parser=ifcopenshell.version,schema=f.schema_identifier,schema_validation_errors=len(logger.statements),millimetre_unit_scale=.001,evidence=rows)
print(json.dumps(report,indent=2,ensure_ascii=False))
if len(sys.argv)>2:open(sys.argv[2],'w',encoding='utf-8').write(json.dumps(report,indent=2,ensure_ascii=False))
