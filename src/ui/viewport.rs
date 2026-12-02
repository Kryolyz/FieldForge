use super::resources::Tree;
use crate::editor::{self, Document, Editor, RelationKind};
use crate::scene::tesselate::{resources::PrimitiveType, shapes::CompoundShape};
use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Pos2, Stroke};
use tessellation::ImplicitFunction;

const COLORS: [Color32; 3] = [
    Color32::from_rgb(238, 100, 104),
    Color32::from_rgb(119, 210, 137),
    Color32::from_rgb(104, 160, 250),
];
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tool {
    #[default]
    Move,
    Rotate,
    Size,
}
struct Drag {
    before: Document,
    id: u64,
    start: Pos2,
    axis: Option<usize>,
    plane: Option<usize>,
    tool: Tool,
    keyboard: bool,
    step: f32,
    numeric: String,
    basis: Quat,
}
#[derive(Resource, Default)]
pub struct ViewportState {
    pub tool: Tool,
    pub reference_axes: bool,
    pub show_blend_regions: bool,
    pub preview_signature: String,
    pub blend_guides: Vec<Vec<Vec3>>,
    pub preview_hint: String,
    pub last_export_quality: Option<String>,
    drag: Option<Drag>,
}
impl ViewportState {
    pub fn active(&self) -> bool {
        self.drag.is_some()
    }
}
struct View<'a> {
    camera: &'a Camera,
    global: GlobalTransform,
    rect: egui::Rect,
}
impl View<'_> {
    fn project(&self, p: Vec3) -> Option<Pos2> {
        self.camera
            .world_to_viewport(&self.global, p)
            .map(|v| self.rect.min + egui::vec2(v.x, v.y))
    }
    fn ray(&self, p: Pos2) -> Option<Ray3d> {
        let v = p - self.rect.min;
        self.camera
            .viewport_to_world(&self.global, Vec2::new(v.x, v.y))
    }
    fn units_per_pixel(&self, p: Vec3) -> f32 {
        let right = self.global.compute_transform().rotation * Vec3::X;
        self.project(p)
            .zip(self.project(p + right))
            .map(|(a, b)| 1.0 / a.distance(b).max(0.0001))
            .unwrap_or(0.01)
    }
}
fn line_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let f = ((p - a).dot(ab) / ab.length_sq().max(0.001)).clamp(0., 1.);
    p.distance(a + ab * f)
}
fn axis(i: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][i]
}
fn world_line(painter: &egui::Painter, v: &View, a: Vec3, b: Vec3, color: Color32, width: f32) {
    if let Some((a, b)) = v.project(a).zip(v.project(b)) {
        painter.line_segment([a, b], Stroke::new(width, color));
    }
}
fn pick(tree: &Tree, ray: Ray3d) -> Option<u64> {
    let mut hits = vec![];
    for id in tree.root.ids() {
        let n = tree.root.find(id).unwrap();
        if n.primitive_type == PrimitiveType::None {
            continue;
        }
        let (min, max) = editor::bounds(&tree.root, id);
        let mut near = 0.0_f32;
        let mut far = 100000.0_f32;
        for i in 0..3 {
            if ray.direction[i].abs() < 1e-7 {
                if ray.origin[i] < min[i] || ray.origin[i] > max[i] {
                    far = -1.;
                    break;
                }
            } else {
                let a = (min[i] - ray.origin[i]) / ray.direction[i];
                let b = (max[i] - ray.origin[i]) / ray.direction[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        if far < near {
            continue;
        }
        let mut operand = n.clone();
        operand.children.clear();
        operand.transform = tree.root.world_transform(id).unwrap();
        let Some(shape) = CompoundShape::new(&operand) else {
            continue;
        };
        let mut t = near;
        for _ in 0..256 {
            let p = ray.get_point(t);
            let d = shape.value(&nalgebra::Point3::new(p.x as f64, p.y as f64, p.z as f64)) as f32;
            if d < 0.002 {
                hits.push((t, id));
                break;
            }
            t += d.max(0.001) * 0.8;
            if t > far {
                break;
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.first().map(|h| h.1)
}
fn size_axes(kind: PrimitiveType) -> Vec<usize> {
    match kind {
        PrimitiveType::None => vec![],
        PrimitiveType::Sphere => vec![0],
        PrimitiveType::Cylinder | PrimitiveType::Pyramid => vec![0, 1],
        _ => vec![0, 1, 2],
    }
}
fn size_value(n: &super::resources::TreeNode, i: usize) -> f32 {
    match n.primitive_type {
        PrimitiveType::Sphere => n.dimensions.sphere_radius,
        PrimitiveType::Cylinder => {
            if i == 1 {
                n.dimensions.cylinder_height
            } else {
                n.dimensions.cylinder_radius
            }
        }
        _ => n.dimensions.size[i],
    }
}
fn set_size(n: &mut super::resources::TreeNode, i: usize, value: f32) {
    let value = value.max(0.001);
    match n.primitive_type {
        PrimitiveType::Sphere => n.dimensions.sphere_radius = value,
        PrimitiveType::Cylinder => {
            if i == 1 {
                n.dimensions.cylinder_height = value
            } else {
                n.dimensions.cylinder_radius = value
            }
        }
        PrimitiveType::Pyramid => {
            n.dimensions.size[i] = value;
            if i == 0 {
                n.dimensions.size[2] = value;
            }
        }
        _ => n.dimensions.size[i] = value,
    }
}
fn plane_hit(view: &View, p: Pos2, origin: Vec3, normal: Vec3) -> Option<Vec3> {
    let ray = view.ray(p)?;
    let denom = ray.direction.dot(normal);
    if denom.abs() < 0.001 {
        return None;
    }
    Some(ray.get_point((origin - ray.origin).dot(normal) / denom))
}

pub fn show(
    ui: &mut egui::Ui,
    camera: &Camera,
    camera_transform: &Transform,
    tree: &mut Tree,
    e: &mut Editor,
    state: &mut ViewportState,
) {
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let view = View {
        camera,
        global: GlobalTransform::from(*camera_transform),
        rect,
    };
    let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
    let selected = e.selected.and_then(|id| tree.root.world_transform(id));
    let focus = selected.map(|t| t.translation).unwrap_or(Vec3::ZERO);
    let wpp = view.units_per_pixel(focus);
    if !state.active() {
        e.auto_step = editor::adaptive_step(wpp, e.auto_step);
    }
    let step = state
        .drag
        .as_ref()
        .map(|d| d.step)
        .unwrap_or(if e.grid.automatic {
            e.auto_step
        } else {
            e.grid.step
        });
    let grid_center = Vec3::new(
        (focus.x / step).round() * step,
        0.,
        (focus.z / step).round() * step,
    );
    for i in -20..=20 {
        let c = if i % 5 == 0 {
            Color32::from_gray(67)
        } else {
            Color32::from_gray(44)
        };
        world_line(
            &painter,
            &view,
            grid_center + Vec3::new(i as f32 * step, 0., -20. * step),
            grid_center + Vec3::new(i as f32 * step, 0., 20. * step),
            c,
            1.,
        );
        world_line(
            &painter,
            &view,
            grid_center + Vec3::new(-20. * step, 0., i as f32 * step),
            grid_center + Vec3::new(20. * step, 0., i as f32 * step),
            c,
            1.,
        );
    }
    for (i, color) in COLORS.iter().enumerate() {
        world_line(
            &painter,
            &view,
            -axis(i) * step * 20.,
            axis(i) * step * 20.,
            color.gamma_multiply(0.45),
            1.,
        );
        if let Some(p) = view.project(axis(i) * step * 3.) {
            painter.text(
                p,
                egui::Align2::CENTER_CENTER,
                ["X", "Y", "Z"][i],
                egui::FontId::proportional(12.),
                *color,
            );
        }
    }
    if let Some(p) = view.project(Vec3::ZERO) {
        painter.circle_stroke(p, 4., Stroke::new(1.5, Color32::WHITE));
    }
    for id in tree.root.ids() {
        if !e.show_operands && e.selected != Some(id) {
            continue;
        }
        let n = tree.root.find(id).unwrap();
        if n.primitive_type == PrimitiveType::None {
            continue;
        }
        let t = tree.root.world_transform(id).unwrap();
        let half = n.half_size();
        let center = if n.primitive_type == PrimitiveType::Pyramid {
            Vec3::Y * half.y
        } else {
            Vec3::ZERO
        };
        let color = if e.selected == Some(id) {
            Color32::from_rgb(255, 191, 91)
        } else {
            Color32::from_rgba_unmultiplied(150, 174, 197, 95)
        };
        for i in 0..3 {
            for a in [-1., 1.] {
                for b in [-1., 1.] {
                    let mut start = center;
                    start[(i + 1) % 3] += a * half[(i + 1) % 3];
                    start[(i + 2) % 3] += b * half[(i + 2) % 3];
                    world_line(
                        &painter,
                        &view,
                        t.transform_point(start - axis(i) * half[i]),
                        t.transform_point(start + axis(i) * half[i]),
                        color,
                        if e.selected == Some(id) { 2. } else { 1. },
                    );
                }
            }
        }
    }
    if state.show_blend_regions {
        for ring in &state.blend_guides {
            for pair in ring.windows(2) {
                world_line(
                    &painter,
                    &view,
                    pair[0],
                    pair[1],
                    Color32::from_rgb(70, 225, 195),
                    2.0,
                );
            }
        }
        painter.text(
            rect.left_top() + egui::vec2(14.0, 48.0),
            egui::Align2::LEFT_TOP,
            &state.preview_hint,
            egui::FontId::proportional(12.0),
            Color32::from_rgb(70, 225, 195),
        );
    }
    if let Some(quality) = &state.last_export_quality {
        painter.text(
            rect.left_bottom() + egui::vec2(14.0, -35.0),
            egui::Align2::LEFT_BOTTOM,
            format!("Last export snapshot: {quality}"),
            egui::FontId::proportional(12.0),
            Color32::LIGHT_GRAY,
        );
    }
    let mut handle: Option<(usize, Option<usize>)> = None;
    let reference = e.selected.and_then(|id| {
        e.relations.iter().find(|r| {
            r.object == id
                && matches!(
                    r.kind,
                    RelationKind::Position {
                        frame: editor::ConstraintFrame::Reference,
                        ..
                    }
                )
        })
    });
    let basis = if state.reference_axes {
        reference
            .map(|r| {
                editor::relation_basis(&tree.root, r.reference, editor::ConstraintFrame::Reference)
            })
            .unwrap_or(Quat::IDENTITY)
    } else {
        Quat::IDENTITY
    };
    let mut handle_basis = basis;
    if state.reference_axes {
        let name = reference
            .and_then(|r| r.reference)
            .and_then(|id| tree.root.find(id))
            .map(|n| n.name.as_str())
            .unwrap_or("World");
        painter.text(
            rect.left_top() + egui::vec2(14., 14.),
            egui::Align2::LEFT_TOP,
            format!("Handle axes: {name}"),
            egui::FontId::proportional(13.),
            Color32::WHITE,
        );
        if let Some(origin) = reference
            .and_then(|r| r.reference)
            .and_then(|id| tree.root.world_transform(id))
            .map(|t| t.translation)
        {
            for i in 0..3 {
                world_line(
                    &painter,
                    &view,
                    origin,
                    origin + basis * axis(i) * wpp * 35.,
                    COLORS[i],
                    1.5,
                );
            }
        }
    }
    if let (Some(id), Some(t)) = (e.selected, selected) {
        let length = wpp * 82.;
        if let Some(center) = view.project(t.translation) {
            painter.circle_filled(center, 4., Color32::WHITE);
            for i in 0..3 {
                let color = COLORS[i];
                match state.tool {
                    Tool::Move => {
                        if let Some(end) = view.project(t.translation + basis * axis(i) * length) {
                            painter.arrow(center, end - center, Stroke::new(3., color));
                            if line_distance(pointer, center + (end - center) * 0.2, end) < 8. {
                                handle = Some((i, None));
                            }
                            painter.text(
                                end,
                                egui::Align2::CENTER_BOTTOM,
                                ["X", "Y", "Z"][i],
                                egui::FontId::proportional(13.),
                                color,
                            );
                        }
                        let a = basis * axis((i + 1) % 3) * length * 0.3;
                        let b = basis * axis((i + 2) % 3) * length * 0.3;
                        let points = [t.translation + a, t.translation + a + b, t.translation + b];
                        if let Some(p) = view.project(t.translation + (a + b) * 0.75) {
                            let r = egui::Rect::from_center_size(p, egui::vec2(14., 14.));
                            painter.rect_filled(r, 2., color.gamma_multiply(0.55));
                            if r.expand(3.).contains(pointer) {
                                handle = Some((i, Some(i)));
                            }
                        }
                        for pair in points.windows(2) {
                            world_line(&painter, &view, pair[0], pair[1], color, 1.);
                        }
                    }
                    Tool::Rotate => {
                        let mut previous = None;
                        for j in 0..=64 {
                            let angle = j as f32 / 64. * std::f32::consts::TAU;
                            let p = t.translation
                                + (basis * axis((i + 1) % 3) * angle.cos()
                                    + basis * axis((i + 2) % 3) * angle.sin())
                                    * length
                                    * 0.8;
                            let next = view.project(p);
                            if let Some((a, b)) = previous.zip(next) {
                                painter.line_segment([a, b], Stroke::new(2., color));
                                if line_distance(pointer, a, b) < 7. {
                                    handle = Some((i, None));
                                }
                            }
                            previous = next;
                        }
                    }
                    Tool::Size => {
                        if size_axes(tree.root.find(id).unwrap().primitive_type).contains(&i) {
                            let n = tree.root.find(id).unwrap();
                            let mut local = axis(i) * n.half_size()[i];
                            if n.primitive_type == PrimitiveType::Pyramid && i == 1 {
                                local.y *= 2.;
                            }
                            if let Some(end) = view.project(t.transform_point(local)) {
                                painter.line_segment([center, end], Stroke::new(2., color));
                                painter.rect_filled(
                                    egui::Rect::from_center_size(end, egui::vec2(10., 10.)),
                                    1.,
                                    color,
                                );
                                painter.text(
                                    end + egui::vec2(7., -9.),
                                    egui::Align2::LEFT_BOTTOM,
                                    format!("{:.3}", size_value(n, i) * e.millimetres_per_unit),
                                    egui::FontId::proportional(12.),
                                    color,
                                );
                                if pointer.distance(end) < 13. {
                                    handle = Some((i, None));
                                }
                            }
                        }
                    }
                }
            }
        }
        // Relationship dimension labels are also axis-drag handles.
        for r in e.relations.iter().filter(|r| r.object == id) {
            if let RelationKind::Position {
                axis: i,
                own,
                target,
                offset,
                frame,
            } = r.kind
            {
                let relation_basis = editor::relation_basis(&tree.root, r.reference, frame);
                let mut a = relation_basis.inverse() * t.translation;
                a[i] = editor::anchor_in_basis(&tree.root, Some(id), i, own, relation_basis);
                let mut b = a;
                b[i] = editor::anchor_in_basis(&tree.root, r.reference, i, target, relation_basis);
                let a = relation_basis * a;
                let b = relation_basis * b;
                world_line(&painter, &view, a, b, COLORS[i], 1.5);
                if let Some(p) = view.project((a + b) / 2.) {
                    let text = format!(
                        "{} {} {:+.3} mm",
                        frame.label(),
                        ["X", "Y", "Z"][i],
                        offset * e.millimetres_per_unit
                    );
                    let galley =
                        painter.layout_no_wrap(text, egui::FontId::proportional(12.), COLORS[i]);
                    let label =
                        egui::Rect::from_center_size(p, galley.size() + egui::vec2(10., 6.));
                    painter.rect_filled(label, 3., Color32::from_gray(25));
                    painter.galley(label.min + egui::vec2(5., 3.), galley, COLORS[i]);
                    if label.contains(pointer) && state.tool == Tool::Move {
                        handle_basis = relation_basis;
                        handle = Some((i, None));
                    }
                }
            }
        }
    }
    let keyboard_allowed = !ui.ctx().wants_keyboard_input();
    let mut start_tool = None;
    if !state.active() && keyboard_allowed && rect.contains(pointer) {
        if ui.input(|i| i.key_pressed(egui::Key::G)) {
            start_tool = Some(Tool::Move);
        }
        if ui.input(|i| i.key_pressed(egui::Key::R)) {
            start_tool = Some(Tool::Rotate);
        }
    }
    let pointer_available = ui.ctx().layer_id_at(pointer) == Some(ui.layer_id());
    let mouse_start = pointer_available
        && rect.contains(pointer)
        && ui.input(|i| i.pointer.primary_pressed())
        && handle.is_some()
        && !e.reference_pick;
    if !state.active() && (mouse_start || start_tool.is_some()) {
        if let Some(id) = e.selected {
            state.tool = start_tool.unwrap_or(state.tool);
            if state.tool == Tool::Rotate
                && e.relations
                    .iter()
                    .any(|r| r.object == id && r.kind.is_orientation())
            {
                e.status =
                    "Orientation is driven by a relationship; remove it to rotate freely".into();
            } else {
                let (axis, plane) = if mouse_start {
                    let (a, p) = handle.unwrap();
                    (Some(a), p)
                } else {
                    (None, None)
                };
                state.drag = Some(Drag {
                    before: Document::capture(tree, e),
                    id,
                    start: pointer,
                    axis,
                    plane,
                    tool: state.tool,
                    keyboard: start_tool.is_some(),
                    step,
                    numeric: String::new(),
                    basis: if mouse_start { handle_basis } else { basis },
                });
            }
        }
    }
    if let Some(d) = &mut state.drag {
        for (key, a) in [(egui::Key::X, 0), (egui::Key::Y, 1), (egui::Key::Z, 2)] {
            if ui.input(|i| i.key_pressed(key)) {
                d.axis = Some(a);
                d.plane = None;
            }
        }
        for event in ui.input(|i| i.events.clone()) {
            if let egui::Event::Text(text) = event {
                for c in text
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
                {
                    d.numeric.push(c);
                }
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
            d.numeric.pop();
        }
        let snap = e.grid.enabled ^ ui.input(|i| i.modifiers.ctrl);
        let delta = pointer - d.start;
        let world = d.before.tree.root.world_transform(d.id).unwrap();
        // Always evaluate from the transaction's starting document, avoiding drift.
        let saved_selected = e.selected;
        d.before.clone().restore(tree, e);
        e.selected = saved_selected;
        let exact = d.numeric.parse::<f32>().ok().filter(|v| v.is_finite());
        match d.tool {
            Tool::Move => {
                let mut movement = Vec3::ZERO;
                if let Some(i) = d.axis.filter(|_| d.plane.is_none()) {
                    let projected = view
                        .project(world.translation + d.basis * axis(i))
                        .zip(view.project(world.translation))
                        .map(|(a, b)| a - b)
                        .unwrap_or(egui::vec2(1., 0.));
                    let distance = exact
                        .map(|v| v / e.millimetres_per_unit)
                        .unwrap_or_else(|| {
                            editor::snap_delta(
                                delta.dot(projected) / projected.length_sq().max(0.01),
                                d.step,
                                snap,
                            )
                        });
                    movement = d.basis * axis(i) * distance;
                } else {
                    let normal = d
                        .plane
                        .map(|i| d.basis * axis(i))
                        .unwrap_or(camera_transform.rotation * Vec3::Z);
                    if let Some((a, b)) = plane_hit(&view, d.start, world.translation, normal)
                        .zip(plane_hit(&view, pointer, world.translation, normal))
                    {
                        movement = b - a;
                    }
                    movement = d.basis.inverse() * movement;
                    for i in 0..3 {
                        movement[i] = editor::snap_delta(movement[i], d.step, snap);
                    }
                    if let Some(i) = d.plane {
                        movement[i] = 0.;
                    }
                    movement = d.basis * movement;
                }
                editor::translate(tree, &mut e.relations, d.id, movement);
            }
            Tool::Rotate => {
                let i = d.axis.unwrap_or(1);
                let normal = d.basis * axis(i);
                let radians = plane_hit(&view, d.start, world.translation, normal)
                    .zip(plane_hit(&view, pointer, world.translation, normal))
                    .and_then(|(a, b)| {
                        let a = (a - world.translation).try_normalize()?;
                        let b = (b - world.translation).try_normalize()?;
                        Some(normal.dot(a.cross(b)).atan2(a.dot(b)))
                    })
                    .unwrap_or(delta.x * 0.01);
                let degrees =
                    exact.unwrap_or_else(|| editor::snap_delta(radians.to_degrees(), 15., snap));
                editor::set_world_pose(
                    tree,
                    d.id,
                    world.translation,
                    Quat::from_axis_angle(normal, degrees.to_radians()) * world.rotation,
                );
                let _ = editor::resolve(tree, &e.relations);
            }
            Tool::Size => {
                let i = d.axis.unwrap_or(0);
                let direction = world.rotation * axis(i);
                let projected = view
                    .project(world.translation + direction)
                    .zip(view.project(world.translation))
                    .map(|(a, b)| a - b)
                    .unwrap_or(egui::vec2(1., 0.));
                let n = tree.root.find_mut(d.id).unwrap();
                let multiplier = match n.primitive_type {
                    PrimitiveType::Sphere => 1.,
                    PrimitiveType::Cylinder if i == 0 => 1.,
                    PrimitiveType::Pyramid if i == 1 => 1.,
                    _ => 2.,
                };
                let value = exact
                    .map(|v| v / e.millimetres_per_unit)
                    .unwrap_or_else(|| {
                        size_value(n, i)
                            + editor::snap_delta(
                                delta.dot(projected) / projected.length_sq().max(0.01) * multiplier,
                                d.step,
                                snap,
                            )
                    });
                set_size(n, i, value);
                let _ = editor::resolve(tree, &e.relations);
            }
        }
        e.status = format!(
            "{} {}  {} | Enter confirm · Esc cancel · X/Y/Z axis · Ctrl {}",
            match d.tool {
                Tool::Move => "Move",
                Tool::Rotate => "Rotate",
                Tool::Size => "Size",
            },
            d.axis.map(|i| ["X", "Y", "Z"][i]).unwrap_or("plane"),
            if d.numeric.is_empty() {
                format!("step {:.3} mm", d.step * e.millimetres_per_unit)
            } else {
                d.numeric.clone()
            },
            if snap { "free" } else { "snap" }
        );
        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let finish = ui.input(|i| {
            i.key_pressed(egui::Key::Enter)
                || if d.keyboard {
                    i.pointer.primary_pressed()
                } else {
                    i.pointer.primary_released()
                }
        });
        if cancel || finish {
            let d = state.drag.take().unwrap();
            if cancel {
                d.before.restore(tree, e);
                e.status = "Cancelled manipulation".into();
            } else if d.before.fingerprint() != Document::capture(tree, e).fingerprint() {
                e.commit(d.before);
                e.status = "Updated object".into();
            }
        }
        ui.ctx().request_repaint();
    } else if response.clicked() && pointer_available && !mouse_start {
        let hit = view.ray(pointer).and_then(|r| pick(tree, r));
        if e.reference_pick {
            if hit == e.selected {
                e.status = "Choose a different object, or World in the reference selector".into();
            } else if let Some(id) = hit {
                e.relation_reference = Some(id);
                e.reference_pick = false;
                e.status = "Reference selected; choose anchors and Apply".into();
            }
        } else {
            e.selected = hit;
        }
    }
    if handle.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if e.reference_pick && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        e.reference_pick = false;
    }
    painter.text(
        rect.left_bottom() + egui::vec2(14., -12.),
        egui::Align2::LEFT_BOTTOM,
        format!(
            "{} · Grid {:.3} mm · Ctrl toggles snap",
            if e.grid.enabled ^ ui.input(|i| i.modifiers.ctrl) {
                "Snap ON"
            } else {
                "Free"
            },
            step * e.millimetres_per_unit
        ),
        egui::FontId::proportional(13.),
        Color32::LIGHT_GRAY,
    );
}
