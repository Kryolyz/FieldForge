"""Exact local cylinder/plane smooth-union profile and validated CAD assembly."""


def boss_curve(primitive):
    from OCP.Geom import Geom_BezierCurve
    from OCP.TColgp import TColgp_Array1OfPnt
    from OCP.gp import gp_Pnt
    r, k = primitive["boss_radius_mm"], primitive["blend_mm"]
    poles = TColgp_Array1OfPnt(1, 3)
    for i, point in enumerate(((r+k,0,0), (r,0,0), (r,0,k)), 1):
        poles.SetValue(i, gp_Pnt(*point))
    return Geom_BezierCurve(poles)


def boss_plate_placement(p):
    from OCP.gp import gp_Quaternion, gp_Trsf, gp_Vec
    tr = gp_Trsf()
    tr.SetRotation(gp_Quaternion(*p["plate_rotation_xyzw"]))
    tr.SetTranslationPart(gp_Vec(*p["plate_center_mm"]))
    return tr


def build_curved_boss(p):
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire, BRepBuilderAPI_Transform
    from OCP.BRepLib import BRepLib
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeRevol
    from OCP.gp import gp_Ax1, gp_Ax3, gp_Dir, gp_Pnt, gp_Trsf
    from OCP.TopoDS import TopoDS
    if p.get("tilted"):
        boss=tilted_boss_solid(p)
        w,thickness,depth=p["plate_size_mm"]
    else:
        r, k, h = p["boss_radius_mm"], p["blend_mm"], p["boss_height_mm"]
        w, thickness, depth = p["plate_size_mm"]
        x, z = p["boss_center_xz_mm"]
        curve = boss_curve(p)
        wire = BRepBuilderAPI_MakeWire()
        origin, outside, upper, axis_top = gp_Pnt(), gp_Pnt(r+k,0,0), gp_Pnt(r,0,h), gp_Pnt(0,0,h)
        for edge in (BRepBuilderAPI_MakeEdge(origin,outside).Edge(), BRepBuilderAPI_MakeEdge(curve).Edge(),
                     BRepBuilderAPI_MakeEdge(curve.Value(1),upper).Edge(),
                     BRepBuilderAPI_MakeEdge(upper,axis_top).Edge(), BRepBuilderAPI_MakeEdge(axis_top,origin).Edge()):
            wire.Add(edge)
        if not wire.IsDone():
            raise ValueError("Could not join the boss profile")
        face = BRepBuilderAPI_MakeFace(wire.Wire(),True)
        if not face.IsDone():
            raise ValueError("Could not close the boss profile")
        revolve = BRepPrimAPI_MakeRevol(face.Face(), gp_Ax1(gp_Pnt(),gp_Dir(0,0,1)),2*pi,True)
        if not revolve.IsDone():
            raise ValueError("Could not revolve the exact boss profile")
        solid = TopoDS.Solid_s(revolve.Shape())
        if not BRepLib.OrientClosedSolid_s(solid):
            raise ValueError("Boss profile did not form a closed oriented solid")
        tr = gp_Trsf()
        tr.SetDisplacement(gp_Ax3(),gp_Ax3(gp_Pnt(x,thickness/2,z),gp_Dir(0,1,0)))
        boss = BRepBuilderAPI_Transform(solid,tr,True).Shape()
    plate = primitive_shape({"kind":"cuboid","dimensions":[w,thickness,depth]},1)
    result = combine(plate,boss,"union","Boss/plate boundary join")
    for i,hole in enumerate(p["holes"]):
        cutter = primitive_shape({"kind":"cylinder","radius":hole["radius_mm"],"height":hole["height_mm"]},1)
        tr = gp_Trsf()
        tr.SetTranslationPart(gp_Vec(*hole["center_mm"]))
        cutter = BRepBuilderAPI_Transform(cutter,tr,True).Shape()
        result = combine(result,cutter,"difference",f"Mounting hole {i+1}")
    result = BRepBuilderAPI_Transform(result,boss_plate_placement(p),True).Shape()
    p["_quality_report"] = {
        "mode":"curved_boss_experimental", "representation":"exact_biquadratic_rational_patches" if p.get("tilted") else "exact_quadratic_bezier_revolution",
        "tolerance_mm":p["tolerance_mm"], "measured_max_deviation_mm":p["field_residual_mm"],
        "reference_chord_error_mm":0.0,
        "seam_tangent_error_degrees":p.get('_seam_checks',{}).get('seam_tangent_error_degrees',0.0),
        "measured_seam_gap_mm":p.get('_seam_checks',{}).get('measured_seam_gap_mm',0.0),
        "fit_points":0, "profile_control_points":0 if p.get("tilted") else 3,
        "surface_control_points":36 if p.get("tilted") else 0,"generated_patch_count":4 if p.get("tilted") else 1, "reference_samples":len(p["reference_points_mm"]),
        "certified_bound":False, "analytic_profile":True, "hole_count":len(p["holes"]),
    }
    return result


def validate_boss_readback(shape,p):
    if p.get("tilted"):
        return validate_tilted_readback(shape,p)
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.GeomAPI import GeomAPI_ProjectPointOnCurve
    from OCP.GeomAbs import GeomAbs_Plane, GeomAbs_Cylinder, GeomAbs_SurfaceOfRevolution, GeomAbs_BSplineSurface
    from OCP.gp import gp_Pnt,gp_Pnt2d,gp_Vec
    from OCP.TopAbs import TopAbs_FACE,TopAbs_SHELL,TopAbs_IN,TopAbs_ON
    from OCP.TopoDS import TopoDS
    shell=next(subshapes(shape,TopAbs_SHELL))
    report=p["_quality_report"]
    maximum=report["measured_max_deviation_mm"]
    for point in p["reference_points_mm"]:
        distance=BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex(),shell)
        if not distance.IsDone():
            raise ValueError("Could not measure the boss STEP boundary")
        maximum=max(maximum,distance.Value())
    inverse=boss_plate_placement(p).Inverted()
    curve=boss_curve(p)
    planes=cylinders=blends=0
    normal_error=0.0
    x,z=p["boss_center_xz_mm"]
    top=p["plate_size_mm"][1]/2
    faces=list(subshapes(shape,TopAbs_FACE))
    for fs in faces:
        face=TopoDS.Face_s(fs);surface=BRepAdaptor_Surface(face)
        kind=surface.GetType()
        planes+=kind==GeomAbs_Plane
        cylinders+=kind==GeomAbs_Cylinder
        if kind in (GeomAbs_SurfaceOfRevolution,GeomAbs_BSplineSurface):
            blends+=1
            u0,u1,v0,v1=BRepTools.UVBounds_s(face)
            for i in range(25):
                for j in range(25):
                    u=u0+(u1-u0)*(i+.31)/25;v=v0+(v1-v0)*(j+.57)/25
                    if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State() not in (TopAbs_IN,TopAbs_ON):
                        continue
                    point=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,point,du,dv)
                    local=point.Transformed(inverse)
                    dx,dz=local.X()-x,local.Z()-z
                    radius=(dx*dx+dz*dz)**.5
                    check=GeomAPI_ProjectPointOnCurve(gp_Pnt(radius,0,local.Y()-top),curve)
                    if not check.NbPoints():
                        raise ValueError("Could not compare the imported blend with its exact profile")
                    maximum=max(maximum,check.LowerDistance())
                    tangent=curve.DN(check.LowerDistanceParameter(),1)
                    expected=(tangent.Z()*dx/radius,-tangent.X(),tangent.Z()*dz/radius)
                    normal=du.Crossed(dv).Transformed(inverse)
                    normal_error=max(normal_error,min(angle_degrees((normal.X(),normal.Y(),normal.Z()),expected),angle_degrees((-normal.X(),-normal.Y(),-normal.Z()),expected)))
        elif kind not in (GeomAbs_Plane,GeomAbs_Cylinder):
            raise ValueError("Unexpected replacement surface in boss STEP")
    if planes!=7 or cylinders!=1+len(p["holes"]) or blends!=1:
        raise ValueError(f"Boss STEP did not preserve expected analytic faces and one blend: {planes} planes, {cylinders} cylinders, {blends} blends")
    if maximum>p["tolerance_mm"] or normal_error>0.5:
        raise ValueError("Boss STEP read-back failed surface deviation or normal checks")
    report.update(measured_max_deviation_mm=maximum,measured_normal_error_degrees=normal_error,
                  face_count=len(faces),analytic_faces=planes+cylinders,reconstructed_faces=blends,
                  roundtrip_validated=True,validation="Exact profile; sampled field and CAD read-back checks, not a certified kernel error bound")
    return report
