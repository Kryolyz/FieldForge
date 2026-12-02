"""Exact quadratic meridians for perpendicular polynomial smooth subtraction."""

def rounded_hole_curves(p):
    from OCP.Geom import Geom_BezierCurve
    from OCP.TColgp import TColgp_Array1OfPnt
    from OCP.gp import gp_Pnt
    r,k=p['hole_radius_mm'],p['blend_mm'];bottom=-p['plate_size_mm'][1]/2;top=-bottom
    result=[]
    for controls in [((r+k,0,bottom),(r,0,bottom),(r,0,bottom+k)),((r,0,top-k),(r,0,top),(r+k,0,top))]:
        poles=TColgp_Array1OfPnt(1,3)
        for i,v in enumerate(controls,1):poles.SetValue(i,gp_Pnt(*v))
        result.append(Geom_BezierCurve(poles))
    return result

def build_rounded_hole(p):
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge,BRepBuilderAPI_MakeFace,BRepBuilderAPI_MakeWire,BRepBuilderAPI_Transform
    from OCP.BRepLib import BRepLib
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeRevol
    from OCP.gp import gp_Ax1,gp_Ax3,gp_Dir,gp_Pnt,gp_Trsf
    from OCP.TopoDS import TopoDS
    r,k=p['hole_radius_mm'],p['blend_mm'];w,thickness,d=p['plate_size_mm'];x,z=p['hole_center_xz_mm']
    lower,upper=rounded_hole_curves(p);bottom=-thickness/2;top=-bottom
    start=gp_Pnt(0,0,bottom-k);lo=gp_Pnt(r+k,0,bottom-k);hi=gp_Pnt(r+k,0,top+k);end=gp_Pnt(0,0,top+k)
    wire=BRepBuilderAPI_MakeWire()
    edges=[BRepBuilderAPI_MakeEdge(start,lo).Edge(),BRepBuilderAPI_MakeEdge(lo,lower.Value(0)).Edge(),BRepBuilderAPI_MakeEdge(lower).Edge(),
        BRepBuilderAPI_MakeEdge(lower.Value(1),upper.Value(0)).Edge(),BRepBuilderAPI_MakeEdge(upper).Edge(),BRepBuilderAPI_MakeEdge(upper.Value(1),hi).Edge(),
        BRepBuilderAPI_MakeEdge(hi,end).Edge(),BRepBuilderAPI_MakeEdge(end,start).Edge()]
    for edge in edges:wire.Add(edge)
    if not wire.IsDone():raise ValueError('Could not join rounded-hole cutter profile')
    face=BRepBuilderAPI_MakeFace(wire.Wire(),True)
    if not face.IsDone():raise ValueError('Could not close rounded-hole cutter profile')
    revolve=BRepPrimAPI_MakeRevol(face.Face(),gp_Ax1(gp_Pnt(),gp_Dir(0,0,1)),2*pi,True)
    if not revolve.IsDone():raise ValueError('Could not revolve rounded-hole cutter profile')
    cutter=TopoDS.Solid_s(revolve.Shape())
    if not BRepLib.OrientClosedSolid_s(cutter):raise ValueError('Rounded-hole cutter did not form an oriented solid')
    transform=gp_Trsf();transform.SetDisplacement(gp_Ax3(),gp_Ax3(gp_Pnt(x,0,z),gp_Dir(0,1,0)))
    cutter=BRepBuilderAPI_Transform(cutter,transform,True).Shape()
    plate=primitive_shape({'kind':'cuboid','dimensions':[w,thickness,d]},1)
    result=combine(plate,cutter,'difference','Rounded through-hole')
    if result is None:raise ValueError('Rounded through-hole removed the complete plate')
    result=BRepBuilderAPI_Transform(result,boss_plate_placement(p),True).Shape()
    p['_quality_report']=dict(mode='rounded_hole_experimental',representation='exact_quadratic_bezier_subtraction',tolerance_mm=p['tolerance_mm'],
        measured_max_deviation_mm=p['field_residual_mm'],reference_chord_error_mm=0.,fit_points=0,profile_control_points=6,generated_patch_count=2,rounded_rims=2,
        reference_samples=len(p['reference_points_mm']),analytic_profile=True,certified_bound=False)
    return result

def validate_rounded_hole_readback(shape,p):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.GeomAPI import GeomAPI_ProjectPointOnCurve
    from OCP.GeomAbs import GeomAbs_Plane,GeomAbs_Cylinder,GeomAbs_SurfaceOfRevolution,GeomAbs_BSplineSurface
    from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Vec
    from OCP.TopAbs import TopAbs_FACE,TopAbs_SHELL,TopAbs_IN,TopAbs_REVERSED
    from OCP.TopoDS import TopoDS
    report=p['_quality_report'];maximum=report['measured_max_deviation_mm'];normal_error=0.
    shell=next(subshapes(shape,TopAbs_SHELL));inverse=boss_plate_placement(p).Inverted();curves=rounded_hole_curves(p)
    for point in p['reference_points_mm']:
        distance=BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex(),shell)
        if not distance.IsDone():raise ValueError('Could not measure rounded-hole STEP boundary')
        maximum=max(maximum,distance.Value())
    planes=cylinders=blends=0;faces=list(subshapes(shape,TopAbs_FACE));x,z=p['hole_center_xz_mm']
    for fs in faces:
        face=TopoDS.Face_s(fs);surface=BRepAdaptor_Surface(face);kind=surface.GetType()
        planes+=kind==GeomAbs_Plane;cylinders+=kind==GeomAbs_Cylinder
        if kind in (GeomAbs_SurfaceOfRevolution,GeomAbs_BSplineSurface):
            blends+=1;u0,u1,v0,v1=BRepTools.UVBounds_s(face)
            for i in range(19):
                for j in range(19):
                    u=u0+(u1-u0)*(i+.31)/19;v=v0+(v1-v0)*(j+.57)/19
                    if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State()!=TopAbs_IN:continue
                    point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
                    local=point.Transformed(inverse);dx,dz=local.X()-x,local.Z()-z;radius=(dx*dx+dz*dz)**.5
                    curve=curves[0 if local.Y()<0 else 1]
                    projection=GeomAPI_ProjectPointOnCurve(gp_Pnt(radius,0,local.Y()),curve)
                    if not projection.NbPoints():raise ValueError('Could not project rounded rim onto its exact meridian')
                    maximum=max(maximum,projection.LowerDistance());tangent=curve.DN(projection.LowerDistanceParameter(),1)
                    expected=(-tangent.Z()*dx/radius,tangent.X(),-tangent.Z()*dz/radius)
                    normal=du.Crossed(dv).Transformed(inverse)
                    if face.Orientation()==TopAbs_REVERSED:normal.Reverse()
                    normal_error=max(normal_error,angle_degrees((normal.X(),normal.Y(),normal.Z()),expected))
        elif kind not in (GeomAbs_Plane,GeomAbs_Cylinder):raise ValueError('Unexpected rounded-hole replacement surface')
    if (planes,cylinders,blends)!=(6,1,2):raise ValueError(f'Rounded-hole STEP lost expected surfaces: {planes} planes, {cylinders} cylinders, {blends} curved rims')
    if maximum>p['tolerance_mm'] or normal_error>.5:raise ValueError('Rounded-hole STEP failed deviation or normal checks')
    w,thickness,d=p['plate_size_mm'];r,k=p['hole_radius_mm'],p['blend_mm']
    expected_volume=w*thickness*d-pi*r*r*thickness-2*pi*(r*k*k/3+k**3/15)
    measured_volume=volume(shape)
    if not isclose(measured_volume,expected_volume,rel_tol=1e-8,abs_tol=1e-9):raise ValueError('Rounded-hole STEP disagrees with the exact removed-volume integral')
    report.update(expected_construction_volume_mm3=expected_volume,measured_construction_volume_mm3=measured_volume,
        measured_max_deviation_mm=maximum,measured_normal_error_degrees=normal_error,face_count=len(faces),analytic_faces=7,reconstructed_faces=2,
        roundtrip_validated=True,validation='Exact quadratic meridians; sampled source-field, curve, normal, and STEP checks; not a certified maximum bound')
    return report
