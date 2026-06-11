use crate::config::ARENA_RADIUS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
        }
    }

    pub fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
        }
    }

    pub fn scale(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
        }
    }

    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn len(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn norm(self) -> Self {
        let l = self.len();
        if l < 1e-9 {
            Self::new(0.0, 0.0)
        } else {
            self.scale(1.0 / l)
        }
    }

    pub fn perp(self) -> Self {
        Self::new(-self.y, self.x)
    }

    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub a: Vec2,
    pub b: Vec2,
    pub inward: Vec2,
}

#[derive(Clone, Debug)]
pub struct Polygon {
    pub sides: usize,
    pub vertices: Vec<Vec2>,
    pub edges: Vec<Edge>,
}

impl Polygon {
    pub fn new(sides: usize) -> Self {
        let sides = sides.max(crate::config::MIN_SIDES);
        let vertices: Vec<Vec2> = (0..sides)
            .map(|i| {
                let angle = -std::f64::consts::FRAC_PI_2 + 2.0 * std::f64::consts::PI * i as f64 / sides as f64;
                Vec2::new(angle.cos() * ARENA_RADIUS, angle.sin() * ARENA_RADIUS)
            })
            .collect();

        let mut edges = Vec::with_capacity(sides);
        for i in 0..sides {
            let a = vertices[i];
            let b = vertices[(i + 1) % sides];
            let mid = Vec2::lerp(a, b, 0.5);
            let inward = mid.scale(-1.0).norm();
            edges.push(Edge { a, b, inward });
        }

        Self { sides, vertices, edges }
    }

    pub fn edge_mid_angle(&self, edge: usize) -> f64 {
        let v0 = self.vertices[edge];
        let v1 = self.vertices[(edge + 1) % self.sides];
        let mid = Vec2::lerp(v0, v1, 0.5);
        mid.y.atan2(mid.x)
    }

    pub fn edge_length(&self, edge: usize) -> f64 {
        if self.sides == 0 {
            return 0.0;
        }
        let e = &self.edges[edge % self.sides];
        e.a.sub(e.b).len()
    }

    pub fn point_on_edge(&self, edge: usize, t: f64) -> Vec2 {
        let e = &self.edges[edge % self.sides];
        Vec2::lerp(e.a, e.b, t.clamp(0.0, 1.0))
    }

    pub fn contains(&self, p: Vec2) -> bool {
        let mut inside = false;
        let n = self.vertices.len();
        let mut j = n - 1;
        for i in 0..n {
            let vi = self.vertices[i];
            let vj = self.vertices[j];
            if ((vi.y > p.y) != (vj.y > p.y))
                && (p.x < (vj.x - vi.x) * (p.y - vi.y) / (vj.y - vi.y + 1e-12) + vi.x)
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    pub fn clamp_inside(&self, p: Vec2, margin: f64) -> Vec2 {
        if self.contains(p) {
            return p;
        }
        let mut best = p;
        let mut best_dist = f64::MAX;
        for edge in &self.edges {
            let proj = project_point_segment(p, edge.a, edge.b);
            let inward = proj.add(edge.inward.scale(margin));
            if self.contains(inward) {
                let d = p.sub(inward).len();
                if d < best_dist {
                    best_dist = d;
                    best = inward;
                }
            }
        }
        best
    }
}

pub fn project_point_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let ab = b.sub(a);
    let t = ((p.sub(a).dot(ab)) / ab.dot(ab)).clamp(0.0, 1.0);
    Vec2::lerp(a, b, t)
}

pub fn reflect_velocity(v: Vec2, normal: Vec2) -> Vec2 {
    let n = normal.norm();
    v.sub(n.scale(2.0 * v.dot(n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_has_four_vertices() {
        let poly = Polygon::new(4);
        assert_eq!(poly.sides, 4);
        assert_eq!(poly.vertices.len(), 4);
    }

    #[test]
    fn center_is_inside() {
        let poly = Polygon::new(6);
        assert!(poly.contains(Vec2::new(0.0, 0.0)));
    }

    #[test]
    fn outside_is_outside() {
        let poly = Polygon::new(4);
        assert!(!poly.contains(Vec2::new(2.0, 2.0)));
    }
}
