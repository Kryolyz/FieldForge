use crate::ui::resources::{Tree, TreeNode};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Anchor {
    Min,
    #[default]
    Center,
    Max,
}
impl Anchor {
    pub const ALL: [Self; 3] = [Self::Min, Self::Center, Self::Max];
    pub fn label(self) -> &'static str {
        match self {
            Self::Min => "Min bound",
            Self::Center => "Origin",
            Self::Max => "Max bound",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum RelationKind {
    Position {
        axis: usize,
        own: Anchor,
        target: Anchor,
        offset: f32,
    },
    Orientation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Relation {
    pub object: u64,
    pub reference: Option<u64>,
    pub kind: RelationKind,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct GridSettings {
    pub enabled: bool,
    pub automatic: bool,
    pub step: f32,
}
impl Default for GridSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            automatic: true,
            step: 0.5,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub tree: Tree,
    pub relations: Vec<Relation>,
    pub grid: GridSettings,
    pub millimetres_per_unit: f32,
}
impl Document {
    pub fn capture(tree: &Tree, e: &Editor) -> Self {
        Self {
            version: 1,
            tree: tree.clone(),
            relations: e.relations.clone(),
            grid: e.grid.clone(),
            millimetres_per_unit: e.millimetres_per_unit,
        }
    }
    pub fn restore(self, tree: &mut Tree, e: &mut Editor) {
        *tree = self.tree;
        e.relations = self.relations;
        e.grid = self.grid;
        e.millimetres_per_unit = self.millimetres_per_unit;
        if e.selected.is_some_and(|id| tree.root.find(id).is_none()) {
            e.selected = None;
        }
    }
    pub fn fingerprint(&self) -> String {
        serde_json::to_string(self).expect("valid document")
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut d: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if d.version != 1 {
            return Err("Unsupported project version".into());
        }
        if !d.millimetres_per_unit.is_finite()
            || d.millimetres_per_unit <= 0.0
            || !d.grid.step.is_finite()
            || d.grid.step <= 0.0
        {
            return Err("Invalid units or grid interval".into());
        }
        let ids = d.tree.root.ids();
        if ids.iter().any(|id| *id == 0 || *id == u64::MAX)
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Err("Invalid or duplicate object IDs".into());
        }
        for id in ids {
            let n = d.tree.root.find_mut(id).unwrap();
            if !n.transform.translation.is_finite()
                || !n.transform.rotation.is_finite()
                || n.transform.rotation.length_squared() < 1e-8
            {
                return Err("Invalid object transform".into());
            }
            n.transform.rotation = n.transform.rotation.normalize();
            let dims = &n.dimensions;
            if dims
                .size
                .into_iter()
                .chain([
                    dims.sphere_radius,
                    dims.cylinder_radius,
                    dims.cylinder_height,
                ])
                .any(|v| !v.is_finite() || v <= 0.0)
                || !n.blend_radius.is_finite()
                || n.blend_radius < 0.0
            {
                return Err("Invalid object dimensions".into());
            }
        }
        resolve(&mut d.tree, &d.relations)?;
        d.tree.root.reserve_ids();
        Ok(d)
    }
}
#[derive(Resource)]
pub struct Editor {
    pub selected: Option<u64>,
    pub relations: Vec<Relation>,
    pub grid: GridSettings,
    pub millimetres_per_unit: f32,
    pub undo: Vec<Document>,
    pub redo: Vec<Document>,
    pub pending_edit: Option<Document>,
    pub status: String,
    pub path: String,
    pub show_operands: bool,
    pub reference_pick: bool,
    pub relation_reference: Option<u64>,
    pub relation_axis: usize,
    pub relation_own: Anchor,
    pub relation_target: Anchor,
    pub relation_offset: f32,
    pub auto_step: f32,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            selected: None,
            relations: vec![],
            grid: default(),
            millimetres_per_unit: 1.0,
            undo: vec![],
            redo: vec![],
            pending_edit: None,
            status: "Add a shape to start modelling".into(),
            path: "fieldforge.fforge.json".into(),
            show_operands: true,
            reference_pick: false,
            relation_reference: None,
            relation_axis: 0,
            relation_own: default(),
            relation_target: default(),
            relation_offset: 0.0,
            auto_step: 0.5,
        }
    }
}
impl Editor {
    pub fn commit(&mut self, before: Document) {
        if self.undo.len() >= 100 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
    }
    pub fn undo(&mut self, tree: &mut Tree) {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(Document::capture(tree, self));
            previous.restore(tree, self);
        }
    }
    pub fn redo(&mut self, tree: &mut Tree) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(Document::capture(tree, self));
            next.restore(tree, self);
        }
    }
    pub fn add_relation(&mut self, tree: &mut Tree, relation: Relation) -> Result<(), String> {
        let mut candidate = self.relations.clone();
        candidate.retain(|r| {
            !(r.object == relation.object
                && match (&r.kind, &relation.kind) {
                    (
                        RelationKind::Position { axis: a, .. },
                        RelationKind::Position { axis: b, .. },
                    ) => a == b,
                    (RelationKind::Orientation, RelationKind::Orientation) => true,
                    _ => false,
                })
        });
        candidate.push(relation);
        let mut next = tree.clone();
        resolve(&mut next, &candidate)?;
        *tree = next;
        self.relations = candidate;
        Ok(())
    }
    pub fn delete_selected(&mut self, tree: &mut Tree) {
        let Some(id) = self.selected.filter(|id| *id != tree.root.id) else {
            return;
        };
        let removed = tree.root.find(id).unwrap().ids();
        tree.root.remove(id);
        self.relations.retain(|r| {
            !removed.contains(&r.object) && !r.reference.is_some_and(|id| removed.contains(&id))
        });
        self.selected = None;
    }
    pub fn duplicate(&mut self, tree: &mut Tree) {
        let Some(id) = self.selected.filter(|id| *id != tree.root.id) else {
            return;
        };
        let parent = tree.root.parent_id(id).unwrap();
        let mut copy = tree.root.find(id).unwrap().clone();
        let old = copy.ids();
        copy.renew_ids();
        let new = copy.ids();
        let map: HashMap<_, _> = old.into_iter().zip(new).collect();
        copy.name = format!("{} copy", copy.name);
        let relations: Vec<_> = self
            .relations
            .iter()
            .filter_map(|r| {
                map.get(&r.object).map(|id| {
                    let mut r = r.clone();
                    r.object = *id;
                    r.reference = r.reference.map(|id| *map.get(&id).unwrap_or(&id));
                    r
                })
            })
            .collect();
        self.selected = Some(copy.id);
        tree.root.find_mut(parent).unwrap().add_child(copy);
        self.relations.extend(relations);
        self.status = "Duplicated at original position; use Move to place the copy".into();
    }
}

pub fn bounds(root: &TreeNode, id: u64) -> (Vec3, Vec3) {
    let n = root.find(id).unwrap();
    let world = root.world_transform(id).unwrap();
    use crate::scene::tesselate::resources::PrimitiveType;
    if n.primitive_type == PrimitiveType::None {
        if n.children.is_empty() {
            return (world.translation, world.translation);
        }
        return n.children.iter().map(|c| bounds(root, c.id)).fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(a, b), (c, d)| (a.min(c), b.max(d)),
        );
    }
    let half = n.half_size();
    if n.primitive_type == PrimitiveType::Sphere {
        return (world.translation - half, world.translation + half);
    }
    if n.primitive_type == PrimitiveType::Cylinder {
        let up = world.rotation * Vec3::Y;
        let extents = Vec3::new(
            (1. - up.x * up.x).max(0.).sqrt(),
            (1. - up.y * up.y).max(0.).sqrt(),
            (1. - up.z * up.z).max(0.).sqrt(),
        ) * n.dimensions.cylinder_radius
            + up.abs() * half.y;
        return (world.translation - extents, world.translation + extents);
    }
    let mut vertices = vec![];
    if n.primitive_type == PrimitiveType::Pyramid {
        for x in [-1., 1.] {
            for z in [-1., 1.] {
                vertices.push(Vec3::new(x * half.x, 0., z * half.x));
            }
        }
        vertices.push(Vec3::Y * half.y * 2.);
    } else {
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                for z in [-1., 1.] {
                    if n.primitive_type != PrimitiveType::Wedge || y <= z {
                        vertices.push(half * Vec3::new(x, y, z));
                    }
                }
            }
        }
    }
    vertices.into_iter().map(|p| world.transform_point(p)).fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(a, b), p| (a.min(p), b.max(p)),
    )
}

pub fn anchor(root: &TreeNode, reference: Option<u64>, axis: usize, a: Anchor) -> f32 {
    let Some(id) = reference else {
        return 0.0;
    };
    match a {
        Anchor::Center => root.world_transform(id).unwrap().translation[axis],
        Anchor::Min => bounds(root, id).0[axis],
        Anchor::Max => bounds(root, id).1[axis],
    }
}
pub fn set_world_pose(tree: &mut Tree, id: u64, position: Vec3, rotation: Quat) {
    let parent = tree
        .root
        .parent_id(id)
        .and_then(|id| tree.root.world_transform(id))
        .unwrap_or(Transform::IDENTITY);
    let n = tree.root.find_mut(id).unwrap();
    n.transform.translation = parent.rotation.inverse() * (position - parent.translation);
    n.transform.rotation = parent.rotation.inverse() * rotation;
}
/// Validate the complete dependency graph before mutating any transforms.
pub fn resolve(tree: &mut Tree, relations: &[Relation]) -> Result<(), String> {
    let mut owned = HashSet::new();
    for r in relations {
        if tree.root.find(r.object).is_none()
            || r.reference.is_some_and(|id| tree.root.find(id).is_none())
        {
            return Err("Relationship refers to a missing object".into());
        }
        let component = match r.kind {
            RelationKind::Position { axis, offset, .. } => {
                if axis > 2 || !offset.is_finite() {
                    return Err("Invalid relationship axis or offset".into());
                }
                axis
            }
            RelationKind::Orientation => 3,
        };
        if !owned.insert((r.object, component)) {
            return Err("Two relationships drive the same component".into());
        }
    }
    fn visit(
        id: u64,
        root: &TreeNode,
        rs: &[Relation],
        active: &mut HashSet<u64>,
        done: &mut HashSet<u64>,
        order: &mut Vec<u64>,
    ) -> Result<(), String> {
        if done.contains(&id) {
            return Ok(());
        }
        if !active.insert(id) {
            return Err(
                "Circular relationship: an object cannot depend on itself or its descendants"
                    .into(),
            );
        }
        if let Some(p) = root.parent_id(id) {
            visit(p, root, rs, active, done, order)?;
        }
        for r in rs.iter().filter(|r| r.object == id) {
            if let Some(target) = r.reference {
                visit(target, root, rs, active, done, order)?;
                // Group bounds also depend on every descendant's pose.
                if matches!(
                    r.kind,
                    RelationKind::Position {
                        target: Anchor::Min | Anchor::Max,
                        ..
                    }
                ) && root.find(target).unwrap().primitive_type
                    == crate::scene::tesselate::resources::PrimitiveType::None
                {
                    for child in root.find(target).unwrap().ids().into_iter().skip(1) {
                        visit(child, root, rs, active, done, order)?;
                    }
                }
            }
        }
        active.remove(&id);
        done.insert(id);
        order.push(id);
        Ok(())
    }
    let mut order = vec![];
    let mut active = HashSet::new();
    let mut done = HashSet::new();
    for id in tree.root.ids() {
        visit(
            id,
            &tree.root,
            relations,
            &mut active,
            &mut done,
            &mut order,
        )?;
    }
    for id in order {
        let world = tree.root.world_transform(id).unwrap();
        let orientation = relations
            .iter()
            .find(|r| r.object == id && matches!(r.kind, RelationKind::Orientation));
        let rotation = orientation
            .map(|r| {
                r.reference
                    .and_then(|id| tree.root.world_transform(id))
                    .map(|t| t.rotation)
                    .unwrap_or(Quat::IDENTITY)
            })
            .unwrap_or(world.rotation);
        if orientation.is_some() {
            set_world_pose(tree, id, world.translation, rotation);
        }
        for r in relations.iter().filter(|r| r.object == id) {
            if let RelationKind::Position {
                axis,
                own,
                target,
                offset,
            } = r.kind
            {
                let delta = anchor(&tree.root, r.reference, axis, target) + offset
                    - anchor(&tree.root, Some(id), axis, own);
                let world = tree.root.world_transform(id).unwrap();
                let mut p = world.translation;
                p[axis] += delta;
                set_world_pose(tree, id, p, rotation);
            }
        }
    }
    Ok(())
}
/// Move in world coordinates, editing driven offsets rather than breaking relations.
pub fn translate(tree: &mut Tree, relations: &mut [Relation], id: u64, delta: Vec3) {
    let world = tree.root.world_transform(id).unwrap();
    for r in relations.iter_mut().filter(|r| r.object == id) {
        if let RelationKind::Position { axis, offset, .. } = &mut r.kind {
            *offset += delta[*axis];
        }
    }
    set_world_pose(tree, id, world.translation + delta, world.rotation);
    let _ = resolve(tree, relations);
}
pub fn nice_step(desired: f32) -> f32 {
    let desired = desired.clamp(0.000001, 1000000.0);
    let decade = 10.0_f32.powf(desired.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|n| n * decade)
        .min_by(|a, b| ((a / desired).ln().abs()).total_cmp(&((b / desired).ln().abs())))
        .unwrap()
}
pub fn adaptive_step(world_per_pixel: f32, previous: f32) -> f32 {
    let pixels = previous / world_per_pixel;
    if (32.0..=96.0).contains(&pixels) {
        previous
    } else {
        nice_step(world_per_pixel * 56.0)
    }
}
pub fn snap_delta(value: f32, step: f32, enabled: bool) -> f32 {
    if enabled {
        (value / step).round() * step
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::tesselate::resources::PrimitiveType;
    fn sample() -> (Tree, u64, u64) {
        let mut t = Tree::new("Model");
        let a = TreeNode {
            primitive_type: PrimitiveType::Cuboid,
            ..default()
        };
        let aid = a.id;
        let b = TreeNode {
            primitive_type: PrimitiveType::Cylinder,
            ..default()
        };
        let bid = b.id;
        t.root.add_child(a);
        t.root.add_child(b);
        (t, aid, bid)
    }
    #[test]
    fn evaluation_does_not_rewrite_unconstrained_local_poses() {
        let (mut tree, _, _) = sample();
        tree.root.transform =
            Transform::from_xyz(3.0, 4.0, -5.0).with_rotation(Quat::from_rotation_x(0.6));
        tree.root.children[0].transform =
            Transform::from_xyz(1.2, 6.0, -0.7).with_rotation(Quat::from_rotation_y(0.2));
        let before = serde_json::to_string(&tree).unwrap();
        for _ in 0..30 {
            resolve(&mut tree, &[]).unwrap();
        }
        assert_eq!(serde_json::to_string(&tree).unwrap(), before);
    }

    #[test]
    fn bounds_offset_follows_resize_and_drag_and_rejects_cycles_atomically() {
        let (mut t, a, b) = sample();
        let mut e = Editor::default();
        e.add_relation(
            &mut t,
            Relation {
                object: b,
                reference: Some(a),
                kind: RelationKind::Position {
                    axis: 1,
                    own: Anchor::Center,
                    target: Anchor::Max,
                    offset: 2.0,
                },
            },
        )
        .unwrap();
        assert_eq!(t.root.world_transform(b).unwrap().translation.y, 2.5);
        t.root.find_mut(a).unwrap().dimensions.size[1] = 6.0;
        resolve(&mut t, &e.relations).unwrap();
        assert_eq!(t.root.world_transform(b).unwrap().translation.y, 5.0);
        translate(&mut t, &mut e.relations, b, Vec3::Y);
        assert_eq!(t.root.world_transform(b).unwrap().translation.y, 6.0);
        let before = Document::capture(&t, &e).fingerprint();
        assert!(e
            .add_relation(
                &mut t,
                Relation {
                    object: a,
                    reference: Some(b),
                    kind: RelationKind::Orientation
                }
            )
            .is_err());
        assert_eq!(before, Document::capture(&t, &e).fingerprint());
    }
    #[test]
    fn nested_world_coordinates_orientation_and_serialization_survive_undo() {
        let (mut t, a, b) = sample();
        t.root.find_mut(a).unwrap().transform.rotation = Quat::from_rotation_z(1.0);
        let child = t.root.children.pop().unwrap();
        t.root.find_mut(a).unwrap().add_child(child);
        let mut e = Editor::default();
        e.add_relation(
            &mut t,
            Relation {
                object: b,
                reference: None,
                kind: RelationKind::Position {
                    axis: 0,
                    own: Anchor::Center,
                    target: Anchor::Center,
                    offset: 7.0,
                },
            },
        )
        .unwrap();
        assert!((t.root.world_transform(b).unwrap().translation.x - 7.0).abs() < 1e-5);
        let before = Document::capture(&t, &e);
        e.commit(before.clone());
        translate(&mut t, &mut e.relations, b, Vec3::X * 2.0);
        e.undo(&mut t);
        assert_eq!(
            before.fingerprint(),
            Document::capture(&t, &e).fingerprint()
        );
        e.redo(&mut t);
        assert!((t.root.world_transform(b).unwrap().translation.x - 9.0).abs() < 1e-5);
        let saved = Document::capture(&t, &e).fingerprint();
        let loaded = Document::parse(&saved).unwrap();
        assert!((loaded.tree.root.world_transform(b).unwrap().translation.x - 9.0).abs() < 1e-5);
    }
    #[test]
    fn snapping_preserves_offsets_and_hysteresis() {
        assert_eq!(3.0 + snap_delta(6.2, 5.0, true), 8.0);
        assert_eq!(snap_delta(-6.2, 5.0, true), -5.0);
        assert_eq!(snap_delta(6.2, 5.0, false), 6.2);
        assert_eq!(nice_step(0.021), 0.02);
        assert_eq!(adaptive_step(0.01, 0.5), 0.5);
        assert_eq!(adaptive_step(0.1, 0.5), 5.0);
    }
    #[test]
    fn deleting_reference_preserves_pose_and_duplicate_remaps_internal_relations() {
        let (mut t, a, b) = sample();
        let mut e = Editor::default();
        e.add_relation(
            &mut t,
            Relation {
                object: b,
                reference: Some(a),
                kind: RelationKind::Position {
                    axis: 0,
                    own: Anchor::Center,
                    target: Anchor::Center,
                    offset: 3.0,
                },
            },
        )
        .unwrap();
        e.selected = Some(a);
        e.delete_selected(&mut t);
        assert!(e.relations.is_empty());
        assert_eq!(t.root.world_transform(b).unwrap().translation.x, 3.0);
        e.selected = Some(b);
        e.duplicate(&mut t);
        assert_ne!(e.selected, Some(b));
        assert_eq!(t.root.children.len(), 2);
    }
}
