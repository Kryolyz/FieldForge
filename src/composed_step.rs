//! Composition of supported curved subtrees with ordinary solid Booleans.
use crate::{
    scene::tesselate::shapes::{BooleanOperation, CompoundShape},
    ui::resources::{Tree, TreeNode},
};
use nalgebra as na;
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use tessellation::ImplicitFunction;

fn encode(
    node: &TreeNode,
    scale: f64,
    tolerance: f64,
    count: &mut usize,
) -> Result<Option<Value>, String> {
    // Analytic subtrees can be encoded directly with their existing semantics.
    if let Ok(value) = crate::step_export::encode_node(node, scale) {
        return Ok(value);
    }
    fn occupied(node: &TreeNode) -> bool {
        node.primitive_type != crate::scene::tesselate::resources::PrimitiveType::None
            || (node.operation != BooleanOperation::None && node.children.iter().any(occupied))
    }
    let operands =
        usize::from(node.primitive_type != crate::scene::tesselate::resources::PrimitiveType::None)
            + if node.operation == BooleanOperation::None {
                0
            } else {
                node.children.iter().filter(|n| occupied(n)).count()
            };
    if node.operation.is_smooth()
        && operands > 1
        && (!node.blend_radius.is_finite() || node.blend_radius < 0.)
    {
        return Err(format!(
            "node {:?}: blend radius must be finite and non-negative",
            node.name
        ));
    }
    let active = if operands <= 1 {
        BooleanOperation::Union
    } else {
        node.effective_operation()
    };
    if active.is_smooth() {
        let tree = Tree { root: node.clone() };
        let prepared = crate::step_export::prepare_curved_family(&tree, scale, tolerance);
        let mut prepared = prepared.map_err(|error| {
            format!("node {:?}: unsupported curved subtree: {error}", node.name)
        })?;
        *count += 1;
        prepared["root"]["name"] = json!(node.name);
        return Ok(Some(prepared["root"].take()));
    }
    let mut own = node.clone();
    own.children.clear();
    own.operation = BooleanOperation::Union;
    let mut encoded = match crate::step_export::encode_node(&own, scale)? {
        Some(value) => value,
        None => crate::step_export::group_header(node, scale)?,
    };
    let mut children = vec![];
    if active != BooleanOperation::None {
        for child in &node.children {
            if let Some(child) = encode(child, scale, tolerance, count)? {
                children.push(child);
            }
        }
    }
    if encoded["primitive"].is_null() && children.is_empty() {
        return Ok(None);
    }
    encoded["operation"] = json!(match active {
        BooleanOperation::Difference => "difference",
        BooleanOperation::Intersection => "intersection",
        BooleanOperation::ExclusiveOr => "xor",
        _ => "union",
    });
    encoded["children"] = json!(children);
    Ok(Some(encoded))
}

pub fn prepare(tree: &Tree, scale: f64, tolerance: f64) -> Result<Value, String> {
    if !tolerance.is_finite() || tolerance < 1e-5 {
        return Err("Curved STEP tolerance must be finite and at least 0.00001 mm".into());
    }
    if !scale.is_finite() || scale <= 0. {
        return Err("Millimetres per scene unit must be finite and positive".into());
    }
    let mut count = 0;
    let root =
        encode(&tree.root, scale, tolerance, &mut count)?.ok_or("Add a shape before exporting")?;
    if count == 0 {
        return Err("No supported curved subtree found".into());
    }
    Ok(
        json!({"millimetres_per_unit":scale,"root":root,"composition":{"source_tree":tree,"tolerance_mm":tolerance,"curved_subtree_count":count}}),
    )
}

/// Bracket zero crossings on lattice edges, then bisect. This is a sampled
/// coverage check, not a feature-complete or certified Hausdorff bound.
fn surface_references(
    shape: &CompoundShape,
    scale: f64,
    tolerance: f64,
) -> Result<Vec<[f64; 3]>, String> {
    const N: usize = 16;
    let bounds = shape.bbox();
    let extent = bounds.max - bounds.min;
    let pad = (extent.norm() * 1e-6).max(tolerance / scale);
    let lower = bounds.min - na::Vector3::repeat(pad);
    let extent = extent + na::Vector3::repeat(pad * 2.);
    let point = |x: usize, y: usize, z: usize| {
        lower
            + extent.component_mul(&na::Vector3::new(
                x as f64 / N as f64,
                y as f64 / N as f64,
                z as f64 / N as f64,
            ))
    };
    let index = |x: usize, y: usize, z: usize| (x * (N + 1) + y) * (N + 1) + z;
    let mut values = vec![0.; (N + 1).pow(3)];
    for x in 0..=N {
        for y in 0..=N {
            for z in 0..=N {
                values[index(x, y, z)] = shape.value(&point(x, y, z));
            }
        }
    }
    let mut references = vec![];
    for x in 0..=N {
        for y in 0..=N {
            for z in 0..=N {
                for axis in 0..3 {
                    let mut next = [x, y, z];
                    if next[axis] == N {
                        continue;
                    }
                    next[axis] += 1;
                    let mut a = point(x, y, z);
                    let mut b = point(next[0], next[1], next[2]);
                    let negative = values[index(x, y, z)] < 0.;
                    if negative == (values[index(next[0], next[1], next[2])] < 0.) {
                        continue;
                    }
                    for _ in 0..36 {
                        let middle = na::center(&a, &b);
                        if (shape.value(&middle) < 0.) == negative {
                            a = middle;
                        } else {
                            b = middle;
                        }
                    }
                    let p = na::center(&a, &b);
                    references.push([p.x * scale, p.y * scale, p.z * scale]);
                }
            }
        }
    }
    if references.is_empty() {
        return Err(
            "No composed surface crossings found; reduce model extent or simplify the composition"
                .into(),
        );
    }
    Ok(references)
}

static NEXT_EXPORT: AtomicU64 = AtomicU64::new(1);
struct Staging(std::path::PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("result.step"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

pub fn write(input: &Value, output: &Path) -> Result<Option<Value>, String> {
    let tree: Tree = serde_json::from_value(input["composition"]["source_tree"].clone())
        .map_err(|e| e.to_string())?;
    let shape = CompoundShape::new(&tree.root).ok_or("Empty composed model")?;
    let scale = input["millimetres_per_unit"].as_f64().unwrap();
    let tolerance = input["composition"]["tolerance_mm"].as_f64().unwrap();
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let folder = parent.join(format!(
        ".fieldforge-step-{}-{}",
        std::process::id(),
        NEXT_EXPORT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&folder).map_err(|e| format!("Could not stage STEP export: {e}"))?;
    let staging = Staging(folder);
    let temporary = staging.0.join("result.step");
    let mut packet = input.clone();
    packet["composition"]["reference_points_mm"] =
        json!(surface_references(&shape, scale, tolerance)?);
    let mut report = crate::step_export::write_step(&packet, &temporary)?
        .ok_or("Missing composed STEP validation report")?;
    let samples = report
        .get_mut("_surface_samples")
        .and_then(Value::as_array_mut)
        .ok_or("Missing STEP surface validation samples")?;
    if samples.is_empty() {
        return Err("No imported STEP surface samples".into());
    }
    let sample_count = samples.len();
    let mut maximum = 0_f64;
    let mut normal_error = 0_f64;
    let mut residual = 0_f64;
    let h = (tolerance / scale / 100.).max(1e-7);
    let gradient = |p: na::Point3<f64>| {
        let mut g = na::Vector3::zeros();
        for i in 0..3 {
            let mut lo = p;
            let mut hi = p;
            lo[i] -= h;
            hi[i] += h;
            g[i] = (shape.value(&hi) - shape.value(&lo)) / (2. * h);
        }
        g
    };
    for sample in samples.iter() {
        let v: Vec<f64> = serde_json::from_value(sample.clone()).map_err(|e| e.to_string())?;
        if v.len() != 6 || v.iter().any(|v| !v.is_finite()) {
            return Err("Invalid imported STEP sample".into());
        }
        let point = na::Point3::new(v[0] / scale, v[1] / scale, v[2] / scale);
        let mut projected = point;
        let field_value = shape.value(&point);
        if !field_value.is_finite() {
            return Err("Non-finite source field during STEP validation".into());
        }
        residual = residual.max(field_value.abs() * scale);
        for _ in 0..12 {
            let f = shape.value(&projected);
            if f.abs() * scale < tolerance / 1000. {
                break;
            }
            let g = gradient(projected);
            if g.norm_squared() < 1e-12 {
                return Err("Degenerate field gradient during STEP validation".into());
            }
            projected -= g * (f / g.norm_squared());
            if na::distance(&point, &projected) * scale > tolerance * 2. {
                return Err("Imported STEP surface exceeds complete-field tolerance".into());
            }
        }
        if shape.value(&projected).abs() * scale > tolerance / 100. {
            return Err("Could not project imported STEP surface onto complete field".into());
        }
        maximum = maximum.max(na::distance(&point, &projected) * scale);
        let expected = gradient(point);
        let actual = na::Vector3::new(v[3], v[4], v[5]);
        if expected.iter().chain(actual.iter()).any(|v| !v.is_finite())
            || expected.norm_squared() < 1e-20
            || actual.norm_squared() < 1e-20
        {
            return Err("Undefined surface normal during complete-field STEP validation".into());
        }
        let expected = expected.normalize();
        let actual = actual.normalize();
        let angle = expected.dot(&actual).clamp(-1., 1.).acos().to_degrees();
        normal_error = normal_error.max(angle);
    }
    if maximum > tolerance || normal_error > 0.5 {
        return Err(format!("Composed STEP failed complete-field checks: {maximum:.6} mm, {normal_error:.3} degrees"));
    }
    report.as_object_mut().unwrap().remove("_surface_samples");
    let source_deviation = report["measured_max_deviation_mm"].as_f64().unwrap_or(0.);
    report["measured_max_deviation_mm"] = json!(source_deviation.max(maximum));
    report["measured_field_residual_mm"] = json!(residual);
    report["measured_normal_error_degrees"] = json!(normal_error);
    report["complete_field_samples"] = json!(sample_count);
    report["roundtrip_validated"] = json!(true);
    std::fs::rename(&temporary, output)
        .map_err(|e| format!("Could not replace STEP destination: {e}"))?;
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Vec3;
    #[test]
    fn curved_subtrees_preserve_parent_transforms_and_operation_order() {
        let d =
            crate::editor::Document::parse(include_str!("../examples/tilted-mount.fforge.json"))
                .unwrap();
        let mut tree = d.tree;
        tree.root.children.truncate(1);
        let blend = tree.root.children.remove(0);
        let mut parent = TreeNode::default();
        parent.transform.translation = Vec3::new(10., -3., 5.);
        parent.add_child(blend);
        parent.operation = BooleanOperation::Difference;
        parent.add_child(TreeNode {
            primitive_type: crate::scene::tesselate::resources::PrimitiveType::Sphere,
            ..Default::default()
        });
        tree.root = parent;
        let packet = prepare(&tree, 1., 0.01).unwrap();
        assert_eq!(packet["root"]["operation"], "difference");
        assert_eq!(packet["root"]["translation"], json!([10., -3., 5.]));
        assert_eq!(
            packet["root"]["children"][0]["primitive"]["kind"],
            "curved_boss"
        );
        let mut wrapper = TreeNode::default();
        wrapper.operation = BooleanOperation::SmoothIntersection;
        wrapper.add_child(tree.root.clone());
        let wrapped = prepare(&Tree { root: wrapper }, 1., 0.01).unwrap();
        assert_eq!(wrapped["root"]["operation"], "union");
        let (guides, hint) = crate::step_export::blend_guides(&tree, 1., 0.01).unwrap();
        assert!(!guides.is_empty() && hint.contains("before Boolean trimming"));
        let shape = CompoundShape::new(&tree.root).unwrap();
        assert!(surface_references(&shape, 1., 0.01).unwrap().len() > 100);
    }
    #[test]
    #[ignore = "requires OCP; validates Rust-side rejection after successful CAD construction"]
    fn wrong_imported_inner_surface_preserves_existing_destination() {
        let tree =
            crate::editor::Document::parse(include_str!("../examples/blended-spheres.fforge.json"))
                .unwrap()
                .tree;
        let mut packet = prepare(&tree, 1., 0.01).unwrap();
        // Insert a hidden cavity only into the CAD packet, leaving the complete
        // authoritative source field unchanged. Outer reference probes still pass.
        packet["root"]["operation"] = json!("difference");
        packet["root"]["children"] = json!([{"name":"wrong cavity","primitive":{"kind":"sphere","radius":0.5},"translation":[0,0,0],"rotation_xyzw":[0,0,0,1],"operation":"union","children":[]}]);
        let path =
            std::env::temp_dir().join(format!("fieldforge-reject-{}.step", std::process::id()));
        std::fs::write(&path, b"preserve destination").unwrap();
        let error = write(&packet, &path).unwrap_err();
        assert!(error.contains("complete-field tolerance"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"preserve destination");
        std::fs::remove_file(path).unwrap();
    }
}
