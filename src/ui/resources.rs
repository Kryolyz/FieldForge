use bevy::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::shapes::BooleanOperation;

static NEXT_NODE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Resource)]
pub struct TreeNode {
    pub name: String,
    pub children: Vec<TreeNode>,
    pub collapsed: bool,
    pub primitive_type: PrimitiveType,
    pub transform: Transform,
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

#[derive(Resource)]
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
