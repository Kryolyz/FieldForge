"""Independent checks of exact tilted cylinder/plane rational blend patches."""
from copy import deepcopy
import json
from math import pi,sin,cos,sqrt,acos,isclose
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from boss_step_roundtrip import box,cylinder
from step_roundtrip import node,import_step,count,shape_volume,surfaces
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder,GeomAbs_BSplineSurface
from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Dir,gp_Ax2,gp_Vec
from OCP.TopAbs import TopAbs_FACE,TopAbs_SOLID,TopAbs_IN,TopAbs_ON
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def qmul(a,b):
    x,y,z,w=a;X,Y,Z,W=b
    return (w*X+x*W+y*Z-z*Y,w*Y-x*Z+y*W+z*X,w*Z+x*Y-y*X+z*W,w*W-x*X-y*Y-z*Z)


def rotate(q,p,inverse=False):
    length=sqrt(sum(x*x for x in q));q=tuple(x/length for x in q)
    if inverse:q=(-q[0],-q[1],-q[2],q[3])
    return qmul(qmul(q,(*p,0)),(-q[0],-q[1],-q[2],q[3]))[:3]


def check_model(shape,boss_q,r=4,scale=1,parent_q=(0,0,0,1),parent_position=(0,0,0),holes=True):
    def evaluate(p):
        a=box((p[0],p[1]-10,p[2]),(80,20,60))
        b=cylinder(rotate(boss_q,(p[0],p[1]-21,p[2]),True),r,20)
        f=min(a,b)-max(2-abs(a-b),0)**2/8
        if holes:
            for x in (-28,28):f=max(f,-cylinder((p[0]-x,p[1]-10,p[2]),2,28))
        return f
    residual=angle=0.0;e=TopExp_Explorer(shape,TopAbs_FACE)
    while e.More():
        face=TopoDS.Face_s(e.Current());s=BRepAdaptor_Surface(face);u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        for i in range(19):
            for j in range(19):
                u=u0+(u1-u0)*(i+.23)/19;v=v0+(v1-v0)*(j+.71)/19
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State() not in (TopAbs_IN,TopAbs_ON):continue
                point=gp_Pnt();du=gp_Vec();dv=gp_Vec();s.D1(u,v,point,du,dv)
                p=rotate(parent_q,(point.X()/scale-parent_position[0],point.Y()/scale-parent_position[1],point.Z()/scale-parent_position[2]),True)
                residual=max(residual,abs(evaluate(p))*scale)
                gradient=[]
                for a in range(3):
                    lo=list(p);hi=list(p);lo[a]-=1e-5;hi[a]+=1e-5
                    gradient.append((evaluate(hi)-evaluate(lo))/2e-5)
                normal=du.Crossed(dv);normal=rotate(parent_q,(normal.X(),normal.Y(),normal.Z()),True)
                length=sqrt(sum(x*x for x in gradient))*sqrt(sum(x*x for x in normal))
                if length>1e-12:angle=max(angle,acos(min(1,abs(sum(x*y for x,y in zip(gradient,normal)))/length))*180/pi)
        e.Next()
    # The project stores rotations as f32; this independent comparison uses the
    # original mathematical quaternion, rather than the exporter-normalized copy.
    assert residual<2e-4,(residual,angle)
    assert angle<.5,angle
    ay=abs(rotate(boss_q,(0,1,0))[1])
    expected=80*20*60+pi*r*r*(10+1/ay)+pi*(r*4/3+8/15)/ay
    if holes:expected-=2*pi*4*20
    assert isclose(shape_volume(shape),expected*scale**3,rel_tol=2e-8,abs_tol=1e-6),(shape_volume(shape),expected*scale**3)
    return residual,angle


def run(executable,folder,model,name,error=None,tolerance=.01):
    source=folder/(name+'.json');output=folder/(name+'.step')
    source.write_text(json.dumps(model),encoding='utf-8')
    if error:output.write_bytes(b'preserve existing file')
    result=subprocess.run([str(executable),'--export-curved-step',str(source),str(output),str(tolerance)],
        env={**os.environ,'FIELDFORGE_STEP_PYTHON':sys.executable},capture_output=True,text=True,encoding="utf-8",timeout=90)
    if error:
        assert result.returncode!=0 and error in result.stderr,(name,result.stderr)
        assert output.read_bytes()==b'preserve existing file';return None
    assert result.returncode==0,(name,result.stderr)
    report=json.loads(next(s.split('=',1)[1] for s in result.stdout.splitlines() if s.startswith('FIELDFORGE_STEP_REPORT=')))
    assert report['model_name']==model['tree']['root']['name']
    assert report['representation']=='exact_biquadratic_rational_patches'
    assert report['roundtrip_validated'] and report['analytic_profile'] and not report['certified_bound']
    assert report['fit_points']==0 and report['surface_control_points']==36
    assert report['measured_max_deviation_mm']<=tolerance and report['seam_tangent_error_degrees']<.5
    assert report['measured_seam_gap_mm']<1e-7 and report['reconstructed_faces']==4
    shape=import_step(output);assert count(shape,TopAbs_SOLID)==1
    faces=surfaces(shape)
    assert sum(f.GetType()==GeomAbs_Plane for f in faces)==7
    assert sum(f.GetType()==GeomAbs_Cylinder for f in faces)==1+report['hole_count']
    patches=[f.BSpline() for f in faces if f.GetType()==GeomAbs_BSplineSurface]
    assert len(patches)==4
    assert all(s.UDegree()==2 and s.VDegree()==2 and (s.IsURational() or s.IsVRational()) for s in patches)
    print(f"{name}: {report['face_count']} faces, {report['measured_max_deviation_mm']:.3g} mm sampled deviation",flush=True)
    return shape


if __name__=='__main__':
    repo=Path(__file__).resolve().parents[1]
    subprocess.run(['cargo','build','--offline'],cwd=repo,check=True)
    executable=repo/'target'/'debug'/('fieldforge.exe' if os.name=='nt' else 'fieldforge')
    model=json.loads((repo/'examples'/'tilted-mount.fforge.json').read_text())
    default_q=model['tree']['root']['children'][0]['children'][1]['transform'][1]
    with TemporaryDirectory() as directory:
        folder=Path(directory)
        shape=run(executable,folder,model,'tilted_20');check_model(shape,default_q)
        axis=rotate(default_q,(0,1,0));start=tuple((0,21,0)[i]-axis[i]*100 for i in range(3))
        cutter=BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(*start),gp_Dir(*axis)),1,200).Shape()
        cut=BRepAlgoAPI_Cut(shape,cutter);assert cut.IsDone() and BRepCheck_Analyzer(cut.Shape()).IsValid()
        assert count(cut.Shape(),TopAbs_SOLID)==1
        assert isclose(shape_volume(shape)-shape_volume(cut.Shape()),pi*(10+21/axis[1]),rel_tol=1e-7)
        for degrees in (.5,5,-25,40):
            q=(0,0,-sin(degrees*pi/360),cos(degrees*pi/360))
            variant=deepcopy(model);variant['tree']['root']['children'][0]['children'][1]['transform'][1]=q
            next(r for r in variant['relations'] if isinstance(r['kind'],dict) and 'RelativeOrientation' in r['kind'])['kind']['RelativeOrientation']['offset']=q
            shape=run(executable,folder,variant,f'tilt_{degrees}');check_model(shape,q)
        q=qmul(default_q,(1,0,0,0))
        variant=deepcopy(model);variant['tree']['root']['children'][0]['children'][1]['transform'][1]=q
        next(r for r in variant['relations'] if isinstance(r['kind'],dict) and 'RelativeOrientation' in r['kind'])['kind']['RelativeOrientation']['offset']=q
        shape=run(executable,folder,variant,'reversed_axis');check_model(shape,q)
        q=qmul((0,sin(.35),0,cos(.35)),default_q)
        variant=deepcopy(model);variant['tree']['root']['children'][0]['children'][1]['transform'][1]=q
        next(r for r in variant['relations'] if isinstance(r['kind'],dict) and 'RelativeOrientation' in r['kind'])['kind']['RelativeOrientation']['offset']=q
        shape=run(executable,folder,variant,'compound_tilt');check_model(shape,q)
        variant=deepcopy(model);variant['millimetres_per_unit']=2.5
        shape=run(executable,folder,variant,'units');check_model(shape,default_q,scale=2.5)
        variant=deepcopy(model);variant['tree']['root']['children'][0]['children'][1]['dimensions']['cylinder_radius']=5
        shape=run(executable,folder,variant,'resized');check_model(shape,default_q,r=5)
        variant=deepcopy(model)
        root=variant['tree']['root'];blend=root['children'][0];plate,boss=blend['children']
        boss['transform'][0]=[0,11,0];plate['children']=[boss];plate['operation']='SmoothUnion';plate['blend_radius']=blend['blend_radius'];root['children'][0]=plate
        shape=run(executable,folder,variant,'primitive_parent');check_model(shape,default_q)
        variant=deepcopy(model);variant['tree']['root']['children']=variant['tree']['root']['children'][:1]
        boss_id=variant['tree']['root']['children'][0]['children'][1]['id']
        variant['relations']=[r for r in variant['relations'] if r['object']==boss_id]
        shape=run(executable,folder,variant,'no_holes');check_model(shape,default_q,holes=False)
        variant=deepcopy(model);parent_q=(sin(.2),0,0,cos(.2));parent_position=(10,-3,5)
        variant['tree']['root']=node(children=[variant['tree']['root']],position=parent_position,rotation=parent_q)
        variant['tree']['root']['id']=10000
        shape=run(executable,folder,variant,'nested');check_model(shape,default_q,parent_q=parent_q,parent_position=parent_position)
        # Rotate/translate only the plate; sibling operands follow its frame.
        variant=deepcopy(model);parent_q=(sin(.2),0,0,cos(.2));parent_position=(10,-3,5)
        plate=variant['tree']['root']['children'][0]['children'][0]
        plate['transform'][1]=parent_q
        rotated=rotate(parent_q,(0,10,0))
        plate['transform'][0]=[rotated[i]+parent_position[i] for i in range(3)]
        shape=run(executable,folder,variant,'plate_reference_constraints')
        check_model(shape,default_q,parent_q=parent_q,parent_position=parent_position)

        variant=deepcopy(model);variant['tree']['root']['name']='Träger mit schrägem Anschluss'
        run(executable,folder,variant,'unicode',tolerance=.00001)
        for name,change,message in [
            ('near_parallel',lambda root:root['children'][0]['children'][1]['transform'].__setitem__(1,[0,0,-sin(.7),cos(.7)]),'transversely'),
            ('edge',lambda root:root['children'][0]['children'][1]['transform'][0].__setitem__(0,35),'plate edges'),
            ('cap',lambda root:root['children'][0]['children'][1]['dimensions'].__setitem__('cylinder_height',8),'Bury the boss'),
            ('hole_blend',lambda root:root['children'][1]['transform'][0].__setitem__(0,8),'clear of the boss')]:
            variant=deepcopy(model);variant['relations']=[];change(variant['tree']['root']);run(executable,folder,variant,name,error=message)
    print('Tilted STEP suite passed: exact rational patches, independent field/normals/volume, angles, azimuth, units, dimensions, nesting, Unicode, downstream bore and safe rejection')
