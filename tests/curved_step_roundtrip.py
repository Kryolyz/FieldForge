"""End-to-end checks of the experimental curved STEP path against the field."""
from copy import deepcopy
import json
from math import acos, cos, isclose, pi, sin, sqrt
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from step_roundtrip import node, document, import_step, count, shape_volume, surfaces
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepTools import BRepTools
from OCP.GeomAbs import GeomAbs_Plane, GeomAbs_Sphere
from OCP.gp import gp_Pnt2d, gp_Pnt, gp_Vec
from OCP.TopAbs import TopAbs_FACE, TopAbs_IN, TopAbs_ON, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def pair(a=10, b=8, separation=15, blend=3, scale=1, rotation=None, translation=(0,0,0), primitive_parent=False):
    left=node("Sphere",radius=a)
    right=node("Sphere",radius=b,position=(separation,0,0))
    root=node(children=[left,right],operation="SmoothUnion",blend=blend)
    if primitive_parent:
        root=left
        root["children"]=[right]
        root["operation"]="SmoothUnion"
        root["blend_radius"]=blend
    if rotation is not None:
        root=node(children=[root],position=translation,rotation=rotation)
    model=document(root,scale)
    # Expected centers use the independently known parent rigid transform.
    if rotation is None:
        axis=(1,0,0)
    else:
        x,y,z,w=rotation
        axis=(1-2*(y*y+z*z),2*(x*y+z*w),2*(x*z-y*w))
    origin=tuple(v*scale for v in translation)
    return model,(a*scale,b*scale,separation*scale,blend*scale,origin,axis)


def field(z,r,a,b,d,k):
    # Independent equivalent polynomial, not production's interpolation formula.
    da=sqrt(z*z+r*r)-a
    db=sqrt((z-d)**2+r*r)-b
    return min(da,db)-max(k-abs(da-db),0)**2/(4*k)


def radial_root(z,a,b,d,k):
    lo,hi=0,max(a,b)+k
    assert field(z,lo,a,b,d,k)<0
    for _ in range(64):
        mid=(lo+hi)/2
        if field(z,mid,a,b,d,k)>0:
            hi=mid
        else:
            lo=mid
    return (lo+hi)/2


def validate_field(shape,parameters,tolerance):
    a,b,d,k,origin,axis=parameters
    za=(d*d+a*a-(b+k)**2)/(2*d)
    zb=(d*d+(a+k)**2-b*b)/(2*d)
    maximum=0
    normal_error=0
    explorer=TopExp_Explorer(shape,TopAbs_FACE)
    while explorer.More():
        face=TopoDS.Face_s(explorer.Current())
        s=BRepAdaptor_Surface(face)
        u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        for i in range(35):
            for j in range(35):
                # Offset validation locations from production's 25x25 grid.
                u=u0+(u1-u0)*(i+0.37)/35
                v=v0+(v1-v0)*(j+0.63)/35
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State() not in (TopAbs_IN,TopAbs_ON):
                    continue
                point=gp_Pnt();du=gp_Vec();dv=gp_Vec();s.D1(u,v,point,du,dv)
                p=[point.X()-origin[0],point.Y()-origin[1],point.Z()-origin[2]]
                z=sum(x*y for x,y in zip(p,axis))
                radial=[p[i]-axis[i]*z for i in range(3)]
                r=sqrt(sum(x*x for x in radial))
                if z<za:
                    deviation=abs(sqrt(z*z+r*r)-a)
                elif z>zb:
                    deviation=abs(sqrt((z-d)**2+r*r)-b)
                else:
                    deviation=abs(r-radial_root(z,a,b,d,k))
                maximum=max(maximum,deviation)
                la=sqrt(sum(x*x for x in p));q=[p[i]-axis[i]*d for i in range(3)]
                lb=sqrt(sum(x*x for x in q))
                h=max(0,min(1,0.5+0.5*((lb-b)-(la-a))/k))
                gradient=[h*p[i]/la+(1-h)*q[i]/lb for i in range(3)]
                normal=du.Crossed(dv)
                length=normal.Magnitude()*sqrt(sum(x*x for x in gradient))
                if length>1e-12:
                    dot=abs(normal.X()*gradient[0]+normal.Y()*gradient[1]+normal.Z()*gradient[2])/length
                    normal_error=max(normal_error,acos(min(1,dot))*180/pi)
        explorer.Next()
    assert maximum<=tolerance,(maximum,tolerance)
    assert normal_error<=0.5,normal_error
    # Independent volume integration: exact spherical caps plus radial roots.
    caps=pi*((a*a*za-za**3/3)-(-a**3+a**3/3))
    t=zb-d
    caps+=pi*((b**3-b**3/3)-(b*b*t-t**3/3))
    n=2048
    integral=0
    for i in range(n+1):
        z=za+(zb-za)*i/n
        r=radial_root(z,a,b,d,k)
        integral+=(1 if i in (0,n) else 4 if i%2 else 2)*r*r
    expected=caps+pi*integral*(zb-za)/(3*n)
    assert abs(shape_volume(shape)-expected)<4*pi*(a*a+b*b)*tolerance
    return maximum,normal_error


def export(executable,folder,model,name,tolerance=0.01,error=None,parameters=None):
    source=folder/(name+".fforge.json")
    output=folder/(name+".step")
    source.write_text(json.dumps(model),encoding="utf-8")
    if error:
        output.write_bytes(b"preserve destination")
    run=subprocess.run([str(executable),"--export-curved-step",str(source),str(output),str(tolerance)],
                       capture_output=True,text=True,timeout=90,
                       env={**os.environ,"FIELDFORGE_STEP_PYTHON":sys.executable})
    if error:
        assert run.returncode!=0,(name,run.stdout)
        assert error in run.stderr,(name,run.stderr)
        assert output.read_bytes()==b"preserve destination"
        return None
    assert run.returncode==0,(name,run.stderr)
    shape=import_step(output)
    assert count(shape,TopAbs_SOLID)==1
    reports=[line.split("=",1)[1] for line in run.stdout.splitlines() if line.startswith("FIELDFORGE_STEP_REPORT=")]
    if parameters is not None:
        assert reports
        report=json.loads(reports[-1])
        assert report["roundtrip_validated"] and not report["certified_bound"]
        assert report["measured_max_deviation_mm"]<=tolerance
        assert report["seam_tangent_error_degrees"]<=0.5
        assert report["face_count"]==3
        fs=surfaces(shape)
        assert sum(f.GetType()==GeomAbs_Sphere for f in fs)==2
        assert not any(f.GetType()==GeomAbs_Plane for f in fs)
        measured,angle=validate_field(shape,parameters,tolerance)
        print(f"{name}: independent deviation {measured:.8f} mm, normal error {angle:.5f} deg, {report['fit_points']} fit points",flush=True)
        return report
    assert not reports
    return None


if __name__=="__main__":
    repo=Path(__file__).resolve().parents[1]
    subprocess.run(["cargo","build","--offline"],cwd=repo,check=True)
    executable=repo/"target"/"debug"/("fieldforge.exe" if os.name=="nt" else "fieldforge")
    with TemporaryDirectory() as directory:
        folder=Path(directory)
        model,parameters=pair()
        coarse=export(executable,folder,model,"unequal",parameters=parameters)
        fine=export(executable,folder,model,"tight",tolerance=0.0001,parameters=parameters)
        assert fine["measured_max_deviation_mm"]<coarse["measured_max_deviation_mm"]
        for name,kwargs in [("equal",dict(b=10)),("bridge",dict(a=10,b=10,separation=20.5)),
                            ("scaled",dict(a=.5,b=.4,separation=.75,blend=.15,scale=20)),
                            ("nested",dict(rotation=(0,0,sin(.4),cos(.4)),translation=(20,30,-7))),
                            ("primitive_parent",dict(primitive_parent=True))]:
            model,parameters=pair(**kwargs)
            export(executable,folder,model,name,parameters=parameters)
        for name,kwargs,message in [("coincident",dict(separation=0),"Coincident/contained"),
                                    ("contained",dict(separation=1),"Coincident/contained"),
                                    ("disconnected",dict(separation=30),"Disconnected or pinched"),
                                    ("pinched",dict(a=10,b=10,separation=21.5),"Disconnected or pinched")]:
            model,_=pair(**kwargs)
            export(executable,folder,model,name,error=message)
        model,_=pair()
        export(executable,folder,model,"invalid_tolerance",tolerance=1e-8,error="at least 0.00001")
        export(executable,folder,model,"coarse_tolerance",tolerance=1,error="smaller curved STEP tolerance")
        unsupported=deepcopy(model)
        unsupported["tree"]["root"]["children"][1]["primitive_type"]="Cuboid"
        export(executable,folder,unsupported,"unsupported",error="boss STEP supports a box")
        unsupported=deepcopy(model)
        unsupported["tree"]["root"]["children"].append(node("Sphere",radius=7))
        export(executable,folder,unsupported,"three_spheres",error="exactly two sphere operands")
        model["tree"]["root"]["blend_radius"]=0
        export(executable,folder,model,"analytic_fallback")
    print("Curved STEP round trips passed: independent field/normal/volume checks, tighter tolerance, analytic caps, transforms, scaling, topology rejection, and overwrite safety")
