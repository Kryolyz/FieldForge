"""Independent field, volume, editability and STEP checks for a blended mount."""
from copy import deepcopy
import json
from math import pi,sin,cos,sqrt,acos,isclose
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from step_roundtrip import node,import_step,count,shape_volume,surfaces
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder
from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Dir,gp_Ax2,gp_Vec
from OCP.TopAbs import TopAbs_FACE,TopAbs_SOLID,TopAbs_IN,TopAbs_ON
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def box(p,size):
    q=[abs(x)-s/2 for x,s in zip(p,size)]
    return sqrt(sum(max(x,0)**2 for x in q))+min(max(q),0)


def cylinder(p,r,h):
    a=sqrt(p[0]**2+p[2]**2)-r;b=abs(p[1])-h/2
    return sqrt(max(a,0)**2+max(b,0)**2)+min(max(a,b),0)


def field(p,size,r,k,boss_x=0,holes=True):
    da=box((p[0],p[1]-6,p[2]),size)
    db=cylinder((p[0]-boss_x,p[1]-14,p[2]),r,16)
    result=min(da,db)-max(k-abs(da-db),0)**2/(4*k)
    if holes:
        for x in (-22,22):
            result=max(result,-cylinder((p[0]-x,p[1]-6,p[2]),2,20))
    return result


def check_field(shape,size=(60,12,40),r=6,k=2,boss_x=0,holes=True,scale=1,angle=0,translation=(0,0,0)):
    max_residual=max_angle=0
    e=TopExp_Explorer(shape,TopAbs_FACE)
    for_surface=0
    while e.More():
        face=TopoDS.Face_s(e.Current());surface=BRepAdaptor_Surface(face)
        u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        for i in range(17):
            for j in range(17):
                u=u0+(u1-u0)*(i+.37)/17;v=v0+(v1-v0)*(j+.63)/17
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State() not in (TopAbs_IN,TopAbs_ON):continue
                point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
                p=[point.X()/scale-translation[0],point.Y()/scale-translation[1],point.Z()/scale-translation[2]]
                p=[p[0],cos(angle)*p[1]+sin(angle)*p[2],-sin(angle)*p[1]+cos(angle)*p[2]]
                evaluate=lambda p:field(p,size,r,k,boss_x,holes)
                max_residual=max(max_residual,abs(evaluate(p))*scale)
                delta=1e-5
                gradient=[]
                for a in range(3):
                    left=list(p);right=list(p);left[a]-=delta;right[a]+=delta
                    gradient.append((evaluate(right)-evaluate(left))/(2*delta))
                normal=du.Crossed(dv)
                n=[normal.X(),cos(angle)*normal.Y()+sin(angle)*normal.Z(),-sin(angle)*normal.Y()+cos(angle)*normal.Z()]
                length=sqrt(sum(x*x for x in n))*sqrt(sum(x*x for x in gradient))
                if length>1e-12:max_angle=max(max_angle,acos(min(1,abs(sum(a*b for a,b in zip(n,gradient)))/length))*180/pi)
        for_surface+=1;e.Next()
    assert max_residual<1e-5,(max_residual,for_surface)
    assert max_angle<.5,max_angle
    expected=size[0]*size[1]*size[2]+pi*r*r*10+pi*(r*k*k/3+k**3/15)
    if holes:expected-=2*pi*2**2*12
    assert isclose(shape_volume(shape),expected*scale**3,rel_tol=1e-8,abs_tol=1e-7),(shape_volume(shape),expected*scale**3)
    return max_residual,max_angle


def run(executable,folder,model,name,tolerance=.01,error=None):
    source=folder/(name+'.json');output=folder/(name+'.step')
    source.write_text(json.dumps(model),encoding='utf-8')
    if error:output.write_bytes(b'preserve existing STEP')
    result=subprocess.run([str(executable),'--export-curved-step',str(source),str(output),str(tolerance)],
                          capture_output=True,text=True,timeout=90,env={**os.environ,'FIELDFORGE_STEP_PYTHON':sys.executable})
    if error:
        assert result.returncode!=0 and error in result.stderr,(name,result.stderr)
        assert output.read_bytes()==b'preserve existing STEP';return None
    assert result.returncode==0,(name,result.stderr)
    report=json.loads(next(s.split('=',1)[1] for s in result.stdout.splitlines() if s.startswith('FIELDFORGE_STEP_REPORT=')))
    assert report['analytic_profile'] and report['roundtrip_validated'] and not report['certified_bound']
    assert report['measured_max_deviation_mm']<tolerance
    assert report['reconstructed_faces']==1 and report['profile_control_points']==3
    shape=import_step(output);assert count(shape,TopAbs_SOLID)==1
    fs=surfaces(shape)
    assert sum(f.GetType()==GeomAbs_Plane for f in fs)==7
    assert sum(f.GetType()==GeomAbs_Cylinder for f in fs)==1+report['hole_count']
    print(f"{name}: {report['face_count']} faces, deviation {report['measured_max_deviation_mm']:.3g} mm",flush=True)
    return shape


if __name__=='__main__':
    repo=Path(__file__).resolve().parents[1]
    subprocess.run(['cargo','build','--offline'],cwd=repo,check=True)
    executable=repo/'target'/'debug'/('fieldforge.exe' if os.name=='nt' else 'fieldforge')
    sample=json.loads((repo/'examples'/'blended-mount.fforge.json').read_text())
    with TemporaryDirectory() as directory:
        folder=Path(directory)
        shape=run(executable,folder,sample,'mount');check_field(shape)
        # Import then perform a further CAD operation on the boss itself.
        cutter=BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0,-1,0),gp_Dir(0,1,0)),1.5,30).Shape()
        cut=BRepAlgoAPI_Cut(shape,cutter);assert cut.IsDone()
        assert BRepCheck_Analyzer(cut.Shape()).IsValid() and count(cut.Shape(),TopAbs_SOLID)==1
        assert isclose(shape_volume(shape)-shape_volume(cut.Shape()),pi*1.5**2*22,rel_tol=1e-8)
        variant=deepcopy(sample);variant['tree']['root']['children']=variant['tree']['root']['children'][:1];variant['relations']=[]
        shape=run(executable,folder,variant,'no_holes');check_field(shape,holes=False)
        variant=deepcopy(sample);variant['tree']['root']['children'][0]['children'][0]['dimensions']['size']=[80,12,44]
        variant['tree']['root']['children'][0]['children'][1]['dimensions']['cylinder_radius']=8
        for relation in variant['relations']:
            if relation['object']==variant['tree']['root']['children'][0]['children'][1]['id'] and isinstance(relation['kind'],dict) and relation['kind']['Position']['axis']==0:
                relation['kind']['Position']['offset']=3
        shape=run(executable,folder,variant,'resized_and_offset');check_field(shape,size=(80,12,44),r=8,boss_x=3)
        variant=deepcopy(sample);variant['millimetres_per_unit']=2.5
        shape=run(executable,folder,variant,'units');check_field(shape,scale=2.5)
        variant=deepcopy(sample);angle=.6;translation=(3,4,-5)
        variant['tree']['root']=node(children=[variant['tree']['root']],position=translation,rotation=(sin(angle/2),0,0,cos(angle/2)))
        variant['tree']['root']['id']=10000
        variant['relations']=[]  # World-axis constraints are tested separately; preserve local nesting here.
        shape=run(executable,folder,variant,'nested');check_field(shape,angle=angle,translation=translation)
        for name,change,message in [
            ('edge',lambda root:root['children'][0]['children'][1]['transform'][0].__setitem__(0,27),'plate edges'),
            ('caps',lambda root:root['children'][0]['children'][1]['transform'][0].__setitem__(1,6),'Bury the boss'),
            ('near_parallel',lambda root:root['children'][0]['children'][1]['transform'].__setitem__(1,[sin(.7),0,0,cos(.7)]),'transversely'),
            ('hole_blend',lambda root:root['children'][1]['transform'][0].__setitem__(0,5),'clear of the boss'),
            ('blind_hole',lambda root:root['children'][1]['dimensions'].__setitem__('cylinder_height',4),'fully through'),
            ('overlap',lambda root:root['children'][2]['transform'][0].__setitem__(0,-22),'Overlapping')]:
            variant=deepcopy(sample);variant['relations']=[];change(variant['tree']['root']);run(executable,folder,variant,name,error=message)
    print('Boss STEP suite passed: field/normal/volume agreement, constraints, dimensions, units, nesting, mounting holes, downstream CAD cut, and safe rejection')
