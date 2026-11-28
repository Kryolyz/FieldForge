"""Exact rational biquadratic patches for a transverse cylinder/plane blend."""


def tv_add(a,b): return tuple(x+y for x,y in zip(a,b))
def tv_sub(a,b): return tuple(x-y for x,y in zip(a,b))
def tv_mul(a,s): return tuple(x*s for x in a)
def tv_dot(a,b): return sum(x*y for x,y in zip(a,b))
def tv_cross(a,b): return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def tv_unit(a): return tv_mul(a,1/sqrt(tv_dot(a,a)))


def tilted_basis(p):
    axis=tuple(p['boss_axis_plate'])
    side=tv_unit(tv_cross(axis,(1,0,0) if abs(axis[0])<.9 else (0,0,1)))
    return axis,side,tv_cross(axis,side)


def tilted_patches(p):
    from OCP.Geom import Geom_BSplineSurface
    from OCP.TColgp import TColgp_Array2OfPnt
    from OCP.TColStd import TColStd_Array1OfReal,TColStd_Array1OfInteger,TColStd_Array2OfReal
    from OCP.gp import gp_Pnt
    axis,side,other=tilted_basis(p)
    center=p['boss_center_plate_mm'];top=p['plate_size_mm'][1]/2
    r,k=p['boss_radius_mm'],p['blend_mm']
    origin=tv_add(center,tv_mul(axis,(top-center[1])/axis[1]))
    s=tv_sub(side,tv_mul(axis,side[1]/axis[1]))
    o=tv_sub(other,tv_mul(axis,other[1]/axis[1]))
    centers=[origin,origin,tv_add(origin,tv_mul(axis,k/axis[1]))]
    radii=[r+k,r,r]
    knots=TColStd_Array1OfReal(1,2);knots.SetValue(1,0);knots.SetValue(2,1)
    mult=TColStd_Array1OfInteger(1,2);mult.SetValue(1,3);mult.SetValue(2,3)
    result=[]
    for quarter in range(4):
        poles=TColgp_Array2OfPnt(1,3,1,3);weights=TColStd_Array2OfReal(1,3,1,3)
        for i in range(3):
            angle=(quarter+i/2)*pi/2
            weight=sqrt(.5) if i==1 else 1
            radial=tv_add(tv_mul(s,cos(angle)/weight),tv_mul(o,sin(angle)/weight))
            for j in range(3):
                point=tv_add(centers[j],tv_mul(radial,radii[j]))
                poles.SetValue(i+1,j+1,gp_Pnt(*point));weights.SetValue(i+1,j+1,weight)
        result.append(Geom_BSplineSurface(poles,weights,knots,knots,mult,mult,2,2,False,False))
    return result


def tilted_seam_checks(p,patches):
    from OCP.gp import gp_Pnt,gp_Vec
    axis,_,_=tilted_basis(p);center=p['boss_center_plate_mm']
    def sample(surface,u,v):
        point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
        normal=du.Crossed(dv)
        return point,(normal.X(),normal.Y(),normal.Z())
    def normal_angle(a,b):return min(angle_degrees(a,b),angle_degrees(tv_mul(a,-1),b))
    gap=angle=0.0
    for i,patch in enumerate(patches):
        following=patches[(i+1)%4]
        for j in range(17):
            v=j/16
            a,na=sample(patch,1,v);b,nb=sample(following,0,v)
            gap=max(gap,a.Distance(b));angle=max(angle,normal_angle(na,nb))
            point,normal=sample(patch,v,0)
            angle=max(angle,normal_angle(normal,(0,1,0)))
            point,normal=sample(patch,v,1)
            vector=tv_sub((point.X(),point.Y(),point.Z()),center)
            radial=tv_sub(vector,tv_mul(axis,tv_dot(vector,axis)))
            angle=max(angle,normal_angle(normal,radial))
    if gap>min(1e-7,p['tolerance_mm']/10) or angle>.5:
        raise ValueError('Exact tilted patches failed shared-boundary or tangent checks')
    return {'measured_seam_gap_mm':gap,'seam_tangent_error_degrees':angle}


def tilted_orient(face,expected):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepTools import BRepTools
    from OCP.gp import gp_Pnt,gp_Vec
    from OCP.TopAbs import TopAbs_REVERSED
    from OCP.TopoDS import TopoDS
    u0,u1,v0,v1=BRepTools.UVBounds_s(face)
    point=gp_Pnt();du=gp_Vec();dv=gp_Vec()
    BRepAdaptor_Surface(face).D1((u0+u1)/2,(v0+v1)/2,point,du,dv)
    n=du.Crossed(dv)
    if face.Orientation()==TopAbs_REVERSED:n.Reverse()
    if tv_dot((n.X(),n.Y(),n.Z()),expected(point))<0:face=TopoDS.Face_s(face.Reversed())
    return face


def tilted_boss_solid(p):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge,BRepBuilderAPI_MakeWire,BRepBuilderAPI_MakeFace,BRepBuilderAPI_MakeSolid,BRepBuilderAPI_Sewing
    from OCP.BRepLib import BRepLib
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeCylinder,BRepPrimAPI_MakeHalfSpace
    from OCP.GeomAbs import GeomAbs_Plane
    from OCP.gp import gp_Ax2,gp_Dir,gp_Pnt,gp_Pln
    from OCP.TopAbs import TopAbs_FACE,TopAbs_SHELL
    from OCP.TopoDS import TopoDS
    patches=tilted_patches(p);p['_seam_checks']=tilted_seam_checks(p,patches);axis,_,_=tilted_basis(p)
    center=p['boss_center_plate_mm'];length=p['boss_length_mm']
    top=p['plate_size_mm'][1]/2;k=p['blend_mm']
    bottom=tv_sub(center,tv_mul(axis,length/2))
    cylinder=BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(*bottom),gp_Dir(*axis)),p['boss_radius_mm'],length).Shape()
    cut_face=BRepBuilderAPI_MakeFace(gp_Pln(gp_Pnt(0,top+k,0),gp_Dir(0,1,0))).Face()
    half=BRepPrimAPI_MakeHalfSpace(cut_face,gp_Pnt(0,top+k+1,0)).Solid()
    common=BRepAlgoAPI_Common(cylinder,half)
    if not common.IsDone():raise ValueError('Could not trim the analytic boss above the blend')
    faces=[]
    for fs in subshapes(common.Shape(),TopAbs_FACE):
        face=TopoDS.Face_s(fs);s=BRepAdaptor_Surface(face)
        if s.GetType()==GeomAbs_Plane and abs(s.Plane().Axis().Direction().Y())>1-1e-8 and abs(s.Plane().Location().Y()-top-k)<1e-6:continue
        faces.append(face)
    if len(faces)!=2:raise ValueError('Unexpected analytic cylinder cap/wall topology')
    wire=BRepBuilderAPI_MakeWire()
    for patch in patches:
        wire.Add(BRepBuilderAPI_MakeEdge(patch.VIso(0)).Edge())
        def outward(point):
            vector=tv_sub((point.X(),point.Y(),point.Z()),center)
            radial=tv_unit(tv_sub(vector,tv_mul(axis,tv_dot(vector,axis))))
            return tv_add((0,.5,0),tv_mul(radial,.5))
        faces.append(tilted_orient(BRepBuilderAPI_MakeFace(patch,1e-8).Face(),outward))
    if not wire.IsDone():raise ValueError('Could not join the plate-contact boundary curves')
    disk=BRepBuilderAPI_MakeFace(wire.Wire(),True)
    if not disk.IsDone():raise ValueError('Could not close the tilted boss footprint')
    faces.append(tilted_orient(disk.Face(),lambda point:(0,-1,0)))
    sew=BRepBuilderAPI_Sewing(1e-7)
    for face in faces:sew.Add(face)
    sew.Perform()
    if sew.NbFreeEdges()!=0:raise ValueError(f'Tilted blend has {sew.NbFreeEdges()} unmatched boundary edges')
    shells=list(subshapes(sew.SewedShape(),TopAbs_SHELL))
    if len(shells)!=1:raise ValueError('Tilted blend did not form exactly one closed shell')
    solid=BRepBuilderAPI_MakeSolid(TopoDS.Shell_s(shells[0])).Solid()
    if not BRepLib.OrientClosedSolid_s(solid):raise ValueError('Could not orient the tilted boss solid')
    validate_solid(solid,'Tilted rational-patch boss')
    return solid


def validate_tilted_readback(shape,p):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
    from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder,GeomAbs_BSplineSurface
    from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Vec
    from OCP.TopAbs import TopAbs_FACE,TopAbs_SHELL,TopAbs_IN,TopAbs_ON
    from OCP.TopoDS import TopoDS
    report=p['_quality_report'];maximum=report['measured_max_deviation_mm'];normal_error=0.0
    boundary=next(subshapes(shape,TopAbs_SHELL));inverse=boss_plate_placement(p).Inverted()
    patches=tilted_patches(p);axis,side,other=tilted_basis(p);center=p['boss_center_plate_mm']
    for point in p['reference_points_mm']:
        check=BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex(),boundary)
        if not check.IsDone():raise ValueError('Could not measure the tilted STEP boundary')
        maximum=max(maximum,check.Value())
    planes=cylinders=blends=0;faces=list(subshapes(shape,TopAbs_FACE))
    for fs in faces:
        face=TopoDS.Face_s(fs);s=BRepAdaptor_Surface(face);kind=s.GetType()
        planes+=kind==GeomAbs_Plane;cylinders+=kind==GeomAbs_Cylinder
        if kind==GeomAbs_BSplineSurface:
            blends+=1;u0,u1,v0,v1=BRepTools.UVBounds_s(face)
            for i in range(13):
                for j in range(13):
                    u=u0+(u1-u0)*(i+.31)/13;v=v0+(v1-v0)*(j+.57)/13
                    if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State() not in (TopAbs_IN,TopAbs_ON):continue
                    point=gp_Pnt();du=gp_Vec();dv=gp_Vec();s.D1(u,v,point,du,dv)
                    point=point.Transformed(inverse);n=du.Crossed(dv).Transformed(inverse)
                    vec=tv_sub((point.X(),point.Y(),point.Z()),center)
                    angle=atan2(tv_dot(vec,other),tv_dot(vec,side))%(2*pi)
                    patch=patches[min(3,int(angle/(pi/2)))]
                    projection=GeomAPI_ProjectPointOnSurf(point,patch)
                    if not projection.NbPoints():raise ValueError('Could not project onto the exact tilted patch')
                    maximum=max(maximum,projection.LowerDistance())
                    pu,pv=projection.LowerDistanceParameters();ref=gp_Pnt();ru=gp_Vec();rv=gp_Vec();patch.D1(pu,pv,ref,ru,rv)
                    expected=ru.Crossed(rv)
                    a=(n.X(),n.Y(),n.Z());b=(expected.X(),expected.Y(),expected.Z())
                    normal_error=max(normal_error,min(angle_degrees(a,b),angle_degrees(tv_mul(a,-1),b)))
        elif kind not in (GeomAbs_Plane,GeomAbs_Cylinder):raise ValueError('Unexpected surface in tilted boss STEP')
    if planes!=7 or cylinders!=1+len(p['holes']) or blends!=4:
        raise ValueError(f'Tilted STEP lost expected surfaces: {planes} planes, {cylinders} cylinders, {blends} rational patches')
    if maximum>p['tolerance_mm'] or normal_error>.5:raise ValueError('Tilted STEP failed deviation or normal checks')
    report.update(measured_max_deviation_mm=maximum,measured_normal_error_degrees=normal_error,
                  face_count=len(faces),analytic_faces=planes+cylinders,reconstructed_faces=blends,
                  roundtrip_validated=True,validation='Exact rational patches; sampled field and STEP checks, not a certified kernel error bound')
    return report
