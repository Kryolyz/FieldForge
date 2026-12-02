//! Exact local cylinder/plane blends, with revolved or rational-patch construction.
use crate::scene::tesselate::{
    resources::PrimitiveType,
    shapes::{BooleanOperation, CompoundShape},
};
use crate::ui::resources::{Tree, TreeNode};
use nalgebra as na;
use serde_json::{json, Value};
use tessellation::ImplicitFunction;

#[derive(Clone)]
struct Primitive {
    node: TreeNode,
    world: na::Isometry3<f64>,
}
struct Part {
    plate: Primitive,
    boss: Primitive,
    blend: f64,
    holes: Vec<Primitive>,
}
enum Geometry {
    Primitive(Primitive),
    Part(Part),
}

pub fn applies(tree: &Tree) -> bool {
    fn walk(n: &TreeNode) -> bool {
        n.primitive_type == PrimitiveType::Cuboid
            || (n.operation != BooleanOperation::None && n.children.iter().any(walk))
    }
    walk(&tree.root)
}
pub(crate) fn rigid(n: &TreeNode) -> Result<na::Isometry3<f64>, String> {
    let t = n.transform;
    let q = t.rotation.as_dquat();
    if !t.translation.is_finite()
        || !q.is_finite()
        || q.length_squared() < 1e-12
        || t.scale != bevy::prelude::Vec3::ONE
    {
        return Err(format!(
            "node {:?}: curved STEP requires a valid rigid transform",
            n.name
        ));
    }
    Ok(na::Isometry3::from_parts(
        na::Translation3::new(
            t.translation.x as f64,
            t.translation.y as f64,
            t.translation.z as f64,
        ),
        na::UnitQuaternion::new_normalize(na::Quaternion::new(q.w, q.x, q.y, q.z)),
    ))
}
fn extract(n: &TreeNode, parent: na::Isometry3<f64>) -> Result<Option<Geometry>, String> {
    let world = parent * rigid(n)?;
    let mut operands = vec![];
    match n.primitive_type {
        PrimitiveType::Cuboid|PrimitiveType::Cylinder=>operands.push(Geometry::Primitive(Primitive {node:n.clone(),world})),
        PrimitiveType::None=>(),
        _=>return Err(format!("node {:?}: boss STEP supports a box, a transverse cylinder, and separate cylindrical mounting holes",n.name)),
    }
    if n.operation != BooleanOperation::None {
        for c in &n.children {
            if let Some(g) = extract(c, world)? {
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
    if n.operation == BooleanOperation::SmoothUnion
        && operands.len() == 2
        && n.blend_radius.is_finite()
        && n.blend_radius > 0.0
    {
        let b = operands.pop().unwrap();
        let a = operands.pop().unwrap();
        if let (Geometry::Primitive(a), Geometry::Primitive(b)) = (a, b) {
            let (plate, boss) = if a.node.primitive_type == PrimitiveType::Cuboid {
                (a, b)
            } else {
                (b, a)
            };
            if plate.node.primitive_type == PrimitiveType::Cuboid
                && boss.node.primitive_type == PrimitiveType::Cylinder
            {
                return Ok(Some(Geometry::Part(Part {
                    plate,
                    boss,
                    blend: n.blend_radius,
                    holes: vec![],
                })));
            }
        }
    } else if n.operation == BooleanOperation::Difference {
        let first = operands.remove(0);
        if let Geometry::Part(mut part) = first {
            for operand in operands {
                if let Geometry::Primitive(hole) = operand {
                    if hole.node.primitive_type == PrimitiveType::Cylinder {
                        part.holes.push(hole);
                        continue;
                    }
                }
                return Err(
                    "Only separate cylindrical mounting holes may follow the boss blend".into(),
                );
            }
            return Ok(Some(Geometry::Part(part)));
        }
    }
    Err(format!("node {:?}: expected one box/cylinder smooth union, optionally followed by mounting-hole subtraction",n.name))
}
pub(crate) fn positive(v: f64, label: &str) -> Result<f64, String> {
    if !v.is_finite() || v <= 1e-6 {
        Err(format!(
            "{label} must be finite and greater than 0.000001 mm"
        ))
    } else {
        Ok(v)
    }
}

pub fn prepare(tree: &Tree, scale: f64, tolerance: f64) -> Result<Value, String> {
    if !scale.is_finite() || scale <= 0.0 || !tolerance.is_finite() || tolerance < 1e-5 {
        return Err(
            "Units must be positive and curved STEP tolerance must be at least 0.00001 mm".into(),
        );
    }
    let Some(Geometry::Part(part)) = extract(&tree.root, na::Isometry3::identity())? else {
        return Err("Boss STEP requires one cylinder/box smooth union".into());
    };
    let size = part.plate.node.dimensions.size;
    let w = positive(size[0] as f64 * scale, "Plate width")?;
    let t = positive(size[1] as f64 * scale, "Plate thickness")?;
    let d = positive(size[2] as f64 * scale, "Plate depth")?;
    let r = positive(
        part.boss.node.dimensions.cylinder_radius as f64 * scale,
        "Boss radius",
    )?;
    let bh = positive(
        part.boss.node.dimensions.cylinder_height as f64 * scale,
        "Boss height",
    )?;
    let k = positive(part.blend * scale, "Blend width")?;
    let local = part.plate.world.inverse() * part.boss.world;
    let mut direction = local.rotation * na::Vector3::y();
    if direction.y < 0.0 {
        direction = -direction;
    }
    if direction.y < 0.5 {
        return Err(
            "Boss axis must cross the plate transversely, within 60 degrees of its normal".into(),
        );
    }
    let tilted = direction.x.hypot(direction.z) > 1e-8;
    let sine = (1.0 - direction.y * direction.y).max(0.0).sqrt();
    let c = local.translation.vector * scale;
    let top = t / 2.0;
    let bottom = -top;
    let h = c.y + direction.y * bh / 2.0 - top;
    let guard = (tolerance * 4.0).max(1e-5);
    if !c.iter().all(|v| v.is_finite()) || !h.is_finite() {
        return Err("Boss placement overflows after unit conversion".into());
    }
    if r.min(k).min(t).min(h) <= guard {
        return Err("Boss features are too small for the requested tolerance".into());
    }
    let footprint_x = c.x.abs()
        + direction.x.abs() * bh / 2.0
        + r * (1.0 - direction.x * direction.x).max(0.0).sqrt()
        + k
        + guard;
    let footprint_z = c.z.abs()
        + direction.z.abs() * bh / 2.0
        + r * (1.0 - direction.z * direction.z).max(0.0).sqrt()
        + k
        + guard;
    if footprint_x >= w / 2.0 || footprint_z >= d / 2.0 {
        return Err(
            "Blend must stay clear of the plate edges; enlarge the plate or reduce/move the boss"
                .into(),
        );
    }
    let boss_bottom = c.y - direction.y * bh / 2.0;
    let boss_top = c.y + direction.y * bh / 2.0;
    if boss_bottom - r * sine <= bottom + k + guard
        || boss_bottom + r * sine >= top - k - guard
        || boss_bottom + (r + k) * sine >= top - guard
        || boss_top - (r + k) * sine <= top + k + guard
    {
        return Err("Bury the boss bottom inside the plate with blend-width clearance from both plate faces, and keep its top above the blend".into());
    }
    if part.holes.len() > 16 {
        return Err("Boss STEP supports at most 16 mounting holes".into());
    }
    let mut holes = Vec::new();
    let mut hole_geometry = Vec::<(f64, f64, f64)>::new();
    for hole in &part.holes {
        let local = part.plate.world.inverse() * hole.world;
        if (local.rotation * na::Vector3::y()).y.abs() < 1.0 - 1e-7 {
            return Err("Mounting holes must be perpendicular to the plate".into());
        }
        let hc = local.translation.vector * scale;
        let hr = positive(
            hole.node.dimensions.cylinder_radius as f64 * scale,
            "Hole radius",
        )?;
        let hh = positive(
            hole.node.dimensions.cylinder_height as f64 * scale,
            "Hole height",
        )?;
        if !hc.iter().all(|v| v.is_finite()) {
            return Err("Invalid hole placement".into());
        }
        if hc.y - hh / 2.0 >= bottom - guard || hc.y + hh / 2.0 <= top + guard {
            return Err("Mounting holes must pass fully through the plate".into());
        }
        if hc.x.abs() + hr + guard >= w / 2.0 || hc.z.abs() + hr + guard >= d / 2.0 {
            return Err("Mounting holes must stay inside the plate edges".into());
        }
        let intercept = c + direction * ((top - c.y) / direction.y);
        let blend_bound = (r + k) / direction.y + k * sine / direction.y;
        let a = c - direction * (bh / 2.0);
        let b = c + direction * (bh / 2.0);
        let ab = na::Vector2::new(b.x - a.x, b.z - a.z);
        let ap = na::Vector2::new(hc.x - a.x, hc.z - a.z);
        let fraction = if ab.norm_squared() > 1e-16 {
            (ap.dot(&ab) / ab.norm_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let clearance = (ap - ab * fraction).norm();
        if (hc.x - intercept.x).hypot(hc.z - intercept.z) <= blend_bound + hr + guard
            || clearance <= r + hr + guard
        {
            return Err("Mounting holes must stay clear of the boss and its blend".into());
        }
        if hole_geometry
            .iter()
            .any(|(x, z, r0)| (hc.x - x).hypot(hc.z - z) <= hr + r0 + guard)
        {
            return Err("Overlapping mounting holes are not supported in boss STEP".into());
        }
        hole_geometry.push((hc.x, hc.z, hr));
        holes.push(json!({"center_mm":[hc.x,hc.y,hc.z],"radius_mm":hr,"height_mm":hh}));
    }
    let q = part.plate.world.rotation.quaternion();
    let p = part.plate.world.translation.vector * scale;
    if !p.iter().all(|v| v.is_finite()) {
        return Err("Invalid plate placement".into());
    }
    // Intersect plane offset k*t^2 with cylinder offset k*(1-t)^2.
    // The cylinder's axial coordinate is solved from the plane equation.
    let field = CompoundShape::new(&tree.root).ok_or("Empty boss model")?;
    let basis_axis = if direction.x.abs() < 0.9 {
        na::Vector3::x()
    } else {
        na::Vector3::z()
    };
    let side = direction.cross(&basis_axis).normalize();
    let other = direction.cross(&side);
    let mut reference = vec![];
    let mut rings = vec![];
    let mut max_residual = 0.0_f64;
    for i in 0..=32 {
        let t = i as f64 / 32.0;
        let radius = r + k * (1.0 - t).powi(2);
        let y = top + k * t * t;
        let mut ring = vec![];
        for j in 0..=32 {
            let angle = j as f64 / 32.0 * std::f64::consts::TAU;
            let radial = side * angle.cos() + other * angle.sin();
            let axial = (y - c.y - radius * radial.y) / direction.y;
            let local = na::Point3::from((c + direction * axial + radial * radius) / scale);
            let world = part.plate.world.transform_point(&local);
            max_residual = max_residual.max(field.value(&world).abs() * scale);
            let point = [world.x * scale, world.y * scale, world.z * scale];
            if j % 4 == 0 && j < 32 {
                reference.push(point);
            }
            if i % 8 == 0 {
                ring.push(point);
            }
        }
        if !ring.is_empty() {
            rings.push(ring);
        }
    }
    if max_residual > tolerance / 100.0 {
        return Err("The proposed boss profile disagrees with the scene field; this blend configuration is unsupported".into());
    }
    Ok(
        json!({"millimetres_per_unit":scale,"root":{"name":tree.root.name,"operation":"union","children":[],"translation":[0,0,0],"rotation_xyzw":[0,0,0,1],
        "primitive":{"kind":"curved_boss","plate_size_mm":[w,t,d],"plate_center_mm":[p.x,p.y,p.z],"plate_rotation_xyzw":[q.i,q.j,q.k,q.w],
            "boss_center_xz_mm":[c.x,c.z],"boss_radius_mm":r,"boss_height_mm":h,"blend_mm":k,"holes":holes,
            "boss_center_plate_mm":[c.x,c.y,c.z],"boss_axis_plate":[direction.x,direction.y,direction.z],"boss_length_mm":bh,"tilted":tilted,
            "tolerance_mm":tolerance,"reference_points_mm":reference,"preview_rings_mm":rings,"field_residual_mm":max_residual,"field_version":1}}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;
    fn sample() -> Tree {
        let plate = TreeNode {
            primitive_type: PrimitiveType::Cuboid,
            dimensions: crate::ui::resources::Dimensions {
                size: [60., 12., 40.],
                ..default()
            },
            ..default()
        };
        let boss = TreeNode {
            primitive_type: PrimitiveType::Cylinder,
            transform: Transform::from_xyz(0., 8., 0.),
            dimensions: crate::ui::resources::Dimensions {
                cylinder_radius: 6.,
                cylinder_height: 16.,
                ..default()
            },
            ..default()
        };
        let mut t = Tree::new("Blend");
        t.root.operation = BooleanOperation::SmoothUnion;
        t.root.blend_radius = 2.;
        t.root.children = vec![plate, boss];
        t
    }
    #[test]
    fn exact_bezier_matches_full_field() {
        let p = prepare(&sample(), 1., 0.01).unwrap();
        assert!(
            p["root"]["primitive"]["field_residual_mm"]
                .as_f64()
                .unwrap()
                < 1e-10
        );
    }
    #[test]
    fn tilted_offset_intersections_match_the_complete_field() {
        let mut t = sample();
        t.root.children[1].transform.rotation = Quat::from_rotation_x(0.2);
        let packet = prepare(&t, 1.0, 0.01).unwrap();
        assert_eq!(packet["root"]["primitive"]["tilted"], true);
        assert!(
            packet["root"]["primitive"]["field_residual_mm"]
                .as_f64()
                .unwrap()
                < 1e-10
        );
    }
    #[test]
    fn rejects_edges_caps_and_near_parallel_axes() {
        let mut t = sample();
        t.root.children[1].transform.translation.x = 25.;
        assert!(prepare(&t, 1., 0.01).unwrap_err().contains("plate edges"));
        t = sample();
        t.root.children[1].transform.translation.y = 0.;
        assert!(prepare(&t, 1., 0.01).is_err());
        t = sample();
        t.root.children[1].transform.rotation = Quat::from_rotation_x(1.4);
        assert!(prepare(&t, 1., 0.01).unwrap_err().contains("transversely"));
    }
}
