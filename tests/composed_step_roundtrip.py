"""Independent checks of supported curved subtrees inside hard Boolean graphs."""
from copy import deepcopy
from math import sqrt,sin,cos,acos,pi
import json,os,subprocess,sys
from pathlib import Path
from tempfile import TemporaryDirectory
from step_roundtrip import node,document,import_step,count,shape_volume,surfaces
from tilted_step_roundtrip import rotate
from boss_step_roundtrip import box,cylinder
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder,GeomAbs_BSplineSurface,GeomAbs_SurfaceOfRevolution
from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Dir,gp_Ax2,gp_Vec
from OCP.TopAbs import TopAbs_FACE,TopAbs_SOLID,TopAbs_IN,TopAbs_REVERSED
from OCP.TopoDS import TopoDS
from OCP.TopExp import TopExp_Explorer

def field(node,p):
    t,q=node['transform'];p=rotate(q,tuple(p[i]-t[i] for i in range(3)),True)
    kind=node['primitive_type'];d=node['dimensions'];values=[]
    if kind=='Sphere':values.append(sqrt(sum(x*x for x in p))-d['sphere_radius'])
    elif kind=='Cuboid':values.append(box(p,d['size']))
    elif kind=='Cylinder':values.append(cylinder(p,d['cylinder_radius'],d['cylinder_height']))
    elif kind!='None':raise AssertionError(kind)
    op=node['operation']
    if op!='None':values.extend(v for child in node['children'] if (v:=field(child,p)) is not None)
    if not values:return None
    result=values[0]
    for v in values[1:]:
        if op=='Difference':result=max(result,-v)
        elif op=='Intersection':result=max(result,v)
        elif op=='SmoothDifference':
            k=node['blend_radius'];result=max(result,-v)+max(k-abs(result+v),0)**2/(4*k)
        elif op=='ExclusiveOr':result=min(max(result,-v),max(v,-result))
        elif op=='SmoothUnion':
            k=node['blend_radius'];result=min(result,v)-max(k-abs(result-v),0)**2/(4*k)
        else:result=min(result,v)
    return result

def unique_ids(model):
    nodes=[]
    def visit(n):
        nodes.append(n)
        for c in n['children']:visit(c)
    visit(model['tree']['root'])
    for i,n in enumerate(nodes,1):n['id']=i
    model['relations']=[]
    return model

def check_field(shape,model):
    scale=model['millimetres_per_unit'];root=model['tree']['root'];maximum=normal_error=0.;samples=0
    e=TopExp_Explorer(shape,TopAbs_FACE)
    while e.More():
        face=TopoDS.Face_s(e.Current());surface=BRepAdaptor_Surface(face)
        u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        for i in range(13):
            for j in range(13):
                u=u0+(u1-u0)*(i+.71)/13;v=v0+(v1-v0)*(j+.23)/13
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State()!=TopAbs_IN:continue
                point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
                p=(point.X()/scale,point.Y()/scale,point.Z()/scale)
                maximum=max(maximum,abs(field(root,p))*scale);samples+=1
                gradient=[]
                for axis in range(3):
                    lo=list(p);hi=list(p);lo[axis]-=1e-5;hi[axis]+=1e-5
                    gradient.append((field(root,hi)-field(root,lo))/2e-5)
                n=du.Crossed(dv)
                if face.Orientation()==TopAbs_REVERSED:n.Reverse()
                normal=(n.X(),n.Y(),n.Z());length=sqrt(sum(v*v for v in gradient)*sum(v*v for v in normal))
                if length>1e-12:normal_error=max(normal_error,acos(max(-1,min(1,sum(a*b for a,b in zip(gradient,normal))/length)))*180/pi)
        e.Next()
    assert samples>100 and maximum<.01 and normal_error<.5,(samples,maximum,normal_error)
    # Independent inside/outside classification away from tolerance boundaries.
    for x in (-35,-5,0,5,10,20,30,35):
        for y in (-10,0,5,10,15,20,22,25,30,40):
            for z in (-15,-3,0,3,15):
                p=(x,y,z);value=field(root,p)
                if abs(value)*scale<.02:continue
                classifier=BRepClass3d_SolidClassifier(shape,gp_Pnt(*(v*scale for v in p)),1e-7)
                assert (classifier.State()==TopAbs_IN)==(value<0),(p,value,classifier.State())
    return maximum

def run(executable,folder,model,name,error=None):
    unique_ids(model)
    source=folder/(name+'.json');output=folder/(name+'.step')
    source.write_text(json.dumps(model),encoding='utf-8');output.write_bytes(b'preserve existing file')
    result=subprocess.run([str(executable),'--export-curved-step',str(source),str(output),'.01'],env={**os.environ,'FIELDFORGE_STEP_PYTHON':sys.executable},capture_output=True,text=True,encoding='utf-8',timeout=120)
    if error:
        assert result.returncode!=0 and error in result.stderr,(name,result.stderr)
        assert output.read_bytes()==b'preserve existing file'
        assert not list(folder.glob('.fieldforge-step-*'));return
    assert result.returncode==0,(name,result.stderr)
    report=json.loads(next(line.split('=',1)[1] for line in result.stdout.splitlines() if line.startswith('FIELDFORGE_STEP_REPORT=')))
    assert report['representation']=='composed_curved_brep'
    assert report['roundtrip_validated'] and not report['certified_bound']
    assert report['measured_max_deviation_mm']<=.01 and report['measured_normal_error_degrees']<=.5
    assert report['complete_field_samples']>100 and report['curved_subtree_count']>=1
    assert '_surface_samples' not in report
    shape=import_step(output);assert BRepCheck_Analyzer(shape).IsValid() and count(shape,TopAbs_SOLID)>=1
    measured=check_field(shape,model)
    assert not list(folder.glob('.fieldforge-step-*'))
    print(f'{name}: {report["face_count"]} faces, {report["curved_subtree_count"]} curved subtrees, independent residual {measured:.3g} mm',flush=True)
    return shape

if __name__=='__main__':
    repo=Path(__file__).resolve().parents[1]
    subprocess.run(['cargo','build','--locked','--offline'],cwd=repo,check=True)
    executable=repo/'target/debug'/('fieldforge.exe' if os.name=='nt' else 'fieldforge')
    mount=json.loads((repo/'examples/tilted-mount.fforge.json').read_text(encoding='utf-8'))
    blend=json.loads((repo/'examples/blended-spheres.fforge.json').read_text(encoding='utf-8'))['tree']['root']
    with TemporaryDirectory() as directory:
        folder=Path(directory)
        drilled=deepcopy(mount)
        drilled['tree']['root']['children'].append(node('Cylinder',radius=1.5,height=60,position=(5,20,0)))
        shape=run(executable,folder,drilled,'bore_through_transition')
        assert any(s.GetType()==GeomAbs_BSplineSurface for s in surfaces(shape))
        cut=BRepAlgoAPI_Cut(shape,BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-20,-20,0),gp_Dir(0,1,0)),1,80).Shape())
        assert cut.IsDone() and BRepCheck_Analyzer(cut.Shape()).IsValid() and shape_volume(cut.Shape())<shape_volume(shape)
        perpendicular=json.loads((repo/'examples/blended-mount.fforge.json').read_text(encoding='utf-8'))
        for name,change in [
            ('perpendicular_transition_cut',lambda root:root['children'][1]['transform'][0].__setitem__(0,5)),
            ('blind_hole',lambda root:root['children'][1]['dimensions'].__setitem__('cylinder_height',4)),
            ('coincident_cutters',lambda root:root['children'][2]['transform'][0].__setitem__(0,-22))]:
            variant=deepcopy(perpendicular);change(variant['tree']['root']);run(executable,folder,variant,name)
        variant=deepcopy(drilled);variant['millimetres_per_unit']=2.5
        run(executable,folder,variant,'scaled_transition_cut')
        variant=deepcopy(drilled)
        variant['tree']['root']=node(children=[variant['tree']['root']],position=(10,-3,5),rotation=(sin(.2),0,0,cos(.2)))
        run(executable,folder,variant,'nested_transition_cut')
        for operation in ('Difference','Intersection','ExclusiveOr'):
            cutter=node('Cuboid',size=(60,12,30),position=(7.5,8,0))
            run(executable,folder,document(node(operation=operation,children=[deepcopy(blend),cutter])),'sphere_'+operation.lower())
        run(executable,folder,document(node('Cuboid',size=(50,25,30),position=(7.5,0,0),operation='Difference',children=[deepcopy(blend)])),'primitive_owner_curved_cavity')
        other=deepcopy(blend);other['transform'][0]=[0,12,0]
        run(executable,folder,document(node(children=[deepcopy(blend),other])),'two_curved_bodies')
        for offset,name in [(0,'coincident_curved_bodies'),(20,'tangent_curved_bodies')]:
            other=deepcopy(blend);other['transform'][0]=[0,offset,0]
            run(executable,folder,document(node(children=[deepcopy(blend),other])),name,error='CAD union produced no solids' if offset==20 else None)
        cutter=node('Cuboid',size=(100,100,100),position=(0,0,0))
        run(executable,folder,document(node(operation='Difference',children=[deepcopy(blend),cutter])),'empty_result',error='No composed surface crossings')
        bad=deepcopy(blend);bad['children'].append(node('Sphere',radius=3,position=(5,4,0)))
        run(executable,folder,document(node(operation='Difference',children=[bad,node('Sphere')])),'unsupported_blend',error='unsupported curved subtree')
    print('Composed curved STEP suite passed: complete-field checks, cuts/intersections/XOR, multiple curved bodies, transforms, units, downstream edits and atomic replacement')
