//! Exact perpendicular cylinder/plane smooth subtraction, rounded on both rims.
use crate::{
    scene::tesselate::{
        resources::PrimitiveType,
        shapes::{BooleanOperation, CompoundShape},
    },
    ui::resources::{Tree, TreeNode},
};
use nalgebra as na;
use serde_json::{json, Value};
use tessellation::ImplicitFunction;

enum Geometry {
    Primitive(TreeNode, na::Isometry3<f64>),
    Hole {
        plate: TreeNode,
        plate_pose: na::Isometry3<f64>,
        cutter: TreeNode,
        cutter_pose: na::Isometry3<f64>,
        blend: f64,
    },
}
pub fn applies(tree: &Tree) -> bool {
    fn walk(n: &TreeNode) -> bool {
        n.effective_operation() == BooleanOperation::SmoothDifference
            || (n.operation != BooleanOperation::None && n.children.iter().any(walk))
    }
    walk(&tree.root)
}
fn extract(n: &TreeNode, parent: na::Isometry3<f64>) -> Result<Option<Geometry>, String> {
    let pose = parent * crate::boss_step::rigid(n)?;
    let mut operands = vec![];
    match n.primitive_type {
        PrimitiveType::None => (),
        PrimitiveType::Cuboid | PrimitiveType::Cylinder => {
            operands.push(Geometry::Primitive(n.clone(), pose))
        }
        _ => {
            return Err("Rounded-hole STEP requires a box followed by a cylindrical cutter".into())
        }
    }
    if n.operation != BooleanOperation::None {
        for child in &n.children {
            if let Some(g) = extract(child, pose)? {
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
    if n.effective_operation() == BooleanOperation::SmoothDifference && operands.len() == 2 {
        let b = operands.pop().unwrap();
        let a = operands.pop().unwrap();
        if let (Geometry::Primitive(plate, plate_pose), Geometry::Primitive(cutter, cutter_pose)) =
            (a, b)
        {
            if plate.primitive_type == PrimitiveType::Cuboid
                && cutter.primitive_type == PrimitiveType::Cylinder
            {
                return Ok(Some(Geometry::Hole {
                    plate,
                    plate_pose,
                    cutter,
                    cutter_pose,
                    blend: n.blend_radius,
                }));
            }
        }
    }
    Err("Rounded-hole STEP requires exactly one box minus one cylinder under SmoothDifference, in that order".into())
}
pub fn prepare(tree: &Tree, scale: f64, tolerance: f64) -> Result<Value, String> {
    if !scale.is_finite() || scale <= 0. || !tolerance.is_finite() || tolerance < 1e-5 {
        return Err(
            "Units must be positive and curved STEP tolerance must be at least 0.00001 mm".into(),
        );
    }
    let Some(Geometry::Hole {
        plate,
        plate_pose,
        cutter,
        cutter_pose,
        blend,
    }) = extract(&tree.root, na::Isometry3::identity())?
    else {
        return Err("Rounded-hole STEP requires one active smooth subtraction".into());
    };
    let size = plate.dimensions.size;
    let positive = crate::boss_step::positive;
    let w = positive(size[0] as f64 * scale, "Plate width")?;
    let thickness = positive(size[1] as f64 * scale, "Plate thickness")?;
    let depth = positive(size[2] as f64 * scale, "Plate depth")?;
    let radius = positive(
        cutter.dimensions.cylinder_radius as f64 * scale,
        "Hole radius",
    )?;
    let length = positive(
        cutter.dimensions.cylinder_height as f64 * scale,
        "Cutter length",
    )?;
    let k = positive(blend * scale, "Blend width")?;
    let local = plate_pose.inverse() * cutter_pose;
    let axis = local.rotation * na::Vector3::y();
    if axis.x.hypot(axis.z) > 1e-7 {
        return Err("Rounded-hole cutter must be perpendicular to the plate; tilted smooth subtraction is not supported yet".into());
    }
    let c = local.translation.vector * scale;
    let guard = (tolerance * 4.).max(1e-5);
    if c.iter().any(|v| !v.is_finite()) {
        return Err("Invalid rounded-hole placement".into());
    }
    if radius.min(k) <= guard || thickness - 2. * k <= guard {
        return Err("Rounded rims must stay separated: plate thickness must exceed twice the blend width, with tolerance clearance".into());
    }
    if c.x.abs() + radius + k + guard >= w / 2. || c.z.abs() + radius + k + guard >= depth / 2. {
        return Err("Rounded hole must stay clear of the plate edges; enlarge the plate or reduce/move the hole".into());
    }
    if c.y - length / 2. >= -thickness / 2. - k - guard
        || c.y + length / 2. <= thickness / 2. + k + guard
    {
        return Err("Rounded-hole cutter must pass fully through both plate faces with blend-width clearance; blind recesses are not supported yet".into());
    }
    let field = CompoundShape::new(&tree.root).ok_or("Empty rounded-hole model")?;
    let mut points = vec![];
    let mut rings = vec![];
    let mut residual = 0_f64;
    // a=-k*t², -b=-k*(1-t)². Top/bottom rims mirror around the plate midplane.
    for sign in [-1., 1.] {
        for i in 0..=32 {
            let t = i as f64 / 32.;
            let r = radius + k * (1. - t).powi(2);
            let y = sign * (thickness / 2. - k * t * t);
            let mut ring = vec![];
            for j in 0..=32 {
                let a = j as f64 / 32. * std::f64::consts::TAU;
                let p = plate_pose.transform_point(&na::Point3::new(
                    (c.x + r * a.cos()) / scale,
                    y / scale,
                    (c.z + r * a.sin()) / scale,
                ));
                residual = residual.max(field.value(&p).abs() * scale);
                let p = [p.x * scale, p.y * scale, p.z * scale];
                if j < 32 && j % 4 == 0 {
                    points.push(p);
                }
                if i % 8 == 0 {
                    ring.push(p);
                }
            }
            if !ring.is_empty() {
                rings.push(ring);
            }
        }
    }
    if residual > tolerance / 100. {
        return Err("Rounded-hole construction disagrees with the complete source field".into());
    }
    let p = plate_pose.translation.vector * scale;
    let q = plate_pose.rotation.quaternion();
    if p.iter().any(|v| !v.is_finite()) {
        return Err("Invalid plate placement".into());
    }
    Ok(
        json!({"millimetres_per_unit":scale,"root":{"name":tree.root.name,"operation":"union","children":[],"translation":[0,0,0],"rotation_xyzw":[0,0,0,1],
        "primitive":{"kind":"curved_rounded_hole","plate_size_mm":[w,thickness,depth],"plate_center_mm":[p.x,p.y,p.z],"plate_rotation_xyzw":[q.i,q.j,q.k,q.w],
        "hole_center_xz_mm":[c.x,c.z],"hole_radius_mm":radius,"blend_mm":k,"tolerance_mm":tolerance,"reference_points_mm":points,"preview_rings_mm":rings,"field_residual_mm":residual,"field_version":1}}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;
    fn sample() -> Tree {
        let mut tree = Tree::new("Rounded hole");
        tree.root.operation = BooleanOperation::SmoothDifference;
        tree.root.blend_radius = 2.;
        tree.root.children = vec![
            TreeNode {
                primitive_type: PrimitiveType::Cuboid,
                dimensions: crate::ui::resources::Dimensions {
                    size: [60., 12., 40.],
                    ..default()
                },
                ..default()
            },
            TreeNode {
                primitive_type: PrimitiveType::Cylinder,
                dimensions: crate::ui::resources::Dimensions {
                    cylinder_radius: 6.,
                    cylinder_height: 24.,
                    ..default()
                },
                ..default()
            },
        ];
        tree
    }
    #[test]
    fn exact_rims_match_field_and_follow_rigid_parent_frames() {
        let mut tree = sample();
        tree.root.transform = Transform::from_xyz(3., -4., 5.).with_rotation(Quat::from_euler(
            EulerRot::XYZ,
            0.3,
            -0.5,
            0.7,
        ));
        let packet = prepare(&tree, 2.5, 0.01).unwrap();
        assert!(
            packet["root"]["primitive"]["field_residual_mm"]
                .as_f64()
                .unwrap()
                < 1e-8
        );
        assert_eq!(
            packet["root"]["primitive"]["preview_rings_mm"]
                .as_array()
                .unwrap()
                .len(),
            10
        );
        tree.root.children[1].transform.rotation = Quat::from_xyzw(1., 0., 0., 0.);
        assert!(prepare(&tree, 1., 0.01).is_ok());
        tree.root.children[1].transform.rotation = Quat::from_rotation_x(std::f32::consts::PI);
        assert!(prepare(&tree, 1., 0.01).is_ok());
        let (guides, hint) = crate::step_export::blend_guides(&tree, 1., 0.01).unwrap();
        assert_eq!(guides.len(), 10);
        assert!(hint.contains("rounded rims"));
    }
    #[test]
    fn rejects_tilt_edges_overlapping_rims_and_buried_cutter_caps() {
        let mut tree = sample();
        tree.root.children[1].transform.rotation = Quat::from_rotation_z(0.1);
        assert!(prepare(&tree, 1., 0.01)
            .unwrap_err()
            .contains("perpendicular"));
        tree = sample();
        tree.root.children[1].transform.translation.x = 23.;
        assert!(prepare(&tree, 1., 0.01)
            .unwrap_err()
            .contains("plate edges"));
        tree = sample();
        tree.root.blend_radius = 6.;
        assert!(prepare(&tree, 1., 0.01).unwrap_err().contains("separated"));
        tree = sample();
        tree.root.children[1].dimensions.cylinder_height = 12.;
        assert!(prepare(&tree, 1., 0.01)
            .unwrap_err()
            .contains("fully through"));
        tree = sample();
        tree.root.children.reverse();
        assert!(prepare(&tree, 1., 0.01)
            .unwrap_err()
            .contains("in that order"));
    }
}
