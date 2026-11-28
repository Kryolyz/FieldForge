//! Authoritative field sampling for the experimental two-sphere STEP exporter.
use crate::scene::tesselate::{
    resources::PrimitiveType,
    shapes::{smooth_union, BooleanOperation},
};
use crate::ui::resources::{Tree, TreeNode};
use nalgebra as na;
use serde_json::{json, Value};

#[derive(Clone)]
struct Sphere {
    center: na::Point3<f64>,
    radius: f64,
}
enum Geometry {
    Sphere(Sphere),
    Blend(Sphere, Sphere, f64),
}

fn extract(
    node: &TreeNode,
    parent: na::Isometry3<f64>,
    scale: f64,
) -> Result<Option<Geometry>, String> {
    let t = node.transform;
    if !t.translation.is_finite()
        || !t.rotation.is_finite()
        || t.rotation.length_squared() < 1e-12
        || t.scale != bevy::prelude::Vec3::ONE
    {
        return Err(format!(
            "node {:?}: curved STEP requires a valid rigid transform",
            node.name
        ));
    }
    let q = t.rotation.as_dquat();
    let world = parent
        * na::Isometry3::from_parts(
            na::Translation3::new(
                t.translation.x as f64,
                t.translation.y as f64,
                t.translation.z as f64,
            ),
            na::UnitQuaternion::new_normalize(na::Quaternion::new(q.w, q.x, q.y, q.z)),
        );
    let mut operands = Vec::new();
    match node.primitive_type {
        PrimitiveType::Sphere => {
            let radius = node.dimensions.sphere_radius as f64 * scale;
            if !radius.is_finite() || radius <= 1e-6 { return Err(format!("node {:?}: sphere radius must exceed 0.000001 mm",node.name)); }
            operands.push(Geometry::Sphere(Sphere { center: na::Point3::from(world.translation.vector * scale), radius }));
        }
        PrimitiveType::None => (),
        _ => return Err(format!("node {:?}: experimental curved STEP currently supports a single smooth union of two spheres", node.name)),
    }
    if node.operation != BooleanOperation::None {
        for child in &node.children {
            if let Some(g) = extract(child, world, scale)? {
                operands.push(g);
            }
        }
    }
    if operands.is_empty() {
        return Ok(None);
    }
    if operands.len() == 1 {
        return Ok(operands.pop());
    }
    if operands.len() != 2
        || node.operation != BooleanOperation::SmoothUnion
        || !node.blend_radius.is_finite()
        || node.blend_radius <= 0.0
    {
        return Err(format!("node {:?}: experimental curved STEP requires exactly two sphere operands and one positive smooth union", node.name));
    }
    let b = operands.pop().unwrap();
    let a = operands.pop().unwrap();
    match (a, b) {
        (Geometry::Sphere(a), Geometry::Sphere(b)) => {
            Ok(Some(Geometry::Blend(a, b, node.blend_radius * scale)))
        }
        _ => Err(
            "Overlapping or nested SDF blends are not supported by experimental curved STEP".into(),
        ),
    }
}

struct Profile {
    a: f64,
    b: f64,
    separation: f64,
    blend: f64,
}
impl Profile {
    fn value(&self, z: f64, r: f64) -> f64 {
        smooth_union(
            z.hypot(r) - self.a,
            (z - self.separation).hypot(r) - self.b,
            self.blend,
        )
    }
    fn radius(&self, z: f64) -> Result<f64, String> {
        if self.value(z, 0.0) >= 0.0 {
            return Err("Disconnected or pinched blend cannot form a single revolved solid".into());
        }
        let mut low = 0.0;
        let mut high = self.a.max(self.b) + self.blend;
        if self.value(z, high) <= 0.0 {
            return Err("Could not bracket the blend profile".into());
        }
        for _ in 0..72 {
            let mid = (low + high) / 2.0;
            if self.value(z, mid) > 0.0 {
                high = mid;
            } else {
                low = mid;
            }
        }
        Ok((low + high) / 2.0)
    }
    fn tangent(&self, z: f64, r: f64) -> [f64; 3] {
        let la = z.hypot(r);
        let lb = (z - self.separation).hypot(r);
        let h = (0.5 + 0.5 * ((lb - self.b) - (la - self.a)) / self.blend).clamp(0.0, 1.0);
        let dr = h * r / la + (1.0 - h) * r / lb;
        let dz = h * z / la + (1.0 - h) * (z - self.separation) / lb;
        [-dz / dr, 0.0, 1.0]
    }
}

struct Samples {
    knots: Vec<[f64; 2]>,
    probes: Vec<[f64; 2]>,
    max_chord_error: f64,
}
fn refine(
    p: &Profile,
    a: [f64; 2],
    b: [f64; 2],
    tolerance: f64,
    depth: usize,
    out: &mut Samples,
) -> Result<(), String> {
    if out.knots.len() + out.probes.len() > 32000 || depth > 20 {
        return Err("Reference sampling exceeded its refinement budget".into());
    }
    let mut probes = Vec::new();
    let mut error = 0.0_f64;
    for f in [0.25, 0.5, 0.75] {
        let z = a[0] + (b[0] - a[0]) * f;
        let r = p.radius(z)?;
        error = error.max((r - (a[1] + (b[1] - a[1]) * f)).abs());
        probes.push([z, r]);
    }
    if error > tolerance / 32.0 {
        let mid = probes[1];
        refine(p, a, mid, tolerance, depth + 1, out)?;
        refine(p, mid, b, tolerance, depth + 1, out)?;
    } else {
        out.max_chord_error = out.max_chord_error.max(error);
        out.probes.extend(probes);
        out.knots.push(b);
    }
    Ok(())
}

pub fn prepare(tree: &Tree, scale: f64, tolerance: f64) -> Result<Value, String> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err("Millimetres per scene unit must be finite and positive".into());
    }
    if !tolerance.is_finite() || tolerance < 1e-5 {
        return Err("Curved STEP tolerance must be finite and at least 0.00001 mm".into());
    }
    let Some(Geometry::Blend(a, b, k)) = extract(&tree.root, na::Isometry3::identity(), scale)?
    else {
        return Err("Experimental curved STEP requires a smooth union of two spheres".into());
    };
    let vector = b.center - a.center;
    let d = vector.norm();
    let rmin = a.radius.min(b.radius);
    if !d.is_finite()
        || !a
            .center
            .coords
            .iter()
            .chain(b.center.coords.iter())
            .all(|v| v.is_finite())
        || !k.is_finite()
    {
        return Err("Curved STEP dimensions or positions overflow after unit conversion".into());
    }
    if tolerance > rmin * 0.05 {
        return Err(
            "Choose a smaller curved STEP tolerance (at most 5% of the smaller sphere radius)"
                .into(),
        );
    }
    if d <= (a.radius - b.radius).abs() + k {
        return Err("Coincident/contained spheres or a blend too large to preserve both spherical caps are unsupported".into());
    }
    if d >= a.radius + b.radius + k / 2.0 {
        return Err("Disconnected or pinched blend cannot form a single revolved solid".into());
    }
    let p = Profile {
        a: a.radius,
        b: b.radius,
        separation: d,
        blend: k,
    };
    let za = (d * d + a.radius * a.radius - (b.radius + k).powi(2)) / (2.0 * d);
    let zb = (d * d + (a.radius + k).powi(2) - b.radius * b.radius) / (2.0 * d);
    let ra = (a.radius * a.radius - za * za).max(0.0).sqrt();
    let rb = (b.radius * b.radius - (zb - d).powi(2)).max(0.0).sqrt();
    let neck_z = ((d + a.radius - b.radius) / 2.0).clamp(za, zb);
    let neck = p.radius(neck_z)?;
    if ra.min(rb).min(neck) < tolerance * 4.0 || zb - za < 1e-5 {
        return Err("Blend features are too small for the requested tolerance".into());
    }
    let mut samples = Samples {
        knots: vec![[za, ra]],
        probes: vec![],
        max_chord_error: 0.0,
    };
    // Seed several intervals so very flat blend profiles still supply enough knots.
    for i in 0..8 {
        let z0 = za + (zb - za) * i as f64 / 8.0;
        let z1 = za + (zb - za) * (i + 1) as f64 / 8.0;
        refine(
            &p,
            [z0, p.radius(z0)?],
            [z1, p.radius(z1)?],
            tolerance,
            0,
            &mut samples,
        )?;
    }
    let axis = vector / d;
    let reference_slopes: Vec<_> = samples
        .knots
        .iter()
        .map(|pnt| p.tangent(pnt[0], pnt[1])[0])
        .collect();
    let validation_slopes: Vec<_> = samples
        .probes
        .iter()
        .map(|pnt| p.tangent(pnt[0], pnt[1])[0])
        .collect();
    Ok(json!({"millimetres_per_unit":scale,"root":{
        "name":"Experimental curved sphere blend","operation":"union","translation":[0,0,0],"rotation_xyzw":[0,0,0,1],"children":[],
        "primitive":{"kind":"curved_spheres","radii_mm":[a.radius,b.radius],"separation_mm":d,"blend_mm":k,
            "origin_mm":[a.center.x,a.center.y,a.center.z],"axis":[axis.x,axis.y,axis.z],"tolerance_mm":tolerance,
            "reference_profile":samples.knots,"validation_profile":samples.probes,"reference_chord_error_mm":samples.max_chord_error,
            "reference_slopes":reference_slopes,"validation_slopes":validation_slopes,
            "endpoint_tangents":[p.tangent(za,ra),p.tangent(zb,rb)],"field_version":1}
    }}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;
    fn pair() -> Tree {
        let mut t = Tree::new("Blend");
        t.root.operation = BooleanOperation::SmoothUnion;
        t.root.blend_radius = 3.0;
        t.root.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            dimensions: crate::ui::resources::Dimensions {
                sphere_radius: 10.0,
                ..default()
            },
            ..default()
        });
        t.root.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            transform: Transform::from_xyz(15.0, 0.0, 0.0),
            dimensions: crate::ui::resources::Dimensions {
                sphere_radius: 8.0,
                ..default()
            },
            ..default()
        });
        t
    }
    #[test]
    fn sampled_profile_uses_the_actual_smooth_union_and_tangents() {
        let data = prepare(&pair(), 1.0, 0.01).unwrap();
        let primitive = &data["root"]["primitive"];
        let p = Profile {
            a: 10.0,
            b: 8.0,
            separation: 15.0,
            blend: 3.0,
        };
        for key in ["reference_profile", "validation_profile"] {
            for sample in primitive[key].as_array().unwrap() {
                let z = sample[0].as_f64().unwrap();
                let r = sample[1].as_f64().unwrap();
                assert!(p.value(z, r).abs() < 1e-10);
                let tangent = p.tangent(z, r);
                let dz = 1e-5;
                let slope = (p.radius(z + dz).unwrap() - p.radius(z - dz).unwrap()) / (2.0 * dz);
                assert!((tangent[0] - slope).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn transformed_profile_agrees_with_compound_field_evaluation() {
        use tessellation::ImplicitFunction;
        let t = Tree {
            root: TreeNode {
                name: "Parent".into(),
                transform: Transform::from_xyz(20.0, -4.0, 2.0)
                    .with_rotation(Quat::from_rotation_z(0.7)),
                children: vec![pair().root],
                ..default()
            },
        };
        let scale = 2.5;
        let data = prepare(&t, scale, 0.01).unwrap();
        let p = &data["root"]["primitive"];
        let values = |key: &str| -> na::Vector3<f64> {
            let a = p[key].as_array().unwrap();
            na::Vector3::new(
                a[0].as_f64().unwrap(),
                a[1].as_f64().unwrap(),
                a[2].as_f64().unwrap(),
            )
        };
        let origin = values("origin_mm");
        let axis = values("axis");
        let radial = axis.cross(&na::Vector3::z()).normalize();
        let field = crate::scene::tesselate::shapes::CompoundShape::new(&t.root).unwrap();
        for sample in p["validation_profile"].as_array().unwrap() {
            let z = sample[0].as_f64().unwrap();
            let r = sample[1].as_f64().unwrap();
            let point = na::Point3::from((origin + axis * z + radial * r) / scale);
            assert!(field.value(&point).abs() * scale < 1e-8);
        }
    }

    #[test]
    fn rejects_unsupported_topology_tolerance_and_nested_blends() {
        assert!(prepare(&pair(), 1.0, 1e-8).is_err());
        let mut t = pair();
        t.root.children[1].transform.translation.x = 100.;
        assert!(prepare(&t, 1., 0.01).is_err());
        t.root.children[1].transform.translation.x = 0.;
        assert!(prepare(&t, 1., 0.01).is_err());
        t = pair();
        t.root.children[1].children.push(pair().root);
        assert!(prepare(&t, 1., 0.01).is_err());
    }
}
