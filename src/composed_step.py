"""Read-back probes for composed CAD solids; field evaluation stays in Rust."""

def validate_composed_readback(shape, scene):
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
    from OCP.BRepClass import BRepClass_FaceClassifier
    from OCP.BRepExtrema import BRepExtrema_DistShapeShape
    from OCP.BRepTools import BRepTools
    from OCP.gp import gp_Pnt, gp_Pnt2d, gp_Vec
    from OCP.TopAbs import TopAbs_FACE, TopAbs_SHELL, TopAbs_IN, TopAbs_REVERSED
    from OCP.TopoDS import TopoDS
    boundaries=list(subshapes(shape,TopAbs_SHELL))
    maximum=0.0
    for point in scene['composition']['reference_points_mm']:
        vertex=BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
        distances=[]
        for boundary in boundaries:
            check=BRepExtrema_DistShapeShape(vertex,boundary)
            if not check.IsDone():raise ValueError('Could not measure composed STEP boundary')
            distances.append(check.Value())
        maximum=max(maximum,min(distances))
    tolerance=scene['composition']['tolerance_mm']
    if maximum>tolerance:raise ValueError(f'Complete source field to STEP deviation {maximum:.6g} mm exceeds {tolerance:.6g} mm')
    samples=[];faces=list(subshapes(shape,TopAbs_FACE))
    if len(faces)>512:raise ValueError('Composed STEP exceeds the 512-face validation budget')
    for fs in faces:
        face=TopoDS.Face_s(fs);surface=BRepAdaptor_Surface(face)
        u0,u1,v0,v1=BRepTools.UVBounds_s(face)
        accepted=0
        for i in range(17):
            for j in range(17):
                u=u0+(u1-u0)*(i+.31)/17;v=v0+(v1-v0)*(j+.57)/17
                if BRepClass_FaceClassifier(face,gp_Pnt2d(u,v),1e-7).State()!=TopAbs_IN:continue
                p=gp_Pnt();du=gp_Vec();dv=gp_Vec();surface.D1(u,v,p,du,dv)
                n=du.Crossed(dv)
                if n.SquareMagnitude()<1e-20:continue
                n.Normalize()
                if face.Orientation()==TopAbs_REVERSED:n.Reverse()
                samples.append([p.X(),p.Y(),p.Z(),n.X(),n.Y(),n.Z()]);accepted+=1
        if not accepted:raise ValueError('A trimmed face has no validation probes; simplify the composition')
    reports=[]
    def collect(node):
        p=node['primitive']
        if p and p['kind'].startswith('curved_'):
            report=dict(p['_quality_report']);report.pop('roundtrip_validated',None)
            report['subtree_validated_before_trimming']=True;reports.append(report)
        for child in node['children']:collect(child)
    collect(scene['root'])
    return dict(mode='composed_curved_experimental',representation='composed_curved_brep',
        tolerance_mm=tolerance,measured_max_deviation_mm=maximum,face_count=len(faces),
        curved_subtrees=reports,curved_subtree_count=len(reports),reference_samples=len(scene['composition']['reference_points_mm']),
        roundtrip_validated=False,certified_bound=False,
        validation='Sampled source-boundary distances and imported surfaces checked against complete Rust field; not a certified maximum bound',
        _surface_samples=samples)
