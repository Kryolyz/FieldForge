use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use bevy::prelude::{Quat, Transform, Vec3};
use serde_json::{json, Value};

use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::shapes::BooleanOperation;
use crate::ui::resources::{Tree, TreeNode};

pub fn run_curved_project_export(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let usage =
        "usage: fieldforge --export-curved-step <project.fforge.json> <output.step> <tolerance-mm>";
    let project = args.next().ok_or(usage)?;
    let output = args.next().ok_or(usage)?;
    let tolerance = args
        .next()
        .and_then(|v| v.to_str()?.parse::<f64>().ok())
        .ok_or(usage)?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    if std::fs::metadata(&project)
        .map_err(|e| e.to_string())?
        .len()
        > 10_000_000
    {
        return Err("Project exceeds 10 MB".into());
    }
    let document = crate::editor::Document::parse(
        &std::fs::read_to_string(&project).map_err(|e| e.to_string())?,
    )?;
    let report = PreparedStep::curved(
        &document.tree,
        document.millimetres_per_unit as f64,
        tolerance,
    )?
    .write_with_report(Path::new(&output))?;
    println!("Wrote {}", Path::new(&output).display());
    if let Some(report) = report {
        println!("FIELDFORGE_STEP_REPORT={report}");
    } else {
        println!("Exported analytically; no active blend required approximation.");
    }
    Ok(())
}

/// Construction guides for the geometry this export mode reconstructs.
pub fn blend_guides(
    tree: &Tree,
    scale: f64,
    tolerance: f64,
) -> Result<(Vec<Vec<Vec3>>, String), String> {
    let prepared = PreparedStep::curved(tree, scale, tolerance)?;
    fn vector(value: &Value) -> Vec3 {
        Vec3::new(
            value[0].as_f64().unwrap_or(0.) as f32,
            value[1].as_f64().unwrap_or(0.) as f32,
            value[2].as_f64().unwrap_or(0.) as f32,
        )
    }
    fn collect(
        node: &Value,
        parent: Transform,
        scale: f32,
        guides: &mut Vec<Vec<Vec3>>,
        labels: &mut Vec<&'static str>,
    ) {
        let q = &node["rotation_xyzw"];
        let local = Transform::from_translation(vector(&node["translation"])).with_rotation(
            Quat::from_xyzw(
                q[0].as_f64().unwrap() as f32,
                q[1].as_f64().unwrap() as f32,
                q[2].as_f64().unwrap() as f32,
                q[3].as_f64().unwrap() as f32,
            )
            .normalize(),
        );
        let world = parent.mul_transform(local);
        let p = &node["primitive"];
        if p["kind"] == "curved_boss" || p["kind"] == "curved_rounded_hole" {
            for ring in p["preview_rings_mm"].as_array().unwrap() {
                guides.push(
                    ring.as_array()
                        .unwrap()
                        .iter()
                        .map(|p| world.transform_point(vector(p) / scale))
                        .collect(),
                );
            }
            labels.push(if p["kind"] == "curved_rounded_hole" {
                "Exact quadratic rounded rims"
            } else if p["tilted"] == true {
                "Exact rational blend patches"
            } else {
                "Exact Bézier blend"
            });
        } else if p["kind"] == "curved_spheres" {
            let axis = vector(&p["axis"]).normalize();
            let origin = vector(&p["origin_mm"]);
            let side = axis
                .cross(if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X })
                .normalize();
            let up = axis.cross(side);
            let profile = p["reference_profile"].as_array().unwrap();
            for i in 0..=6 {
                let sample = &profile[i * (profile.len() - 1) / 6];
                let z = sample[0].as_f64().unwrap() as f32;
                let radius = sample[1].as_f64().unwrap() as f32;
                guides.push(
                    (0..=48)
                        .map(|j| {
                            let a = j as f32 / 48. * std::f32::consts::TAU;
                            world.transform_point(
                                (origin + axis * z + (side * a.cos() + up * a.sin()) * radius)
                                    / scale,
                            )
                        })
                        .collect(),
                );
            }
            labels.push("Fitted sphere blend");
        }
        for child in node["children"].as_array().unwrap() {
            collect(child, world, scale, guides, labels);
        }
    }
    let mut guides = vec![];
    let mut labels = vec![];
    collect(
        &prepared.0["root"],
        Transform::IDENTITY,
        scale as f32,
        &mut guides,
        &mut labels,
    );
    let label = if prepared.0.get("composition").is_some() {
        format!(
            "{} curved construction guides before Boolean trimming",
            labels.len()
        )
    } else {
        labels
            .first()
            .copied()
            .unwrap_or("Analytic STEP surfaces")
            .to_string()
    };
    Ok((
        guides,
        format!("{label} · STEP tolerance {tolerance:.5} mm"),
    ))
}

pub fn report_summary(report: &Value) -> String {
    format!(
        "Measured deviation {:.6} mm (sampled); {} faces",
        report["measured_max_deviation_mm"].as_f64().unwrap_or(0.0),
        report["face_count"]
    )
}

/// Export a saved, constraint-resolved document without starting the viewport.
pub fn run_project_export(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let usage = "usage: fieldforge --export-step <project.fforge.json> <output.step>";
    let project = args.next().ok_or(usage)?;
    let output = args.next().ok_or(usage)?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    if std::fs::metadata(&project)
        .map_err(|e| format!("Could not open project: {e}"))?
        .len()
        > 10_000_000
    {
        return Err("Project exceeds 10 MB".into());
    }
    let text =
        std::fs::read_to_string(&project).map_err(|e| format!("Could not read project: {e}"))?;
    let document = crate::editor::Document::parse(&text)?;
    export(
        &document.tree,
        Path::new(&output),
        document.millimetres_per_unit as f64,
    )?;
    println!("Wrote {}", Path::new(&output).display());
    Ok(())
}

pub fn run_demo(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let usage = "usage: fieldforge --export-step-demo <output.step> <millimetres-per-scene-unit>";
    let output = args.next().ok_or(usage)?;
    let scale = args
        .next()
        .and_then(|value| value.to_str()?.parse::<f64>().ok())
        .ok_or(usage)?;
    if args.next().is_some() {
        return Err(usage.into());
    }

    let mut tree = Tree {
        root: TreeNode::new(
            "Box",
            PrimitiveType::Cuboid,
            Transform::IDENTITY,
            BooleanOperation::Difference,
        ),
    };
    tree.root.add_child(TreeNode::new(
        "Angled cylindrical cut",
        PrimitiveType::Cylinder,
        Transform::from_translation(Vec3::new(0.35, 0.0, 0.0))
            .with_rotation(Quat::from_rotation_x(0.35)),
        BooleanOperation::Union,
    ));

    let path = Path::new(&output);
    export(&tree, path, scale)?;
    println!("Wrote {}", path.display());
    Ok(())
}

pub fn export(tree: &Tree, output: &Path, millimetres_per_unit: f64) -> Result<(), String> {
    PreparedStep::new(tree, millimetres_per_unit)?.write(output)
}

pub struct PreparedStep(Value);

impl PreparedStep {
    pub fn new(tree: &Tree, millimetres_per_unit: f64) -> Result<Self, String> {
        if !millimetres_per_unit.is_finite() || millimetres_per_unit <= 0.0 {
            return Err("Millimetres per scene unit must be finite and positive.".into());
        }
        let root = encode_node(&tree.root, millimetres_per_unit)?
            .ok_or("Add a shape before exporting.")?;
        Ok(Self(
            json!({ "millimetres_per_unit": millimetres_per_unit, "root": root }),
        ))
    }

    pub fn curved(
        tree: &Tree,
        millimetres_per_unit: f64,
        tolerance_mm: f64,
    ) -> Result<Self, String> {
        if !tolerance_mm.is_finite() || tolerance_mm < 1e-5 {
            return Err("Curved STEP tolerance must be finite and at least 0.00001 mm".into());
        }
        if let Ok(exact) = Self::new(tree, millimetres_per_unit) {
            return Ok(exact);
        }
        let legacy = prepare_curved_family(tree, millimetres_per_unit, tolerance_mm);
        match legacy {
            Ok(value) => Ok(Self(value)),
            Err(_) => {
                crate::composed_step::prepare(tree, millimetres_per_unit, tolerance_mm).map(Self)
            }
        }
    }
    pub fn write(self, output: &Path) -> Result<(), String> {
        self.write_with_report(output).map(|_| ())
    }
    pub fn write_with_report(self, output: &Path) -> Result<Option<Value>, String> {
        if self.0.get("composition").is_some() {
            crate::composed_step::write(&self.0, output)
        } else {
            write_step(&self.0, output)
        }
    }
}

pub(crate) fn prepare_curved_family(
    tree: &Tree,
    scale: f64,
    tolerance: f64,
) -> Result<Value, String> {
    if crate::rounded_hole_step::applies(tree) {
        crate::rounded_hole_step::prepare(tree, scale, tolerance)
    } else if crate::boss_step::applies(tree) {
        crate::boss_step::prepare(tree, scale, tolerance)
    } else {
        crate::curved_step::prepare(tree, scale, tolerance)
    }
}

pub(crate) fn write_step(input: &Value, output: &Path) -> Result<Option<Value>, String> {
    let python = python_executable();
    let mut command = Command::new(&python);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let backend = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        include_str!("curved_step.py"),
        include_str!("boss_step.py"),
        include_str!("tilted_step.py"),
        include_str!("rounded_hole_step.py"),
        include_str!("composed_step.py"),
        include_str!("step_export.py")
    );
    // Stream bundled source separately from JSON to avoid Windows' command-line
    // limit. The bootstrap executes only our embedded backend, never scene text.
    let bootstrap="import sys; stream=sys.stdin; size=int(stream.buffer.readline()); source=stream.buffer.read(size); stream.reconfigure(encoding='utf-8'); sys.stdout.reconfigure(encoding='utf-8'); sys.stderr.reconfigure(encoding='utf-8'); exec(compile(source,'fieldforge_step_backend.py','exec'))";
    let mut child = command
        .arg("-c")
        .arg(bootstrap)
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start {python:?}: {error}"))?;
    let write = (|| -> Result<(), String> {
        let mut stdin = child.stdin.take().expect("piped stdin");
        writeln!(stdin, "{}", backend.len()).map_err(|e| e.to_string())?;
        stdin
            .write_all(backend.as_bytes())
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(stdin, input).map_err(|e| e.to_string())
    })();
    let result = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !result.status.success() {
        let error = String::from_utf8_lossy(&result.stderr);
        return Err(format!(
            "Open Cascade exporter exited with {}: {}",
            result.status,
            error.trim()
        ));
    }
    write.map_err(|error| format!("could not send scene to exporter: {error}"))?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    stdout
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("FIELDFORGE_STEP_REPORT="))
        .map(|line| serde_json::from_str(line).map_err(|e| format!("Invalid export report: {e}")))
        .transpose()
}

fn python_executable() -> OsString {
    if let Some(python) = std::env::var_os("FIELDFORGE_STEP_PYTHON") {
        return python;
    }
    #[cfg(windows)]
    if let Ok(executable) = std::env::current_exe() {
        if let Some(target) = executable.parent().and_then(Path::parent) {
            let python = target.join("step-venv").join("Scripts").join("python.exe");
            if python.is_file() {
                return python.into_os_string();
            }
        }
    }
    "python".into()
}

pub(crate) fn encode_node(node: &TreeNode, scale: f64) -> Result<Option<Value>, String> {
    let dimension = |value: f32, label: &str| -> Result<f64, String> {
        let value = value as f64;
        if !value.is_finite() || value <= 0.0 {
            return Err(format!(
                "node {:?}: {label} must be finite and positive",
                node.name
            ));
        }
        let scaled = value * scale;
        if !scaled.is_finite() || scaled <= 1e-6 {
            return Err(format!("node {:?}: {label} must be finite and greater than 0.000001 mm after unit conversion", node.name));
        }
        Ok(value)
    };
    let primitive = match node.primitive_type {
        PrimitiveType::None => Value::Null,
        PrimitiveType::Sphere => {
            json!({ "kind": "sphere", "radius": dimension(node.dimensions.sphere_radius, "radius")? })
        }
        PrimitiveType::Cuboid | PrimitiveType::Wedge => json!({
            "kind": if node.primitive_type == PrimitiveType::Cuboid { "cuboid" } else { "wedge" },
            "dimensions": [dimension(node.dimensions.size[0], "width")?, dimension(node.dimensions.size[1], "height")?, dimension(node.dimensions.size[2], "depth")?]
        }),
        PrimitiveType::Cylinder => {
            json!({ "kind": "cylinder", "radius": dimension(node.dimensions.cylinder_radius, "radius")?, "height": dimension(node.dimensions.cylinder_height, "height")? })
        }
        PrimitiveType::Pyramid => {
            json!({ "kind": "pyramid", "base_width": dimension(node.dimensions.size[0], "base width")?, "height": dimension(node.dimensions.size[1], "height")? })
        }
    };
    let mut children = Vec::new();
    if node.operation != BooleanOperation::None {
        for child in &node.children {
            if let Some(child) = encode_node(child, scale)? {
                children.push(child);
            }
        }
    }
    let operands = children.len() + usize::from(!primitive.is_null());
    if operands == 0 {
        return Ok(None);
    }

    if node.operation.is_smooth()
        && operands > 1
        && (!node.blend_radius.is_finite() || node.blend_radius < 0.0)
    {
        return Err(format!(
            "node {:?}: blend radius must be finite and non-negative",
            node.name
        ));
    }
    let operation = match node.effective_operation() {
        BooleanOperation::None | BooleanOperation::Union => "union",
        BooleanOperation::Intersection => "intersection",
        BooleanOperation::Difference => "difference",
        BooleanOperation::ExclusiveOr => "xor",
        _ if operands == 1 => "union",
        operation => {
            return Err(format!(
                "node {:?} uses {operation:?}. Analytic STEP does not support SDF blends yet; use an ordinary Boolean operation or set its blend radius to zero.",
                node.name
            ))
        }
    };
    let (translation, rotation) = node_placement(node, scale)?;

    Ok(Some(json!({
        "name": node.name,
        "primitive": primitive,
        "operation": operation,
        "translation": translation,
        "rotation_xyzw": rotation,
        "children": children
    })))
}
fn node_placement(node: &TreeNode, scale: f64) -> Result<([f64; 3], [f64; 4]), String> {
    let translation = node.transform.translation.as_dvec3();
    let rotation = node.transform.rotation.as_dquat();
    if node.transform.scale != Vec3::ONE {
        return Err(format!(
            "node {:?}: transform scaling is unsupported; edit primitive dimensions instead",
            node.name
        ));
    }
    if !translation.is_finite()
        || !(translation * scale).is_finite()
        || !rotation.is_finite()
        || rotation.length_squared() == 0.0
    {
        return Err(format!(
            "node {:?} has an invalid rigid transform",
            node.name
        ));
    }

    Ok((translation.to_array(), rotation.normalize().to_array()))
}
pub(crate) fn group_header(node: &TreeNode, scale: f64) -> Result<Value, String> {
    let (translation, rotation) = node_placement(node, scale)?;
    Ok(
        json!({"name":node.name,"primitive":null,"operation":"union","translation":translation,"rotation_xyzw":rotation,"children":[]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::resources::Dimensions;

    fn tree(kind: PrimitiveType) -> Tree {
        Tree {
            root: TreeNode {
                name: "Test object".into(),
                primitive_type: kind,
                ..Default::default()
            },
        }
    }
    fn error(tree: &Tree, scale: f64) -> String {
        match PreparedStep::new(tree, scale) {
            Ok(_) => panic!("export should be rejected"),
            Err(error) => error,
        }
    }
    #[test]
    fn all_primitives_encode_actual_dimensions_and_keep_pyramid_origin() {
        for kind in PrimitiveType::iter().filter(|kind| *kind != PrimitiveType::None) {
            let mut t = tree(kind);
            t.root.dimensions = Dimensions {
                size: [3.0, 5.0, 7.0],
                sphere_radius: 2.0,
                cylinder_radius: 1.5,
                cylinder_height: 8.0,
            };
            let prepared = PreparedStep::new(&t, 2.5).unwrap();
            let primitive = &prepared.0["root"]["primitive"];
            match kind {
                PrimitiveType::Cuboid | PrimitiveType::Wedge => {
                    assert_eq!(primitive["dimensions"], json!([3.0, 5.0, 7.0]))
                }
                PrimitiveType::Pyramid => {
                    assert_eq!(primitive["base_width"], 3.0);
                    assert_eq!(primitive["height"], 5.0);
                }
                PrimitiveType::Sphere => assert_eq!(primitive["radius"], 2.0),
                PrimitiveType::Cylinder => {
                    assert_eq!(primitive["radius"], 1.5);
                    assert_eq!(primitive["height"], 8.0);
                }
                PrimitiveType::None => unreachable!(),
            }
            assert_eq!(prepared.0["root"]["translation"], json!([0.0, 0.0, 0.0]));
        }
    }
    #[test]
    fn invalid_geometry_is_rejected_before_serializing_or_launching_python() {
        for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(error(&tree(PrimitiveType::Sphere), scale).contains("Millimetres"));
        }
        for value in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut t = tree(PrimitiveType::Wedge);
            t.root.dimensions.size[2] = value;
            assert!(error(&t, 1.0).contains("depth"));
        }
        assert!(error(&tree(PrimitiveType::Cuboid), 1e-7).contains("after unit conversion"));
        let mut t = tree(PrimitiveType::Sphere);
        t.root.transform.translation.x = f32::INFINITY;
        assert!(error(&t, 1.0).contains("rigid transform"));
        t.root.transform = Transform::IDENTITY;
        t.root.transform.rotation = Quat::from_xyzw(0., 0., 0., 0.);
        assert!(error(&t, 1.0).contains("rigid transform"));
        t.root.transform = Transform::from_scale(Vec3::splat(2.));
        assert!(error(&t, 1.0).contains("edit primitive dimensions"));
    }
    #[test]
    fn smooth_blends_are_explicitly_rejected_but_zero_radius_and_single_operands_are_exact() {
        let mut t = tree(PrimitiveType::Sphere);
        t.root.operation = BooleanOperation::SmoothUnion;
        assert!(PreparedStep::new(&t, 1.0).is_ok());
        t.root.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            ..Default::default()
        });
        assert!(error(&t, 1.0).contains("SDF blends"));
        t.root.blend_radius = 0.;
        assert!(PreparedStep::new(&t, 1.0).is_ok());
        t.root.blend_radius = f64::NAN;
        assert!(error(&t, 1.0).contains("blend radius"));
    }
    #[test]
    fn ignore_children_skips_invalid_disabled_operands_and_empty_groups() {
        let mut t = tree(PrimitiveType::Cuboid);
        t.root.operation = BooleanOperation::None;
        let mut child = TreeNode {
            primitive_type: PrimitiveType::Sphere,
            ..Default::default()
        };
        child.dimensions.sphere_radius = -1.;
        t.root.add_child(child);
        assert!(PreparedStep::new(&t, 1.0).is_ok());
        assert!(error(&Tree::new("Empty"), 1.0).contains("Add a shape"));
    }
}
