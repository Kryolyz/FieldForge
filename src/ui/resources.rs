use bevy::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::shapes::BooleanOperation;

static NEXT_NODE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Resource, Clone, serde::Serialize, serde::Deserialize)]
pub struct TreeNode {
    pub name: String,
    pub children: Vec<TreeNode>,
    pub collapsed: bool,
    pub primitive_type: PrimitiveType,
    #[serde(with = "transform_serde")]
    pub transform: Transform,
    #[serde(default)]
    pub dimensions: Dimensions,
    pub id: u64,
    pub operation: BooleanOperation,
    pub blend_radius: f64,
}

impl TreeNode {
    pub fn new(
        name: &str,
        primitive_type: PrimitiveType,
        transform: Transform,
        operation: BooleanOperation,
    ) -> Self {
        Self {
            name: name.to_string(),
            children: Vec::new(),
            collapsed: false,
            primitive_type,
            transform,
            dimensions: Dimensions::default(),
            id: NEXT_NODE_ID.fetch_add(1, Ordering::Relaxed),
            operation,
            blend_radius: 0.5,
        }
    }

    pub fn add_child(&mut self, child: Self) {
        self.children.push(child);
    }

    pub fn effective_operation(&self) -> BooleanOperation {
        if self.blend_radius.is_finite() && self.blend_radius > 0.0 {
            self.operation
        } else {
            self.operation.without_smoothing()
        }
    }
}

impl Default for TreeNode {
    fn default() -> Self {
        Self::new(
            "",
            PrimitiveType::default(),
            Transform::default(),
            BooleanOperation::Union,
        )
    }
}

#[derive(Resource, Clone, serde::Serialize, serde::Deserialize)]
pub struct Tree {
    pub root: TreeNode,
}

impl Tree {
    pub fn new(root_name: &str) -> Self {
        Self {
            root: TreeNode {
                name: root_name.to_string(),
                ..default()
            },
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Dimensions {
    pub size: [f32; 3],
    pub sphere_radius: f32,
    pub cylinder_radius: f32,
    pub cylinder_height: f32,
}
impl Default for Dimensions {
    fn default() -> Self {
        Self {
            size: [1.0; 3],
            sphere_radius: 1.0,
            cylinder_radius: 0.5,
            cylinder_height: 2.0,
        }
    }
}
impl TreeNode {
    pub fn find(&self, id: u64) -> Option<&Self> {
        if self.id == id {
            Some(self)
        } else {
            self.children.iter().find_map(|n| n.find(id))
        }
    }
    pub fn find_mut(&mut self, id: u64) -> Option<&mut Self> {
        if self.id == id {
            Some(self)
        } else {
            self.children.iter_mut().find_map(|n| n.find_mut(id))
        }
    }
    pub fn world_transform(&self, id: u64) -> Option<Transform> {
        fn walk(n: &TreeNode, id: u64, parent: Transform) -> Option<Transform> {
            let world = parent.mul_transform(n.transform);
            if n.id == id {
                return Some(world);
            }
            n.children.iter().find_map(|c| walk(c, id, world))
        }
        walk(self, id, Transform::IDENTITY)
    }
    pub fn parent_id(&self, id: u64) -> Option<u64> {
        if self.children.iter().any(|n| n.id == id) {
            return Some(self.id);
        }
        self.children.iter().find_map(|n| n.parent_id(id))
    }
    pub fn ids(&self) -> Vec<u64> {
        let mut ids = vec![self.id];
        for c in &self.children {
            ids.extend(c.ids());
        }
        ids
    }
    pub fn remove(&mut self, id: u64) {
        self.children.retain(|n| n.id != id);
        for c in &mut self.children {
            c.remove(id);
        }
    }
    pub fn renew_ids(&mut self) {
        self.id = NEXT_NODE_ID.fetch_add(1, Ordering::Relaxed);
        for c in &mut self.children {
            c.renew_ids();
        }
    }
    pub fn reserve_ids(&self) {
        if let Some(max) = self.ids().into_iter().max() {
            NEXT_NODE_ID.fetch_max(max.saturating_add(1), Ordering::Relaxed);
        }
    }
    pub fn half_size(&self) -> Vec3 {
        match self.primitive_type {
            PrimitiveType::Sphere => Vec3::splat(self.dimensions.sphere_radius),
            PrimitiveType::Cylinder => Vec3::new(
                self.dimensions.cylinder_radius,
                self.dimensions.cylinder_height / 2.0,
                self.dimensions.cylinder_radius,
            ),
            _ => Vec3::from_array(self.dimensions.size) / 2.0,
        }
    }
}
mod transform_serde {
    use bevy::prelude::*;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(t: &Transform, s: S) -> Result<S::Ok, S::Error> {
        (t.translation.to_array(), t.rotation.to_array()).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Transform, D::Error> {
        let (p, q): ([f32; 3], [f32; 4]) = Deserialize::deserialize(d)?;
        Ok(Transform::from_translation(Vec3::from_array(p)).with_rotation(Quat::from_array(q)))
    }
}
