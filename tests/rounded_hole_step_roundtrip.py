"""Independent field, normal, volume and STEP checks for rounded through holes."""
from copy import deepcopy
from math import sin,cos,pi,sqrt,acos,isclose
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
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder,GeomAbs_SurfaceOfRevolution,GeomAbs_BSplineSurface
from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Vec,gp_Dir,gp_Ax2
from OCP.TopAbs import TopAbs_FACE,TopAbs_SOLID,TopAbs_IN,TopAbs_REVERSED
from OCP.TopoDS import TopoDS
from OCP.TopExp import TopExp_Explorer
from composed_step_roundtrip import unique_ids,check_field

def evaluate(p,size,r,k,center):
    a=box(p,size);b=cylinder((p[0]-center[0],p[1],p[2]-center[1]),r,size[1]+4*k+10)
    return max(a,-b)+max(k-abs(a+b),0)**2/(4*k)

def check(shape,size=(60,12,40),r=6,k=2,center=(0,0),scale=1,rotation=(0,0,0,1),position=(0,6,0)):
    residual=angle=0.;samples=0;faces=list(surfaces(shape))
    assert sum(s.GetType()==GeomAbs_Plane for s in faces)==6
    assert sum(s.GetType()==GeomAbs_Cylinder for s in faces)==1
    assert sum(s.GetType() in (GeomAbs_SurfaceOfRevolution,GeomAbs_BSplineSurface) for s in faces)==2
    e=TopExp_Explorer(shape,TopAbs_FACE)
    while e.More():
        face=TopoDS.Face_s(e.Current());surface=BRepAdaptor_Surface(face);u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        for i in range(19):
            for j in range(19):
                u=u0+(u1-u0)*(i+.71)/19;v=v0+(v1-v0)*(j+.23)/19
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State()!=TopAbs_IN:continue
                point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
                p=rotate(rotation,(point.X()/scale-position[0],point.Y()/scale-position[1],point.Z()/scale-position[2]),True)
                residual=max(residual,abs(evaluate(p,size,r,k,center))*scale)
                gradient=[]
                for axis in range(3):
                    lo=list(p);hi=list(p);lo[axis]-=1e-5;hi[axis]+=1e-5
                    gradient.append((evaluate(hi,size,r,k,center)-evaluate(lo,size,r,k,center))/2e-5)
                normal=du.Crossed(dv)
                if face.Orientation()==TopAbs_REVERSED:normal.Reverse()
                normal=rotate(rotation,(normal.X(),normal.Y(),normal.Z()),True)
                length=sqrt(sum(v*v for v in gradient)*sum(v*v for v in normal))
                if length>1e-12:angle=max(angle,acos(max(-1,min(1,sum(a*b for a,b in zip(gradient,normal))/length)))*180/pi)
                samples+=1
        e.Next()
    assert samples>1000 and residual<2e-5 and angle<.5,(samples,residual,angle)
    w,t,d=size
    expected=(w*t*d-pi*r*r*t-2*pi*(r*k*k/3+k**3/15))*scale**3
    assert isclose(shape_volume(shape),expected,rel_tol=1e-8,abs_tol=1e-6),(shape_volume(shape),expected)
    return residual,angle

def run(executable,folder,model,name,error=None,composed=False,tolerance=.01):
    source=folder/(name+'.json');output=folder/(name+'.step');source.write_text(json.dumps(model),encoding='utf-8');output.write_bytes(b'preserve existing file')
    result=subprocess.run([str(executable),'--export-curved-step',str(source),str(output),str(tolerance)],env={**os.environ,'FIELDFORGE_STEP_PYTHON':sys.executable},capture_output=True,text=True,encoding='utf-8',timeout=120)
    if error:
        assert result.returncode!=0 and error in result.stderr,(name,result.stderr)
        assert output.read_bytes()==b'preserve existing file';return
    assert result.returncode==0,(name,result.stderr)
    report=json.loads(next(line.split('=',1)[1] for line in result.stdout.splitlines() if line.startswith('FIELDFORGE_STEP_REPORT=')))
    assert report['roundtrip_validated'] and not report['certified_bound']
    assert report['measured_max_deviation_mm']<=tolerance
    if composed:
        assert report['representation']=='composed_curved_brep'
        assert any(p['representation']=='exact_quadratic_bezier_subtraction' for p in report['curved_subtrees'])
    else:
        assert report['representation']=='exact_quadratic_bezier_subtraction' and report['fit_points']==0
        assert report['rounded_rims']==2 and report['profile_control_points']==6 and report['face_count']==9
        assert report['measured_normal_error_degrees']<.5
    shape=import_step(output);assert count(shape,TopAbs_SOLID)==1 and BRepCheck_Analyzer(shape).IsValid()
    print(f'{name}: {report["face_count"]} faces, {report["measured_max_deviation_mm"]:.3g} mm measured deviation',flush=True)
    return shape

if __name__=='__main__':
    repo=Path(__file__).resolve().parents[1]
    subprocess.run(['cargo','build','--locked','--offline'],cwd=repo,check=True)
    executable=repo/'target/debug'/('fieldforge.exe' if os.name=='nt' else 'fieldforge')
    model=json.loads((repo/'examples/rounded-hole.fforge.json').read_text(encoding='utf-8'))
    with TemporaryDirectory() as directory:
        folder=Path(directory)
        shape=run(executable,folder,model,'rounded_hole');check(shape)
        cut=BRepAlgoAPI_Cut(shape,BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-20,-20,0),gp_Dir(0,1,0)),1,80).Shape())
        assert cut.IsDone() and BRepCheck_Analyzer(cut.Shape()).IsValid()
        assert isclose(shape_volume(shape)-shape_volume(cut.Shape()),pi*12,rel_tol=1e-7)
        for radius,blend in [(3,.5),(8,3),(6,.1)]:
            variant=deepcopy(model);variant['relations']=[];variant['tree']['root']['blend_radius']=blend
            variant['tree']['root']['children'][1]['dimensions']['cylinder_radius']=radius
            shape=run(executable,folder,variant,f'radius_{radius}_blend_{blend}');check(shape,r=radius,k=blend)
        variant=deepcopy(model);variant['tree']['root']['children'][0]['dimensions']['size']=[72,16,48]
        shape=run(executable,folder,variant,'plate_resize');check(shape,size=(72,16,48))
        variant=deepcopy(model);variant['relations']=[];variant['tree']['root']['children'][1]['transform'][0]=[4,6,-3]
        shape=run(executable,folder,variant,'offset');check(shape,center=(4,-3))
        variant=deepcopy(model);variant['millimetres_per_unit']=2.5
        shape=run(executable,folder,variant,'units');check(shape,scale=2.5)
        variant=deepcopy(model);variant['relations']=[];variant['tree']['root']['children'][1]['transform'][1]=[1,0,0,0]
        shape=run(executable,folder,variant,'reversed_axis');check(shape)
        q=(sin(.3),0,0,cos(.3));position=(10,-3,5)
        variant=deepcopy(model);variant['tree']['root']=node(children=[variant['tree']['root']],position=position,rotation=q);variant['tree']['root']['id']=10000
        shape=run(executable,folder,variant,'nested_parent');p=rotate(q,(0,6,0));check(shape,rotation=q,position=tuple(p[i]+position[i] for i in range(3)))
        # Move/rotate only the plate: the cutter is driven by reference constraints.
        variant=deepcopy(model);plate=variant['tree']['root']['children'][0];plate['transform']=[list(position),list(q)]
        shape=run(executable,folder,variant,'reference_frame');check(shape,rotation=q,position=position)
        variant=deepcopy(model);variant['tree']['root']['name']='Abgerundete Bohrung';run(executable,folder,variant,'tight',tolerance=.00001)
        # One primitive owns the smooth subtraction rather than a group node.
        variant=deepcopy(model);root=variant['tree']['root'];plate,cutter=root['children'];cutter['transform'][0]=[0,0,0]
        plate.update(children=[cutter],operation='SmoothDifference',blend_radius=2);variant['tree']['root']=plate;variant['relations']=[]
        shape=run(executable,folder,variant,'primitive_owner');check(shape)
        # Hard cuts trim the exact rounded rims using the existing composition path.
        variant=deepcopy(model);variant['tree']['root']=node(operation='Difference',children=[variant['tree']['root'],node('Cylinder',radius=2,height=40,position=(7,6,0))]);unique_ids(variant)
        shape=run(executable,folder,variant,'cut_through_rounded_rim',composed=True)
        # Independent complete-field checker now supports SmoothDifference too.
        check_field(shape,variant)
        for name,change,message in [
            ('tilted',lambda root:root['children'][1]['transform'].__setitem__(1,[0,0,sin(.1),cos(.1)]),'perpendicular'),
            ('edge',lambda root:root['children'][1]['transform'][0].__setitem__(0,23),'plate edges'),
            ('blind',lambda root:root['children'][1]['dimensions'].__setitem__('cylinder_height',12),'fully through'),
            ('overlapping_rims',lambda root:root.__setitem__('blend_radius',6),'separated'),
            ('reversed_operands',lambda root:root['children'].reverse(),'in that order')]:
            variant=deepcopy(model);variant['relations']=[];change(variant['tree']['root']);run(executable,folder,variant,name,error=message)
    print('Rounded-hole STEP suite passed: exact profiles, field/normals/volume, dimensions, offsets, units, frames, composition, downstream editing and safe rejection')
