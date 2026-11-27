use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use bevy::prelude::{Quat, Transform, Vec3};
use serde_json::{json, Value};

use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::shapes::{
    BooleanOperation, CUBOID_DIMENSIONS, CYLINDER_HEIGHT, CYLINDER_RADIUS, SPHERE_RADIUS,
};
use crate::ui::resources::{Tree, TreeNode};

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
        let root = encode_node(&tree.root)?.ok_or("Add a shape before exporting.")?;
        Ok(Self(
            json!({ "millimetres_per_unit": millimetres_per_unit, "root": root }),
        ))
    }

    pub fn write(self, output: &Path) -> Result<(), String> {
        write_step(&self.0, output)
    }
}

fn write_step(input: &Value, output: &Path) -> Result<(), String> {
    let python = python_executable();
    let mut command = Command::new(&python);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .arg("-c")
        .arg(include_str!("step_export.py"))
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start {python:?}: {error}"))?;
    let write = serde_json::to_writer(child.stdin.take().expect("piped stdin"), input);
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
    write.map_err(|error| format!("could not send scene to exporter: {error}"))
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

fn encode_node(node: &TreeNode) -> Result<Option<Value>, String> {
    let primitive = match node.primitive_type {
        PrimitiveType::None => Value::Null,
        PrimitiveType::Sphere => json!({ "kind": "sphere", "radius": SPHERE_RADIUS }),
        PrimitiveType::Cuboid => json!({ "kind": "cuboid", "dimensions": CUBOID_DIMENSIONS }),
        PrimitiveType::Cylinder => {
            json!({ "kind": "cylinder", "radius": CYLINDER_RADIUS, "height": CYLINDER_HEIGHT })
        }
        primitive => {
            return Err(format!(
                "node {:?} uses unsupported STEP primitive {primitive:?}",
                node.name
            ))
        }
    };
    let mut children = Vec::new();
    if node.operation != BooleanOperation::None {
        for child in &node.children {
            if let Some(child) = encode_node(child)? {
                children.push(child);
            }
        }
    }
    let operands = children.len() + usize::from(!primitive.is_null());
    if operands == 0 {
        return Ok(None);
    }

    let operation = match node.effective_operation() {
        BooleanOperation::None | BooleanOperation::Union => "union",
        BooleanOperation::Intersection => "intersection",
        BooleanOperation::Difference => "difference",
        BooleanOperation::ExclusiveOr => "xor",
        _ if operands == 1 => "union",
        operation => {
            return Err(format!(
                "node {:?} uses unsupported STEP operation {operation:?}",
                node.name
            ))
        }
    };
    let translation = node.transform.translation.as_dvec3();
    let rotation = node.transform.rotation.as_dquat();
    if !translation.is_finite() || !rotation.is_finite() || rotation.length_squared() == 0.0 {
        return Err(format!(
            "node {:?} has an invalid rigid transform",
            node.name
        ));
    }

    Ok(Some(json!({
        "name": node.name,
        "primitive": primitive,
        "operation": operation,
        "translation": translation.to_array(),
        "rotation_xyzw": rotation.normalize().to_array(),
        "children": children
    })))
}
