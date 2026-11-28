use nalgebra as na;
use num_enum::{IntoPrimitive, TryFromPrimitive};
use tessellation::{BoundingBox, ImplicitFunction};

use crate::ui::resources::TreeNode;

use super::resources::PrimitiveType;

// Sphere struct with parameters
pub struct Sphere {
    pub bbox: BoundingBox<f64>,
    pub radius: f64,
}

impl Sphere {
    pub fn new(radius: f64) -> Sphere {
        Sphere {
            bbox: BoundingBox::new(
                &na::geometry::Point3::new(-radius, -radius, -radius),
                &na::geometry::Point3::new(radius, radius, radius),
            ),
            radius,
        }
    }
}

impl ImplicitFunction<f64> for Sphere {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }
    fn value(&self, p: &na::Point3<f64>) -> f64 {
        return na::Vector3::new(p.x, p.y, p.z).norm() - self.radius;
    }
    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        return na::Vector3::new(p.x, p.y, p.z).normalize();
    }
}

// Cuboid struct with parameters
pub struct Cuboid {
    pub bbox: BoundingBox<f64>,
    pub dimensions: na::Vector3<f64>,
}

impl Cuboid {
    pub fn new(dimensions: na::Vector3<f64>) -> Cuboid {
        let half_dims = dimensions / 2.0;
        Cuboid {
            bbox: BoundingBox::new(
                &na::geometry::Point3::new(-half_dims.x, -half_dims.y, -half_dims.z),
                &na::geometry::Point3::new(half_dims.x, half_dims.y, half_dims.z),
            ),
            dimensions,
        }
    }
}

impl ImplicitFunction<f64> for Cuboid {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        let half_dims = self.dimensions / 2.0;
        let d = na::Vector3::new(
            p.x.abs() - half_dims.x,
            p.y.abs() - half_dims.y,
            p.z.abs() - half_dims.z,
        );

        let outside_distance = na::Vector3::new(d.x.max(0.0), d.y.max(0.0), d.z.max(0.0)).norm();
        let inside_distance = d.x.max(d.y).max(d.z).min(0.0);

        outside_distance + inside_distance
    }

    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        // Approximate normal calculation for a cuboid
        let half_dims = self.dimensions / 2.0;
        let mut normal = na::Vector3::new(0.0, 0.0, 0.0);
        if p.x.abs() > half_dims.x {
            normal.x = p.x.signum();
        }
        if p.y.abs() > half_dims.y {
            normal.y = p.y.signum();
        }
        if p.z.abs() > half_dims.z {
            normal.z = p.z.signum();
        }
        normal.normalize()
    }
}

// Cylinder struct with parameters
pub struct Cylinder {
    pub bbox: BoundingBox<f64>,
    pub radius: f64,
    pub height: f64,
}

impl Cylinder {
    pub fn new(radius: f64, height: f64) -> Cylinder {
        Cylinder {
            bbox: BoundingBox::new(
                &na::geometry::Point3::new(-radius, -height / 2.0, -radius),
                &na::geometry::Point3::new(radius, height / 2.0, radius),
            ),
            radius,
            height,
        }
    }
}

impl ImplicitFunction<f64> for Cylinder {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        let d = na::Vector2::new(p.x, p.z).norm() - self.radius;
        let h = p.y.abs() - self.height / 2.0;

        let outside_distance = na::Vector2::new(d.max(0.0), h.max(0.0)).norm();
        let inside_distance = d.min(0.0).max(h.min(0.0));

        outside_distance + inside_distance
    }

    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        // Approximate normal calculation for a cylinder
        let d = na::Vector2::new(p.x, p.z).normalize();
        let mut normal = na::Vector3::new(d.x, 0.0, d.y);
        if p.y.abs() > self.height / 2.0 {
            normal.y = p.y.signum();
        }
        normal.normalize()
    }
}

pub struct Wedge {
    pub bbox: BoundingBox<f64>,
    pub width: f64,
    pub height: f64,
    pub depth: f64,
}

impl Wedge {
    pub fn new(width: f64, height: f64, depth: f64) -> Wedge {
        Wedge {
            bbox: BoundingBox::new(
                &na::geometry::Point3::new(-width / 2.0, -height / 2.0, -depth / 2.0),
                &na::geometry::Point3::new(width / 2.0, height / 2.0, depth / 2.0),
            ),
            width,
            height,
            depth,
        }
    }
}

impl ImplicitFunction<f64> for Wedge {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        let q = na::Vector3::new(
            p.x.abs() - self.width / 2.0,
            p.y.abs() - self.height / 2.0,
            p.z.abs() - self.depth / 2.0,
        );
        let slope = self.height / self.depth;
        q.x.max(q.y)
            .max(q.z)
            .max((p.y - slope * p.z) / (1.0 + slope * slope).sqrt())
    }
    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        // Approximate normal calculation for a wedge
        let slope = self.height / self.depth;
        let mut normal = na::Vector3::new(0.0, 1.0, -slope).normalize();
        if p.x.abs() > self.width / 2.0 {
            normal.x = p.x.signum();
        }
        if p.z.abs() > self.depth / 2.0 {
            normal.z = p.z.signum();
        }
        normal.normalize()
    }
}

pub struct Pyramid {
    pub bbox: BoundingBox<f64>,
    pub base_width: f64,
    pub height: f64,
}

impl Pyramid {
    pub fn new(base_width: f64, height: f64) -> Pyramid {
        Pyramid {
            bbox: BoundingBox::new(
                &na::geometry::Point3::new(-base_width / 2.0, 0.0, -base_width / 2.0),
                &na::geometry::Point3::new(base_width / 2.0, height, base_width / 2.0),
            ),
            base_width,
            height,
        }
    }
}

impl ImplicitFunction<f64> for Pyramid {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        let slope = self.height / (self.base_width / 2.0);
        (-p.y)
            .max((p.y + slope * p.x.abs() - self.height) / (1.0 + slope * slope).sqrt())
            .max((p.y + slope * p.z.abs() - self.height) / (1.0 + slope * slope).sqrt())
    }
    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        // Approximate normal calculation for a pyramid
        let slope = self.height / (self.base_width / 2.0);
        let mut normal = na::Vector3::new(p.x.signum(), slope, p.z.signum()).normalize();
        if p.y > self.height {
            normal.y = 1.0;
        }
        normal.normalize()
    }
}

pub fn union(d1: f64, d2: f64) -> f64 {
    d1.min(d2)
}
pub fn intersection(d1: f64, d2: f64) -> f64 {
    d1.max(d2)
}
pub fn difference(d1: f64, d2: f64) -> f64 {
    d1.max(-d2)
}
pub fn smooth_union(d1: f64, d2: f64, k: f64) -> f64 {
    if !k.is_finite() || k <= 0.0 {
        return union(d1, d2);
    }
    let h = (0.5 + 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    d2 * (1.0 - h) + d1 * h - k * h * (1.0 - h)
}
pub fn smooth_intersection(d1: f64, d2: f64, k: f64) -> f64 {
    if !k.is_finite() || k <= 0.0 {
        return intersection(d1, d2);
    }
    let h = (0.5 - 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    d2 * (1.0 - h) + d1 * h + k * h * (1.0 - h)
}
pub fn smooth_difference(d1: f64, d2: f64, k: f64) -> f64 {
    if !k.is_finite() || k <= 0.0 {
        return difference(d1, d2);
    }
    let h = (0.5 - 0.5 * (d2 + d1) / k).clamp(0.0, 1.0);
    d1 * (1.0 - h) - d2 * h + k * h * (1.0 - h)
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    IntoPrimitive,
    TryFromPrimitive,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
#[repr(u32)]
pub enum BooleanOperation {
    None,
    Difference,
    Intersection,
    SmoothDifference,
    SmoothIntersection,
    SmoothUnion,
    Union,
    ExclusiveOr,
}

impl BooleanOperation {
    pub const EDITOR_OPTIONS: [(Self, &'static str); 8] = [
        (Self::Union, "Union"),
        (Self::Difference, "Difference"),
        (Self::Intersection, "Intersection"),
        (Self::ExclusiveOr, "Exclusive OR"),
        (Self::SmoothUnion, "Smooth union"),
        (Self::SmoothDifference, "Smooth difference"),
        (Self::SmoothIntersection, "Smooth intersection"),
        (Self::None, "Ignore children"),
    ];

    pub fn label(self) -> &'static str {
        Self::EDITOR_OPTIONS
            .iter()
            .find_map(|&(operation, label)| (operation == self).then_some(label))
            .expect("every Boolean operation has a label")
    }

    pub fn is_smooth(self) -> bool {
        self != self.without_smoothing()
    }

    pub fn without_smoothing(self) -> Self {
        match self {
            Self::SmoothUnion => Self::Union,
            Self::SmoothDifference => Self::Difference,
            Self::SmoothIntersection => Self::Intersection,
            operation => operation,
        }
    }
}

pub struct CompoundShape {
    primitive: Option<Box<dyn ImplicitFunction<f64>>>,
    children: Vec<Self>,
    operation: BooleanOperation,
    blend_radius: f64,
    local_to_parent: na::Isometry3<f64>,
    bbox: BoundingBox<f64>,
}

impl CompoundShape {
    pub fn new(node: &TreeNode) -> Option<Self> {
        let primitive: Option<Box<dyn ImplicitFunction<f64>>> = match node.primitive_type {
            PrimitiveType::Sphere => {
                Some(Box::new(Sphere::new(node.dimensions.sphere_radius as f64)))
            }
            PrimitiveType::Cuboid => Some(Box::new(Cuboid::new(na::Vector3::new(
                node.dimensions.size[0] as f64,
                node.dimensions.size[1] as f64,
                node.dimensions.size[2] as f64,
            )))),
            PrimitiveType::Cylinder => Some(Box::new(Cylinder::new(
                node.dimensions.cylinder_radius as f64,
                node.dimensions.cylinder_height as f64,
            ))),
            PrimitiveType::Wedge => Some(Box::new(Wedge::new(
                node.dimensions.size[0] as f64,
                node.dimensions.size[1] as f64,
                node.dimensions.size[2] as f64,
            ))),
            PrimitiveType::Pyramid => Some(Box::new(Pyramid::new(
                node.dimensions.size[0] as f64,
                node.dimensions.size[1] as f64,
            ))),
            PrimitiveType::None => None,
        };
        let operation = node.effective_operation();
        let children: Vec<_> = if operation == BooleanOperation::None {
            Vec::new()
        } else {
            node.children.iter().filter_map(Self::new).collect()
        };
        let mut bounds = primitive
            .iter()
            .map(|shape| shape.bbox())
            .chain(children.iter().map(|child| &child.bbox));
        let mut bbox = bounds.next()?.clone();
        for operand in bounds {
            bbox = bbox.union(operand);
            if operation == BooleanOperation::SmoothUnion {
                bbox.dilate(node.blend_radius);
            }
        }

        let translation = node.transform.translation.as_dvec3();
        let rotation = node.transform.rotation.as_dquat();
        let local_to_parent = na::Isometry3::from_parts(
            na::Translation3::new(translation.x, translation.y, translation.z),
            na::UnitQuaternion::new_normalize(na::Quaternion::new(
                rotation.w, rotation.x, rotation.y, rotation.z,
            )),
        );
        let bbox = bbox.transform(&local_to_parent.to_homogeneous());
        Some(Self {
            primitive,
            children,
            operation,
            blend_radius: node.blend_radius,
            local_to_parent,
            bbox,
        })
    }
}

impl ImplicitFunction<f64> for CompoundShape {
    fn bbox(&self) -> &BoundingBox<f64> {
        &self.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        let local_point = self.local_to_parent.inverse_transform_point(p);
        let mut children = self.children.iter();
        let mut result = match &self.primitive {
            Some(primitive) => primitive.value(&local_point),
            None => children.next().expect("nonempty shape").value(&local_point),
        };
        for child in children {
            let child_value = child.value(&local_point);
            result = match self.operation {
                BooleanOperation::Union => union(result, child_value),
                BooleanOperation::Intersection => intersection(result, child_value),
                BooleanOperation::Difference => difference(result, child_value),
                BooleanOperation::ExclusiveOr => {
                    difference(result, child_value).min(difference(child_value, result))
                }
                BooleanOperation::SmoothUnion => {
                    smooth_union(result, child_value, self.blend_radius)
                }
                BooleanOperation::SmoothIntersection => {
                    smooth_intersection(result, child_value, self.blend_radius)
                }
                BooleanOperation::SmoothDifference => {
                    smooth_difference(result, child_value, self.blend_radius)
                }
                BooleanOperation::None => result,
            };
        }
        result
    }

    fn normal(&self, p: &na::Point3<f64>) -> na::Vector3<f64> {
        // Approximate normal calculation for the compound shape
        let epsilon = 1e-5;
        let dx = na::Vector3::new(epsilon, 0.0, 0.0);
        let dy = na::Vector3::new(0.0, epsilon, 0.0);
        let dz = na::Vector3::new(0.0, 0.0, epsilon);

        let nx = self.value(&(p + dx)) - self.value(&(p - dx));
        let ny = self.value(&(p + dy)) - self.value(&(p - dy));
        let nz = self.value(&(p + dz)) - self.value(&(p - dz));

        na::Vector3::new(nx, ny, nz)
            .try_normalize(1e-12)
            .unwrap_or_else(na::Vector3::z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Transform;

    #[test]
    fn smooth_operations_match_hard_limits_and_have_continuous_first_derivatives() {
        let k = 0.5;
        for (a, b) in [(-1.0, 2.0), (2.0, -1.0), (0.7, 2.0), (-2.0, -0.7)] {
            assert_eq!(smooth_union(a, b, k), union(a, b));
            assert_eq!(smooth_intersection(a, b, k), intersection(a, b));
            assert_eq!(smooth_union(a, b, 0.0), union(a, b));
            assert_eq!(smooth_intersection(a, b, 0.0), intersection(a, b));
            assert_eq!(smooth_difference(a, b, 0.0), difference(a, b));
        }
        for i in -40..=40 {
            let a = i as f64 / 20.0;
            assert!((smooth_union(a, 0.0, k) + smooth_intersection(-a, 0.0, k)).abs() < 1e-12);
            assert!((smooth_difference(a, 0.2, k) - smooth_intersection(a, -0.2, k)).abs() < 1e-12);
            assert!((smooth_union(a, 0.2, k) - smooth_union(0.2, a, k)).abs() < 1e-12);
        }
        let eps = 1e-6;
        for f in [smooth_union, smooth_intersection] {
            for seam in [-k, k] {
                let left = (f(seam, 0.0, k) - f(seam - eps, 0.0, k)) / eps;
                let right = (f(seam + eps, 0.0, k) - f(seam, 0.0, k)) / eps;
                assert!((left - right).abs() < 1e-5);
            }
        }
        assert_eq!(smooth_union(0.0, 0.0, k), -k / 4.0);
        assert_eq!(smooth_intersection(0.0, 0.0, k), k / 4.0);
    }

    #[test]
    fn compound_boolean_operations_combine_overlapping_spheres() {
        let mut node = TreeNode::new(
            "Base",
            PrimitiveType::Sphere,
            Transform::IDENTITY,
            BooleanOperation::Union,
        );
        node.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            transform: Transform::from_xyz(1.2, 0.0, 0.0),
            ..Default::default()
        });
        for (operation, expected) in [
            (BooleanOperation::Union, [true, true, true, false]),
            (BooleanOperation::Difference, [true, false, false, false]),
            (BooleanOperation::Intersection, [false, true, false, false]),
            (BooleanOperation::ExclusiveOr, [true, false, true, false]),
        ] {
            node.operation = operation;
            let shape = CompoundShape::new(&node).unwrap();
            let inside =
                [0.0, 0.6, 1.2, 3.0].map(|x| shape.value(&na::Point3::new(x, 0.0, 0.0)) < 0.0);
            assert_eq!(inside, expected, "{operation:?}");
        }

        node.operation = BooleanOperation::SmoothUnion;
        node.children[0].transform.translation.x = 2.1;
        let midpoint = na::Point3::new(1.05, 0.0, 0.0);
        assert!(CompoundShape::new(&node).unwrap().value(&midpoint) < 0.0);
        node.blend_radius = 0.0;
        assert!(CompoundShape::new(&node).unwrap().value(&midpoint) > 0.0);
    }
}
