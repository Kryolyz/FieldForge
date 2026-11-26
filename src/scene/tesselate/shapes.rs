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
                &na::geometry::Point3::new(radius, radius, radius)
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
                &na::geometry::Point3::new(half_dims.x, half_dims.y, half_dims.z)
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
                &na::geometry::Point3::new(radius, height / 2.0, radius)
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
                &na::geometry::Point3::new(-width / 1.0, -depth, -height / 1.0),
                &na::geometry::Point3::new(width / 1.0, depth, height / 1.0)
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
        let slope = self.height / self.depth;
        let d = p.y - slope * (p.z + self.depth / 2.0);
        let dx = p.x.abs() - self.width / 2.0;
        let dy = d;
        let dz = p.z.abs() - self.depth / 2.0;

        let outside_distance = na::Vector3::new(dx.max(0.0), dy.max(0.0), dz.max(0.0)).norm();
        let inside_distance = dx.min(0.0).min(dy.min(0.0)).min(dz.min(0.0)); // Corrected

        outside_distance + inside_distance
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
                &na::geometry::Point3::new(base_width / 2.0, height, base_width / 2.0)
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
        let d = p.y - slope * (p.x.abs() + p.z.abs());
        let dx = p.x.abs() - self.base_width / 2.0;
        let dy = d;
        let dz = p.z.abs() - self.base_width / 2.0;

        let outside_distance = na::Vector3::new(dx.max(0.0), dy.max(0.0), dz.max(0.0)).norm();
        let inside_distance = dx.min(0.0).max(dy.min(0.0)).max(dz.min(0.0));

        outside_distance + inside_distance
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
    let h = (0.5 + 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    d1 * (1.0 - h) + d2 * h - k * h * (1.0 - h)
}
pub fn smooth_intersection(d1: f64, d2: f64, k: f64) -> f64 {
    let h = (0.5 - 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    d1 * (1.0 - h) + d2 * h + k * h * (1.0 - h)
}
pub fn smooth_difference(d1: f64, d2: f64, k: f64) -> f64 {
    let h = (0.5 - 0.5 * (d2 + d1) / k).clamp(0.0, 1.0);
    d1 * (1.0 - h) - d2 * h + k * h * (1.0 - h)
}



#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoPrimitive, TryFromPrimitive, Hash)]
#[repr(u32)]
pub enum BooleanOperation {
    None,
    Difference,
    Intersection,
    SmoothDifference,
    SmoothIntersection,
    SmoothUnion,
    Union,
}

pub struct CompoundShape<'a> {
    pub root: &'a TreeNode,
}

impl<'a> CompoundShape<'a> {
    pub fn new(root: &TreeNode) -> CompoundShape {
        CompoundShape { root }
    }

    pub fn value(&self, p: &na::Point3<f64>) -> f64 {
        self.evaluate_node(&self.root, p)
    }

    fn evaluate_node(&self, node: &TreeNode, p: &na::Point3<f64>) -> f64 {
        let mut result = self.evaluate_primitive(node, p);
        for child in &node.children {
            let child_value = self.evaluate_node(child, p);
            result = match node.operation {
                BooleanOperation::Union => union(result, child_value),
                BooleanOperation::Intersection => intersection(result, child_value),
                BooleanOperation::Difference => difference(result, child_value),
                BooleanOperation::SmoothUnion => smooth_union(result, child_value, 0.5),
                BooleanOperation::SmoothIntersection => smooth_intersection(result, child_value, 0.5),
                BooleanOperation::SmoothDifference => smooth_difference(result, child_value, 0.5),
                BooleanOperation::None => result,
            };
        }
        result
    }

    fn evaluate_primitive(&self, node: &TreeNode, p: &na::Point3<f64>) -> f64 {
        match node.primitive_type {
            PrimitiveType::Sphere => {
                let sphere = Sphere::new(1.0); // You can adjust the parameters as needed
                sphere.value(p)
            }
            PrimitiveType::Cuboid => {
                let cuboid = Cuboid::new(na::Vector3::new(1.0, 1.0, 1.0)); // Adjust parameters as needed
                cuboid.value(p)
            }
            PrimitiveType::Cylinder => {
                let cylinder = Cylinder::new(0.5, 2.0); // Adjust parameters as needed
                cylinder.value(p)
            }
            PrimitiveType::Wedge => {
                let wedge = Wedge::new(1.0, 1.0, 1.0); // Adjust parameters as needed
                wedge.value(p)
            }
            PrimitiveType::Pyramid => {
                let pyramid = Pyramid::new(1.0, 1.0); // Adjust parameters as needed
                pyramid.value(p)
            }
            PrimitiveType::None => f64::MAX, // Default value for None
        }
    }
}

impl<'a> ImplicitFunction<f64> for CompoundShape<'a> {
    fn bbox(&self) -> &BoundingBox<f64> {
        // Calculate the bounding box for the compound shape
        &self.root.bbox
    }

    fn value(&self, p: &na::Point3<f64>) -> f64 {
        self.evaluate_node(&self.root, p)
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

        na::Vector3::new(nx, ny, nz).normalize()
    }
}