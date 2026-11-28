"""Experimental curved STEP helpers, embedded before step_export.py by Rust.

Field samples and endpoint tangents come from Rust's authoritative evaluator.
No SDF Boolean formula is duplicated here. Error reports are sampled, not certified.
"""
from bisect import bisect_right
from math import acos, atan2, cos, pi, sin


def profile_radius(profile, z):
    index = min(max(bisect_right(profile, z, key=lambda p:p[0]) - 1, 0), len(profile) - 2)
    a, b = profile[index], profile[index + 1]
    t = (z - a[0]) / (b[0] - a[0])
    return a[1] + (b[1] - a[1]) * t


def curved_placement(primitive):
    from OCP.gp import gp_Ax3, gp_Dir, gp_Pnt, gp_Trsf
    transform = gp_Trsf()
    transform.SetDisplacement(gp_Ax3(), gp_Ax3(gp_Pnt(*primitive["origin_mm"]), gp_Dir(*primitive["axis"])))
    return transform


def curve_parameter_at_z(curve, z):
    low, high = curve.FirstParameter(), curve.LastParameter()
    for _ in range(48):
        mid = (low + high) / 2
        if curve.Value(mid).Z() < z:
            low = mid
        else:
            high = mid
    return (low + high) / 2


def curve_at_z(curve, z):
    return curve.Value(curve_parameter_at_z(curve,z))


def angle_degrees(a, b):
    dot = sum(x*y for x, y in zip(a, b))
    length = sum(x*x for x in a)**0.5 * sum(x*x for x in b)**0.5
    if length <= 1e-15:
        raise ValueError("Degenerate tangent in curved STEP profile")
    return acos(max(-1.0, min(1.0, dot / length))) * 180 / pi


def fit_curved_profile(primitive):
    from OCP.GeomAPI import GeomAPI_Interpolate
    from OCP.TColgp import TColgp_HArray1OfPnt
    from OCP.gp import gp_Pnt, gp_Vec
    profile = primitive["reference_profile"]
    probes = profile + primitive["validation_profile"]
    tolerance = primitive["tolerance_mm"]
    reference_error = primitive["reference_chord_error_mm"]
    if len(profile) < 5 or primitive["field_version"] != 1:
        raise ValueError("Unsupported curved STEP reference data")
    count = min(9, len(profile))
    while True:
        indices = sorted(set(round(i*(len(profile)-1)/(count-1)) for i in range(count)))
        points = TColgp_HArray1OfPnt(1, len(indices))
        for i, index in enumerate(indices, 1):
            z, radius = profile[index]
            points.SetValue(i, gp_Pnt(radius, 0, z))
        interpolation = GeomAPI_Interpolate(points, False, 1e-9)
        interpolation.Load(*(gp_Vec(*t) for t in primitive["endpoint_tangents"]))
        interpolation.Perform()
        if not interpolation.IsDone():
            raise ValueError("Could not fit the curved STEP meridian")
        curve = interpolation.Curve()
        forward = max(abs(curve_at_z(curve, z).X() - radius) for z, radius in probes)
        reverse = 0.0
        previous_z = profile[0][0] - 1e-10
        valid = True
        # Independent parameter samples catch overshoot between interpolation knots.
        for i in range(2049):
            u = curve.FirstParameter() + (curve.LastParameter()-curve.FirstParameter()) * i/2048
            point = curve.Value(u)
            tangent = curve.DN(u, 1)
            if point.X() <= 0 or point.Z() < previous_z-1e-9 or tangent.Z() <= 0:
                valid = False
                break
            previous_z = point.Z()
            reverse = max(reverse, abs(point.X()-profile_radius(profile, point.Z())))
        normal_error = 0.0
        slopes=primitive["reference_slopes"]+primitive["validation_slopes"]
        for (z,_),slope in zip(probes,slopes):
            tangent=curve.DN(curve_parameter_at_z(curve,z),1)
            normal_error=max(normal_error,angle_degrees((tangent.X(),tangent.Y(),tangent.Z()),(slope,0,1)))
        tangent_error = max(angle_degrees(
            (curve.DN(u, 1).X(), curve.DN(u, 1).Y(), curve.DN(u, 1).Z()), expected)
            for u, expected in zip((curve.FirstParameter(), curve.LastParameter()), primitive["endpoint_tangents"]))
        deviation = max(forward, reverse) + reference_error
        if valid and deviation <= tolerance and tangent_error <= 0.5 and normal_error <= 0.25:
            return curve, {
                "mode": "curved_spheres_experimental", "tolerance_mm": tolerance,
                "measured_max_deviation_mm": deviation, "reference_chord_error_mm": reference_error,
                "seam_tangent_error_degrees": tangent_error, "measured_normal_error_degrees":normal_error, "fit_points": len(indices),
                "reference_samples": len(probes), "certified_bound": False,
            }
        if count >= min(513, len(profile)):
            raise ValueError("Curved STEP fit could not meet tolerance within its refinement budget")
        count = min(2*count-1, 513, len(profile))


def build_curved_spheres(primitive):
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire, BRepBuilderAPI_Transform
    from OCP.BRepLib import BRepLib
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeRevol
    from OCP.GC import GC_MakeArcOfCircle
    from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt
    from OCP.TopoDS import TopoDS
    curve, report = fit_curved_profile(primitive)
    a, b = primitive["radii_mm"]
    d = primitive["separation_mm"]
    start, end = curve.Value(curve.FirstParameter()), curve.Value(curve.LastParameter())
    bottom, top = gp_Pnt(0, 0, -a), gp_Pnt(0, 0, d+b)
    theta_a = atan2(start.X(), start.Z())
    theta_b = atan2(end.X(), end.Z()-d)
    middle_a = gp_Pnt(a*sin((pi+theta_a)/2), 0, a*cos((pi+theta_a)/2))
    middle_b = gp_Pnt(b*sin(theta_b/2), 0, d+b*cos(theta_b/2))
    first = GC_MakeArcOfCircle(bottom, middle_a, start).Value()
    last = GC_MakeArcOfCircle(end, middle_b, top).Value()
    wire = BRepBuilderAPI_MakeWire()
    for edge in (BRepBuilderAPI_MakeEdge(first).Edge(), BRepBuilderAPI_MakeEdge(curve).Edge(),
                 BRepBuilderAPI_MakeEdge(last).Edge(), BRepBuilderAPI_MakeEdge(top, bottom).Edge()):
        wire.Add(edge)
    if not wire.IsDone():
        raise ValueError("Could not join the spherical caps and blend profile")
    face = BRepBuilderAPI_MakeFace(wire.Wire(), True)
    if not face.IsDone():
        raise ValueError("Could not close the curved STEP profile")
    revolution = BRepPrimAPI_MakeRevol(face.Face(), gp_Ax1(gp_Pnt(), gp_Dir(0, 0, 1)), 2*pi, True)
    if not revolution.IsDone():
        raise ValueError("Could not revolve the curved STEP profile")
    solid = TopoDS.Solid_s(revolution.Shape())
    if not BRepLib.OrientClosedSolid_s(solid):
        raise ValueError("Could not orient the curved STEP solid")
    result = BRepBuilderAPI_Transform(solid, curved_placement(primitive), True).Shape()
    primitive["_quality_report"] = report
    return result


def validate_curved_readback(shape, primitive):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.GeomAbs import GeomAbs_Plane, GeomAbs_Sphere, GeomAbs_SurfaceOfRevolution, GeomAbs_BSplineSurface
    from OCP.gp import gp_Pnt, gp_Pnt2d
    from OCP.TopAbs import TopAbs_FACE, TopAbs_IN, TopAbs_ON, TopAbs_SHELL
    from OCP.TopoDS import TopoDS
    tolerance = primitive["tolerance_mm"]
    report = primitive["_quality_report"]
    profile = primitive["reference_profile"]
    placement = curved_placement(primitive)
    inverse = placement.Inverted()
    boundary = next(subshapes(shape, TopAbs_SHELL))
    maximum = report["measured_max_deviation_mm"]
    reference = sorted(profile + primitive["validation_profile"])
    # Test true Rust field samples against the reimported boundary, not the solid
    # interior (point-to-solid distance can be zero for an incorrect inside point).
    for z, r in reference:
        for angle in (0, pi/2):
            point = gp_Pnt(r*cos(angle), r*sin(angle), z).Transformed(placement)
            check = BRepExtrema_DistShapeShape(BRepBuilderAPI_MakeVertex(point).Vertex(), boundary)
            if not check.IsDone():
                raise ValueError("Could not measure STEP read-back deviation")
            maximum = max(maximum, check.Value())
    faces = list(subshapes(shape, TopAbs_FACE))
    if not 3 <= len(faces) <= 8:
        raise ValueError("Curved STEP produced an unexpected surface patch count")
    sphere_faces = 0
    blend_faces = 0
    a, b = primitive["radii_mm"]
    d = primitive["separation_mm"]
    for face_shape in faces:
        face = TopoDS.Face_s(face_shape)
        surface = BRepAdaptor_Surface(face)
        kind = surface.GetType()
        sphere_faces += kind == GeomAbs_Sphere
        blend_faces += kind in (GeomAbs_SurfaceOfRevolution, GeomAbs_BSplineSurface)
        if kind == GeomAbs_Plane:
            raise ValueError("Curved STEP unexpectedly contains planar replacement faces")
        u0, u1, v0, v1 = BRepTools.UVBounds_s(face)
        for i in range(25):
            for j in range(25):
                u, v = u0+(u1-u0)*i/24, v0+(v1-v0)*j/24
                if BRepClass_FaceClassifier(face, gp_Pnt2d(u, v), 1e-7).State() not in (TopAbs_IN, TopAbs_ON):
                    continue
                point = surface.Value(u, v).Transformed(inverse)
                z, radius = point.Z(), (point.X()**2+point.Y()**2)**0.5
                if z < profile[0][0]:
                    error = abs((z*z+radius*radius)**0.5-a)
                elif z > profile[-1][0]:
                    error = abs(((z-d)**2+radius*radius)**0.5-b)
                else:
                    error = abs(radius-profile_radius(profile,z))+primitive["reference_chord_error_mm"]
                maximum = max(maximum,error)
    if sphere_faces < 2 or blend_faces < 1:
        raise ValueError("Curved STEP did not preserve spherical caps and a curved blend surface")
    if maximum > tolerance:
        raise ValueError(f"STEP read-back deviation {maximum:.6g} mm exceeds requested tolerance {tolerance:.6g} mm")
    report["measured_max_deviation_mm"] = maximum
    report["face_count"] = len(faces)
    report["roundtrip_validated"] = True
    report["validation"] = "Adaptive sampled comparison in both directions; not a certified maximum bound"
    return report
