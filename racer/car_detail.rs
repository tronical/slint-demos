// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

// cSpell: ignore camber coaming NACA pylons strakes swan undercut

//! High quality's race car, see `car.wgsl` for its materials and livery.
//!
//! Its parts sit in the same places as the ones in `car_model.rs`, so both share the
//! wheels' places and the lights.

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec2, Vec3};

use crate::car_model::{WHEELS, superellipse};
use crate::cars::WHEEL_RADIUS;
use crate::geometry;
use crate::renderer::Geometry;
use crate::textures::smoothstep;
use crate::world::hex;

/// The surfaces `car.wgsl` tells apart, as the `v` of their vertices. The `u` is the share
/// of the surroundings that reach the vertex past the car's other parts.
#[derive(Clone, Copy)]
enum Surface {
    /// In the team color, with the livery.
    Paint = 0,
    Carbon = 1,
    Metal = 2,
    /// A tire, with its lettering.
    Rubber = 3,
    Glass = 4,
    Matte = 5,
    Helmet = 6,
    /// A wheel's cover, with slots.
    Cover = 7,
    /// Like the paint, for the wings and their plates.
    Wing = 8,
}

/// How finely the meshes follow the car's shape.
#[derive(Clone, Copy, PartialEq)]
pub enum Detail {
    Full,
    /// Half the points in each direction, for cars that are small on screen.
    Half,
}

impl Detail {
    fn count(self, full: usize) -> usize {
        if self == Detail::Full { full } else { (full / 2).max(3) }
    }

    fn spacing(self) -> f32 {
        if self == Detail::Full { 1.0 } else { 2.0 }
    }
}

pub struct DetailedMeshes {
    pub body: Geometry,
    /// A wheel of radius 1 and width 1 around the Y axis.
    pub wheel: Geometry,
}

/// The cockpit's opening, as in `car.wgsl`: its center along the car and its half size.
const COCKPIT_Z: f32 = -0.02;
const COCKPIT_HALF: Vec2 = Vec2::new(0.235, 0.42);
const COCKPIT_EXPONENT: f32 = 2.6;

/// The curve through `keys` at `at`, each key with its place first. It stays between
/// neighboring keys, so a shape has no bulges that its keys don't have.
fn curve<const N: usize>(keys: &[[f32; N]], at: f32) -> [f32; N] {
    let i = keys.partition_point(|key| key[0] <= at).clamp(1, keys.len() - 1);
    let (a, b) = (&keys[i - 1], &keys[i]);
    let h = b[0] - a[0];
    let t = ((at - a[0]) / h).clamp(0.0, 1.0);
    let slope = |k: usize, c: usize| (keys[k + 1][c] - keys[k][c]) / (keys[k + 1][0] - keys[k][0]);
    // The tangent at a key: the harmonic mean of the slopes beside it, or flat at a turn.
    let tangent = |k: usize, c: usize| match k {
        0 => slope(0, c),
        k if k == keys.len() - 1 => slope(k - 1, c),
        k => {
            let (before, after) = (slope(k - 1, c), slope(k, c));
            if before * after <= 0.0 { 0.0 } else { 2.0 * before * after / (before + after) }
        }
    };
    std::array::from_fn(|c| {
        if c == 0 {
            return at;
        }
        let (t2, t3) = (t * t, t * t * t);
        a[c] * (2.0 * t3 - 3.0 * t2 + 1.0)
            + tangent(i - 1, c) * h * (t3 - 2.0 * t2 + t)
            + b[c] * (3.0 * t2 - 2.0 * t3)
            + tangent(i, c) * h * (t3 - t2)
    })
}

/// Points through `keys`, `steps` between each two.
fn smooth_path(detail: Detail, keys: &[Vec3], steps: usize) -> Vec<Vec3> {
    let steps = detail.count(steps);
    let last = keys.len() - 1;
    let mut points = Vec::new();
    for i in 0..last {
        let [p0, p1, p2, p3] =
            [keys[i.saturating_sub(1)], keys[i], keys[i + 1], keys[(i + 2).min(last)]];
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            points.push(p1.cubic_hermite(p2, t, (p2 - p0) / 2.0, (p3 - p1) / 2.0));
        }
    }
    points.push(keys[last]);
    points
}

trait CubicHermite {
    fn cubic_hermite(self, to: Self, t: f32, tangent: Self, to_tangent: Self) -> Self;
}

impl CubicHermite for Vec3 {
    fn cubic_hermite(self, to: Self, t: f32, tangent: Self, to_tangent: Self) -> Self {
        let (t2, t3) = (t * t, t * t * t);
        self * (2.0 * t3 - 3.0 * t2 + 1.0)
            + tangent * (t3 - 2.0 * t2 + t)
            + to * (3.0 * t2 - 2.0 * t3)
            + to_tangent * (t3 - t2)
    }
}

/// A cross-section: rounded by `top_exponent` above `middle`, where it's widest, and by
/// `bottom_exponent` below, both as in `superellipse`. Below 2 the sides cut in.
struct Section {
    center_x: f32,
    half_width: f32,
    bottom: f32,
    middle: f32,
    top: f32,
    top_exponent: f32,
    bottom_exponent: f32,
}

impl Section {
    /// `sides` points around the section, evenly apart.
    fn points(&self, sides: usize) -> Vec<Vec2> {
        const STEPS: usize = 360;
        let outline: Vec<Vec2> = (0..=STEPS)
            .map(|k| {
                let angle = k as f32 / STEPS as f32 * TAU;
                let (exponent, height) = if angle < PI {
                    (self.top_exponent, self.top - self.middle)
                } else {
                    (self.bottom_exponent, self.middle - self.bottom)
                };
                let p = superellipse(angle, exponent);
                Vec2::new(self.center_x + p.x * self.half_width, self.middle + p.y * height)
            })
            .collect();
        let length: f32 = outline.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
        let mut points = Vec::with_capacity(sides);
        let mut passed = 0.0;
        for pair in outline.windows(2) {
            let step = pair[0].distance(pair[1]);
            while points.len() < sides {
                let wanted = points.len() as f32 / sides as f32 * length;
                if wanted > passed + step {
                    break;
                }
                points.push(pair[0].lerp(pair[1], (wanted - passed) / step.max(1e-9)));
            }
            passed += step;
        }
        while points.len() < sides {
            points.push(outline[0]);
        }
        points
    }

    fn at(self, z: f32, sides: usize) -> Vec<Vec3> {
        self.points(sides).into_iter().map(|p| p.extend(z)).collect()
    }
}

/// Splits the vertices where faces meet at more than `angle` radians, and averages the
/// normals of the others.
fn crease_normals(geometry: &mut Geometry, angle: f32) {
    let limit = angle.cos();
    let faces: Vec<Vec3> = geometry
        .indices
        .chunks(3)
        .map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(geometry.positions[t[k] as usize]));
            (b - a).cross(c - a)
        })
        .collect();
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); geometry.positions.len()];
    for (face, triangle) in geometry.indices.chunks(3).enumerate() {
        for &index in triangle {
            around[index as usize].push(face);
        }
    }
    let mut result = Geometry::default();
    let mut made: Vec<Vec<(Vec3, u32)>> = vec![Vec::new(); geometry.positions.len()];
    for (face, triangle) in geometry.indices.chunks(3).enumerate() {
        if faces[face].length_squared() < 1e-16 {
            continue;
        }
        let own = faces[face].normalize();
        for &index in triangle {
            let i = index as usize;
            let normal = around[i]
                .iter()
                .map(|&other| faces[other])
                .filter(|other| other.normalize_or_zero().dot(own) > limit)
                .sum::<Vec3>()
                .normalize_or(own);
            let known = made[i].iter().find(|(n, _)| n.dot(normal) > 0.9999);
            let new = known.map_or(result.positions.len() as u32, |&(_, new)| new);
            if known.is_none() {
                made[i].push((normal, new));
                result.positions.push(geometry.positions[i]);
                result.normals.push(normal.to_array());
            }
            result.indices.push(new);
        }
    }
    *geometry = result;
}

/// The closed surface around `rows` of points, each a ring around the shape. Faces that
/// meet at more than `crease` radians keep a sharp edge.
fn skin(rows: &[Vec<Vec3>], crease: f32) -> Geometry {
    surface(rows, crease, true)
}

/// Like `skin`, but only with `closed` ends.
fn surface(rows: &[Vec<Vec3>], crease: f32, closed: bool) -> Geometry {
    let mut geometry = Geometry::default();
    let sides = rows[0].len() as u32;
    let center = |row: &[Vec3]| row.iter().sum::<Vec3>() / row.len() as f32;
    for row in rows {
        geometry.positions.extend(row.iter().map(|p| p.to_array()));
    }
    let ends = [center(&rows[0]), center(&rows[rows.len() - 1])];
    geometry.positions.extend(ends.map(|p| p.to_array()));
    for r in 0..rows.len() as u32 - 1 {
        for k in 0..sides {
            let (a, a1) = (r * sides + k, r * sides + (k + 1) % sides);
            geometry.indices.extend([a, a1, a + sides, a1, a1 + sides, a + sides]);
        }
    }
    let (start, end, last) =
        (rows.len() as u32 * sides, rows.len() as u32 * sides + 1, (rows.len() as u32 - 1) * sides);
    for k in 0..if closed { sides } else { 0 } {
        let next = (k + 1) % sides;
        geometry.indices.extend([start, next, k]);
        geometry.indices.extend([end, last + k, last + next]);
    }
    // The signed volume tells whether the faces look outward.
    let position = |i: u32| Vec3::from(geometry.positions[i as usize]);
    let volume: f32 = geometry
        .indices
        .chunks(3)
        .map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| position(t[k]) - ends[0]);
            a.dot(b.cross(c))
        })
        .sum();
    if volume < 0.0 {
        for triangle in geometry.indices.chunks_mut(3) {
            triangle.swap(1, 2);
        }
    }
    crease_normals(&mut geometry, crease);
    geometry
}

/// A tube along `points`, `half_width` wide sideways and `half_height` high.
fn tube(
    detail: Detail,
    points: &[Vec3],
    half_width: f32,
    half_height: f32,
    sides: usize,
) -> Geometry {
    let sides = detail.count(sides);
    let last = points.len() - 1;
    let rows: Vec<Vec<Vec3>> = (0..=last)
        .map(|i| {
            let along = (points[(i + 1).min(last)] - points[i.saturating_sub(1)]).normalize();
            let side = if along.y.abs() > 0.95 { Vec3::X } else { along.cross(Vec3::Y) };
            let side = (side - along * side.dot(along)).normalize();
            let up = side.cross(along);
            (0..sides)
                .map(|k| {
                    let (sin, cos) = (k as f32 / sides as f32 * TAU).sin_cos();
                    points[i] + side * cos * half_width + up * sin * half_height
                })
                .collect()
        })
        .collect();
    skin(&rows, 1.2)
}

/// A suspension arm from `a` to `b` with a flat, wing-like profile along the car.
fn arm(detail: Detail, a: Vec3, b: Vec3, chord: f32) -> Geometry {
    let sides = detail.count(12);
    let along = (b - a).normalize();
    let back = (Vec3::Z - along * along.z).normalize();
    let up = back.cross(along);
    let rows = [a, b].map(|end| {
        (0..sides)
            .map(|k| {
                let (sin, cos) = (k as f32 / sides as f32 * TAU).sin_cos();
                end + back * cos * chord / 2.0 + up * sin * chord * 0.16
            })
            .collect()
    });
    skin(&rows, 1.2)
}

/// A wing's profile at one place along its span.
#[derive(Clone, Copy)]
struct Station {
    /// The leading edge.
    front: Vec3,
    chord: f32,
    /// How steep the wing rises to the back, in radians.
    angle: f32,
    /// Its thickest and most curved parts, as shares of the chord.
    thickness: f32,
    camber: f32,
}

/// A wing through `stations`, curved downward to press the car onto the road.
fn wing(detail: Detail, stations: &[Station]) -> Geometry {
    let half = detail.count(8);
    let rows: Vec<Vec<Vec3>> = stations
        .iter()
        .map(|s| {
            let (sin, cos) = s.angle.sin_cos();
            (0..half * 2)
                .map(|k| {
                    let upper = k < half;
                    let step = if upper { k } else { 2 * half - k } as f32 / half as f32;
                    let x = (1.0 - (step * PI).cos()) / 2.0;
                    // The thickness of the NACA four-digit profiles.
                    let depth = 5.0
                        * s.thickness
                        * (0.2969 * x.sqrt() - 0.126 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
                            - 0.09 * x.powi(4));
                    let y = -s.camber * 4.0 * x * (1.0 - x) + if upper { depth } else { -depth };
                    let (z, y) = (x * s.chord, y * s.chord);
                    s.front + Vec3::new(0.0, y * cos + z * sin, z * cos - y * sin)
                })
                .collect()
        })
        .collect();
    skin(&rows, 1.0)
}

/// A plate standing along the car, `thickness` thick, inside `outline` of places along the
/// car and heights. `x` gives its place across the car for each point.
fn plate(outline: &[[f32; 2]], thickness: f32, x: impl Fn(f32, f32) -> f32) -> Geometry {
    let rows = [-0.5, 0.5].map(|side| {
        outline.iter().map(|&[z, y]| Vec3::new(x(z, y) + side * thickness, y, z)).collect()
    });
    skin(&rows, 0.5)
}

fn ellipsoid(detail: Detail, center: Vec3, size: Vec3) -> Geometry {
    let (rings, sides) = (detail.count(14), detail.count(24));
    let rows: Vec<Vec<Vec3>> = (1..rings)
        .map(|r| {
            let (sin_lat, cos_lat) = (r as f32 / rings as f32 * PI).sin_cos();
            (0..sides)
                .map(|s| {
                    let (sin, cos) = (s as f32 / sides as f32 * TAU).sin_cos();
                    center + Vec3::new(sin_lat * cos, cos_lat, sin_lat * sin) * size
                })
                .collect()
        })
        .collect();
    skin(&rows, 1.2)
}

/// A box with rounded edges, made of a superellipse swept along `z`.
fn rounded_box(detail: Detail, center: Vec3, half: Vec3) -> Geometry {
    let sides = detail.count(20);
    let rows: Vec<Vec<Vec3>> = [(-1.0, 0.8), (-0.8, 1.0), (0.8, 1.0), (1.0, 0.8)]
        .map(|(z, share): (f32, f32)| {
            (0..sides)
                .map(|k| {
                    let p = superellipse(k as f32 / sides as f32 * TAU, 5.0);
                    center + Vec3::new(p.x * half.x * share, p.y * half.y * share, z * half.z)
                })
                .collect()
        })
        .into();
    skin(&rows, 0.6)
}

/// A surface turned around the Y axis through `profile` of radii and heights.
fn lathe(detail: Detail, profile: &[[f32; 2]], crease: f32, closed: bool) -> Geometry {
    let segments = detail.count(48);
    let rows: Vec<Vec<Vec3>> = profile
        .iter()
        .map(|&[radius, y]| {
            (0..segments)
                .map(|s| {
                    let (sin, cos) = (s as f32 / segments as f32 * TAU).sin_cos();
                    Vec3::new(radius * cos, y, radius * sin)
                })
                .collect()
        })
        .collect();
    surface(&rows, crease, closed)
}

fn add(target: &mut Geometry, mut part: Geometry, surface: Surface, color: Vec3) {
    part.uvs = vec![[1.0, surface as u32 as f32]; part.positions.len()];
    part.colors = vec![Vec3::ONE.to_array(); part.positions.len()];
    geometry::append(target, &part, (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), color);
}

/// Adds `part` and its mirror image on the car's other side.
fn add_both(target: &mut Geometry, part: Geometry, surface: Surface, color: Vec3) {
    let mut mirrored = part.clone();
    for vector in mirrored.positions.iter_mut().chain(&mut mirrored.normals) {
        vector[0] = -vector[0];
    }
    for triangle in mirrored.indices.chunks_mut(3) {
        triangle.swap(1, 2);
    }
    add(target, part, surface, color);
    add(target, mirrored, surface, color);
}

/// Where `x` and `z` are in the cockpit's opening: 0 in its center, 1 on its edge.
fn in_cockpit(x: f32, z: f32) -> f32 {
    let p = Vec2::new(x, z - COCKPIT_Z).abs() / COCKPIT_HALF;
    (p.x.powf(COCKPIT_EXPONENT) + p.y.powf(COCKPIT_EXPONENT)).powf(1.0 / COCKPIT_EXPONENT)
}

/// The nose and the monocoque down to the tail, at `z`.
fn body_section(z: f32) -> Section {
    let [_, half_width, bottom, middle, top, top_exponent, bottom_exponent] = curve(
        &[
            [-2.42, 0.05, 0.155, 0.18, 0.205, 2.2, 2.2],
            [-2.36, 0.09, 0.14, 0.19, 0.235, 2.3, 2.3],
            [-2.2, 0.115, 0.145, 0.22, 0.285, 2.5, 2.5],
            [-1.9, 0.135, 0.17, 0.28, 0.365, 2.8, 2.6],
            [-1.5, 0.165, 0.2, 0.34, 0.455, 3.2, 2.8],
            [-1.1, 0.205, 0.21, 0.38, 0.53, 3.5, 2.6],
            [-0.75, 0.265, 0.18, 0.41, 0.59, 3.6, 2.2],
            [-0.45, 0.32, 0.14, 0.43, 0.64, 3.6, 2.0],
            [-0.1, 0.35, 0.11, 0.44, 0.665, 3.6, 2.0],
            [0.35, 0.35, 0.1, 0.44, 0.68, 3.4, 2.0],
            [0.7, 0.32, 0.1, 0.42, 0.63, 2.8, 2.0],
            [1.1, 0.24, 0.11, 0.36, 0.52, 2.4, 2.0],
            [1.5, 0.16, 0.14, 0.31, 0.42, 2.4, 2.0],
            [2.02, 0.085, 0.26, 0.33, 0.385, 3.0, 3.0],
        ],
        z,
    );
    Section { center_x: 0.0, half_width, bottom, middle, top, top_exponent, bottom_exponent }
}

fn body(detail: Detail) -> Geometry {
    // Closer together around the cockpit's opening.
    let mut places = Vec::new();
    let mut z = -2.42;
    while z < 2.02 {
        places.push(z);
        let near_cockpit = (z - COCKPIT_Z).abs() < COCKPIT_HALF.y + 0.05;
        z += if z < -2.3 || near_cockpit { 0.03 } else { 0.09 } * detail.spacing();
    }
    places.push(2.02);
    let rows: Vec<Vec<Vec3>> = places
        .iter()
        .map(|&z| {
            let mut row = body_section(z).at(z, detail.count(64));
            for p in &mut row {
                let inside = in_cockpit(p.x, z);
                if p.y > 0.46 && inside < 1.0 {
                    p.y += (0.4 - p.y) * smoothstep(1.0, 0.9, inside);
                }
            }
            row
        })
        .collect();
    skin(&rows, 1.2)
}

/// The padded edge around the cockpit's opening, which rises beside the driver's helmet.
fn coaming(detail: Detail) -> Geometry {
    let steps = detail.count(72);
    let points: Vec<Vec3> = (0..=steps)
        .map(|k| {
            let p = superellipse(k as f32 / steps as f32 * TAU, COCKPIT_EXPONENT) * COCKPIT_HALF;
            let z = COCKPIT_Z + p.y;
            let s = body_section(z);
            let across = (p.x / s.half_width).abs().powf(s.top_exponent);
            let y = s.middle + (s.top - s.middle) * (1.0 - across).powf(1.0 / s.top_exponent);
            Vec3::new(p.x, y + 0.004 + 0.03 * smoothstep(-0.1, 0.3, z), z)
        })
        .collect();
    tube(detail, &points, 0.017, 0.02, 10)
}

/// A shell from a dark inlet, over its lip, and along `places`.
fn intake(
    detail: Detail,
    section: impl Fn(f32) -> Section,
    front: f32,
    back: f32,
    sides: usize,
) -> [Geometry; 2] {
    let sides = detail.count(sides);
    let scaled = |z: f32, share: f32| {
        let row = section(front).at(z, sides);
        let center = row.iter().sum::<Vec3>() / sides as f32;
        row.iter()
            .map(|p| (center + (*p - center) * Vec3::new(share, share, 1.0)).with_z(z))
            .collect::<Vec<_>>()
    };
    let inlet = skin(&[scaled(front + 0.02, 0.88), scaled(front + 0.024, 0.88)], 0.5);
    let count = ((back - front) / 0.085 / detail.spacing()).ceil() as usize;
    let mut rows =
        vec![scaled(front + 0.05, 0.86), scaled(front + 0.012, 0.88), scaled(front, 0.94)];
    rows.extend((0..=count).map(|k| {
        let z = front + 0.012 + (back - front - 0.012) * k as f32 / count as f32;
        section(z).at(z, sides)
    }));
    [skin(&rows, 1.2), inlet]
}

fn engine_cover(z: f32) -> Section {
    let [_, half_width, bottom, middle, top, top_exponent, bottom_exponent] = curve(
        &[
            [0.44, 0.115, 0.71, 0.85, 0.975, 2.4, 2.4],
            [0.6, 0.15, 0.56, 0.8, 0.995, 2.3, 2.2],
            [0.8, 0.16, 0.48, 0.7, 0.975, 2.2, 2.0],
            [1.1, 0.14, 0.42, 0.6, 0.89, 2.1, 2.0],
            [1.5, 0.1, 0.34, 0.5, 0.74, 2.0, 2.0],
            [1.88, 0.066, 0.32, 0.46, 0.6, 2.0, 2.0],
        ],
        z,
    );
    Section { center_x: 0.0, half_width, bottom, middle, top, top_exponent, bottom_exponent }
}

/// The right sidepod, undercut at the front, and narrowing around the engine.
fn sidepod(z: f32) -> Section {
    let [_, center_x, half_width, bottom, middle, top, top_exponent, bottom_exponent] = curve(
        &[
            [-0.62, 0.5, 0.165, 0.375, 0.475, 0.57, 3.4, 3.4],
            [-0.45, 0.5, 0.2, 0.28, 0.47, 0.595, 3.2, 2.0],
            [-0.1, 0.48, 0.245, 0.12, 0.455, 0.6, 3.2, 1.1],
            [0.4, 0.435, 0.255, 0.1, 0.4, 0.555, 2.8, 1.0],
            [0.8, 0.36, 0.225, 0.1, 0.33, 0.475, 2.5, 1.1],
            [1.2, 0.26, 0.165, 0.11, 0.27, 0.385, 2.3, 1.3],
            [1.75, 0.13, 0.08, 0.17, 0.25, 0.31, 2.0, 2.0],
        ],
        z,
    );
    Section { center_x, half_width, bottom, middle, top, top_exponent, bottom_exponent }
}

/// The floor between the wheels, rising into the diffuser at the back.
fn floor(detail: Detail) -> Geometry {
    let (along, across) = (detail.count(48), detail.count(12) as i32);
    let rows: Vec<Vec<Vec3>> = (0..=along)
        .map(|k| {
            let z = -0.98 + k as f32 / along as f32 * 3.08;
            let [_, half_width, y] = curve(
                &[
                    [-0.98, 0.34, 0.1],
                    [-0.8, 0.6, 0.075],
                    [-0.5, 0.77, 0.06],
                    [0.0, 0.8, 0.055],
                    [0.7, 0.79, 0.06],
                    [0.92, 0.66, 0.065],
                    [1.05, 0.585, 0.07],
                    [1.6, 0.55, 0.08],
                    [1.85, 0.52, 0.13],
                    [2.1, 0.5, 0.22],
                ],
                z,
            );
            let curl = |x: f32| 0.035 * smoothstep(0.85, 1.0, x.abs() / half_width);
            let edge = |x: f32, height: f32| Vec3::new(x, y + height + curl(x), z);
            let xs = (-across..=across).map(|i| i as f32 / across as f32 * half_width);
            xs.clone().map(|x| edge(x, 0.0)).chain(xs.rev().map(|x| edge(x, 0.018))).collect()
        })
        .collect();
    skin(&rows, 0.7)
}

fn front_wing(detail: Detail, body: &mut Geometry, carbon: Vec3) {
    let steps = detail.count(12);
    // Each element's leading edge at the center, its chord, its angle, and its inner end.
    let elements = [
        (Vec2::new(0.092, -2.48), 0.25, 0.06, 0.0),
        (Vec2::new(0.128, -2.27), 0.15, 0.24, 0.1),
        (Vec2::new(0.172, -2.15), 0.135, 0.42, 0.1),
        (Vec2::new(0.232, -2.045), 0.12, 0.56, 0.115),
    ];
    for (i, (front, chord, angle, inner)) in elements.into_iter().enumerate() {
        let stations: Vec<Station> = (0..=steps)
            .map(|k| {
                let x = inner + (0.925 - inner) * k as f32 / steps as f32;
                let s = x / 0.925;
                // Flat at the nose, steepest halfway out, and lower towards the wheel.
                let load = 0.45 + 0.55 * smoothstep(0.08, 0.5, s) - 0.35 * smoothstep(0.65, 1.0, s);
                let height = 0.02 * (s * PI).sin() + 0.012 * s * s;
                Station {
                    front: Vec3::new(x, front.x + height, front.y + 0.09 * s * s),
                    chord: chord * (1.0 - 0.18 * s * s),
                    angle: angle * load,
                    thickness: 0.1,
                    camber: 0.07,
                }
            })
            .collect();
        let surface = if i == 0 { Surface::Carbon } else { Surface::Wing };
        let color = if i == 0 { carbon } else { Vec3::ONE };
        add_both(body, wing(detail, &stations), surface, color);
    }
    let outline = [
        [-2.47, 0.055],
        [-2.475, 0.12],
        [-2.44, 0.19],
        [-2.32, 0.25],
        [-2.15, 0.3],
        [-1.98, 0.325],
        [-1.92, 0.31],
        [-1.9, 0.26],
        [-1.9, 0.055],
        [-2.2, 0.05],
    ];
    let end = plate(&outline, 0.014, |z, _| 0.93 + 0.04 * ((z + 2.47) / 0.57).powi(2));
    add_both(body, end, Surface::Wing, Vec3::ONE);
}

fn rear_wing(detail: Detail, body: &mut Geometry, carbon: Vec3) {
    let steps = detail.count(24);
    const HALF_SPAN: f32 = 0.765;
    let element = |front: Vec2, chord: f32, angle: f32, dip: f32, half_span: f32| {
        let stations: Vec<Station> = (0..=steps)
            .map(|k| {
                let s = k as f32 / steps as f32 * 2.0 - 1.0;
                let drop = dip * (1.0 - smoothstep(0.35, 0.85, s.abs()));
                Station {
                    front: Vec3::new(s * half_span, front.x - drop, front.y),
                    chord: chord * (1.0 + drop),
                    angle,
                    thickness: 0.11,
                    camber: 0.08,
                }
            })
            .collect();
        wing(detail, &stations)
    };
    let main = element(Vec2::new(0.985, 1.79), 0.36, 0.16, 0.05, HALF_SPAN);
    add(body, main, Surface::Wing, Vec3::ONE);
    add(body, element(Vec2::new(1.055, 2.1), 0.24, 0.72, 0.0, HALF_SPAN), Surface::Carbon, carbon);
    for (front, angle) in [(Vec2::new(0.42, 1.93), 0.2), (Vec2::new(0.475, 2.04), 0.5)] {
        add(body, element(front, 0.16, angle, 0.0, 0.76), Surface::Carbon, carbon);
    }
    let outline = [
        [1.95, 0.38],
        [1.87, 0.55],
        [1.78, 0.68],
        [1.71, 0.82],
        [1.7, 1.0],
        [1.73, 1.14],
        [1.8, 1.21],
        [1.92, 1.23],
        [2.33, 1.23],
        [2.335, 0.78],
        [2.27, 0.62],
        [2.2, 0.38],
    ];
    add_both(body, plate(&outline, 0.018, |_, _| 0.77), Surface::Wing, Vec3::ONE);
    // The swan-neck pylons that hold the main plane from above, and the flap's actuator.
    let neck = smooth_path(
        detail,
        &[
            Vec3::new(0.075, 0.45, 1.88),
            Vec3::new(0.075, 0.75, 1.79),
            Vec3::new(0.075, 1.0, 1.73),
            Vec3::new(0.075, 1.055, 1.81),
            Vec3::new(0.075, 0.99, 1.95),
        ],
        6,
    );
    add_both(body, tube(detail, &neck, 0.009, 0.032, 10), Surface::Carbon, carbon);
    let actuator = ellipsoid(detail, Vec3::new(0.0, 1.09, 2.03), Vec3::new(0.022, 0.03, 0.12));
    add(body, actuator, Surface::Carbon, carbon);
}

fn cockpit(detail: Detail, body: &mut Geometry, carbon: Vec3) {
    let dark = hex(0x101114, 1.0);
    add(body, coaming(detail), Surface::Matte, hex(0x1b1c1f, 1.0));
    let helmet = ellipsoid(detail, Vec3::new(0.0, 0.785, 0.02), Vec3::new(0.122, 0.135, 0.152));
    add(body, helmet, Surface::Helmet, Vec3::ONE);
    let shoulders = ellipsoid(detail, Vec3::new(0.0, 0.55, 0.1), Vec3::new(0.21, 0.12, 0.13));
    add(body, shoulders, Surface::Matte, hex(0x2a2c32, 1.0));
    let headrest = rounded_box(detail, Vec3::new(0.0, 0.7, 0.33), Vec3::new(0.17, 0.09, 0.07));
    add(body, headrest, Surface::Matte, dark);
    let rim = rounded_box(detail, Vec3::new(0.0, 0.6, -0.27), Vec3::new(0.13, 0.065, 0.014));
    add(body, rim, Surface::Carbon, carbon);
    let screen = rounded_box(detail, Vec3::new(0.0, 0.615, -0.252), Vec3::new(0.045, 0.028, 0.006));
    add(body, screen, Surface::Glass, hex(0x0a2030, 1.0));
    let glove = ellipsoid(detail, Vec3::new(0.125, 0.6, -0.26), Vec3::new(0.03, 0.045, 0.038));
    add_both(body, glove, Surface::Matte, hex(0xb8bcc4, 1.0));

    let titanium = hex(0x24262b, 1.0);
    let hoop = smooth_path(
        detail,
        &[
            Vec3::new(0.262, 0.62, 0.42),
            Vec3::new(0.268, 0.76, 0.36),
            Vec3::new(0.272, 0.87, 0.18),
            Vec3::new(0.262, 0.92, -0.08),
            Vec3::new(0.2, 0.935, -0.32),
            Vec3::new(0.09, 0.935, -0.455),
            Vec3::new(0.0, 0.935, -0.48),
            Vec3::new(-0.09, 0.935, -0.455),
            Vec3::new(-0.2, 0.935, -0.32),
            Vec3::new(-0.262, 0.92, -0.08),
            Vec3::new(-0.272, 0.87, 0.18),
            Vec3::new(-0.268, 0.76, 0.36),
            Vec3::new(-0.262, 0.62, 0.42),
        ],
        6,
    );
    add(body, tube(detail, &hoop, 0.02, 0.028, 12), Surface::Carbon, titanium);
    let pillar = smooth_path(
        detail,
        &[Vec3::new(0.0, 0.58, -0.74), Vec3::new(0.0, 0.8, -0.61), Vec3::new(0.0, 0.935, -0.47)],
        6,
    );
    add(body, tube(detail, &pillar, 0.014, 0.034, 12), Surface::Carbon, titanium);

    let mirror = rounded_box(detail, Vec3::new(0.5, 0.725, -0.5), Vec3::new(0.092, 0.034, 0.034));
    add_both(body, mirror, Surface::Paint, Vec3::ONE);
    let glass = rounded_box(detail, Vec3::new(0.5, 0.725, -0.468), Vec3::new(0.08, 0.026, 0.005));
    add_both(body, glass, Surface::Glass, hex(0x30343a, 1.0));
    for foot in [Vec3::new(0.29, 0.6, -0.46), Vec3::new(0.5, 0.56, -0.44)] {
        let stalk = arm(detail, foot, Vec3::new(0.48, 0.71, -0.5), 0.028);
        add_both(body, stalk, Surface::Carbon, carbon);
    }
}

fn suspension(detail: Detail, body: &mut Geometry, carbon: Vec3) {
    let v = Vec3::new;
    let arms = [
        // In front: the lower and upper wishbones, the pushrod, and the track rod.
        (v(0.12, 0.25, -1.75), v(0.76, 0.24, -1.47), 0.055),
        (v(0.18, 0.25, -1.08), v(0.76, 0.24, -1.43), 0.055),
        (v(0.12, 0.42, -1.7), v(0.76, 0.47, -1.47), 0.05),
        (v(0.18, 0.47, -1.12), v(0.76, 0.47, -1.43), 0.05),
        (v(0.13, 0.44, -1.42), v(0.74, 0.27, -1.45), 0.036),
        (v(0.12, 0.33, -1.6), v(0.76, 0.36, -1.58), 0.036),
        // At the back, with the drive shaft in place of the track rod.
        (v(0.16, 0.2, 0.98), v(0.72, 0.23, 1.32), 0.055),
        (v(0.12, 0.2, 1.7), v(0.72, 0.23, 1.38), 0.055),
        (v(0.16, 0.38, 1.0), v(0.72, 0.47, 1.32), 0.05),
        (v(0.1, 0.38, 1.72), v(0.72, 0.47, 1.38), 0.05),
        (v(0.12, 0.44, 1.3), v(0.7, 0.26, 1.35), 0.036),
    ];
    for (from, to, chord) in arms {
        add_both(body, arm(detail, from, to, chord), Surface::Carbon, carbon);
    }
    let shaft = tube(detail, &[v(0.1, 0.32, 1.35), v(0.72, 0.36, 1.35)], 0.022, 0.022, 12);
    add_both(body, shaft, Surface::Metal, hex(0x6a6e75, 1.0));
    for (x, z, _, width) in [WHEELS[1], WHEELS[3]] {
        // The brake drum inside the wheel, with its cooling duct.
        let drum =
            lathe(detail, &[[0.215, 0.0], [0.225, 0.02], [0.225, 0.16], [0.2, 0.18]], 0.6, true);
        let place = Vec3::new(x - width / 2.0 - 0.03, WHEEL_RADIUS, z);
        let mut turned = Geometry::default();
        let rotation = Quat::from_rotation_z(-PI / 2.0);
        geometry::append(&mut turned, &drum, (place, rotation, Vec3::ONE), Vec3::ONE);
        add_both(body, turned, Surface::Carbon, carbon);
        let duct = rounded_box(detail, place + v(-0.03, 0.03, -0.14), v(0.035, 0.1, 0.06));
        add_both(body, duct, Surface::Carbon, carbon);
    }
}

fn wheel(detail: Detail) -> Geometry {
    let mut wheel = Geometry::default();
    let half = [
        [0.655, 0.42],
        [0.67, 0.455],
        [0.71, 0.475],
        [0.79, 0.495],
        [0.87, 0.492],
        [0.92, 0.475],
        [0.96, 0.44],
        [0.985, 0.395],
        [0.997, 0.34],
        [1.0, 0.27],
    ];
    let mirrored = half.iter().rev().map(|&[r, y]| [r, -y]);
    let tire: Vec<[f32; 2]> = half.iter().copied().chain(mirrored).collect();
    add(&mut wheel, lathe(detail, &tire, 1.0, false), Surface::Rubber, hex(0x121316, 1.0));
    // Each side's rim, cover, and wheel nut turn inside out from the hub.
    for side in [-1.0, 1.0] {
        let turn = |profile: &[[f32; 2]]| {
            lathe(
                detail,
                &profile.iter().map(|&[r, y]| [r, y * side]).collect::<Vec<_>>(),
                0.5,
                false,
            )
        };
        let rim = [[0.6, 0.3], [0.61, 0.415], [0.625, 0.445], [0.65, 0.45], [0.662, 0.43]];
        add(&mut wheel, turn(&rim), Surface::Metal, hex(0xa8adb5, 1.0));
        let cover = [[0.612, 0.3], [0.612, 0.385], [0.5, 0.41], [0.3, 0.39], [0.17, 0.33]];
        add(&mut wheel, turn(&cover), Surface::Cover, hex(0x5a5f68, 1.0));
        let nut = [[0.15, 0.3], [0.15, 0.345], [0.1, 0.36], [0.085, 0.42], [0.05, 0.425]];
        add(&mut wheel, turn(&nut), Surface::Metal, hex(0xd03028, 1.0));
    }
    wheel
}

/// Writes into each vertex's `u` how much of its surroundings it sees past the car itself:
/// the car's depth seen from directions all around, compared with the vertices' own.
fn occlude(detail: Detail, body: &mut Geometry, wheel: &Geometry) {
    let directions = detail.count(64);
    const SIZE: usize = 200;
    const REACH: f32 = 2.75;
    let mut shape = Geometry::default();
    let place = |target: &mut Geometry, part, x, z, width| {
        let scale = Vec3::new(WHEEL_RADIUS, width, WHEEL_RADIUS);
        let rotation = Quat::from_rotation_z(PI / 2.0);
        let center = Vec3::new(x, WHEEL_RADIUS, z);
        geometry::append(target, part, (center, rotation, scale), Vec3::ONE);
    };
    geometry::append(&mut shape, body, (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), Vec3::ONE);
    for (x, z, _, width) in WHEELS {
        place(&mut shape, wheel, x, z, width);
    }
    let center = Vec3::new(0.0, 0.5, -0.05);
    let mut open = vec![(0.0f32, 0.0f32); body.positions.len()];
    let mut depths = vec![f32::MIN; SIZE * SIZE];
    for d in 0..directions {
        // Directions evenly spread over the sphere along a spiral.
        let y = 1.0 - (d as f32 + 0.5) / directions as f32 * 2.0;
        let (sin, cos) = (d as f32 * 2.399_963).sin_cos();
        let r = (1.0 - y * y).sqrt();
        let towards = Vec3::new(r * cos, y, r * sin);
        let right = towards.any_orthonormal_vector();
        let up = towards.cross(right);
        let project = |p: &[f32; 3]| {
            let p = Vec3::from(*p) - center;
            let to_texel = |v: f32| (v / REACH * 0.5 + 0.5) * SIZE as f32;
            Vec3::new(to_texel(p.dot(right)), to_texel(p.dot(up)), p.dot(towards))
        };
        depths.fill(f32::MIN);
        let projected: Vec<Vec3> = shape.positions.iter().map(project).collect();
        for t in shape.indices.chunks(3) {
            draw_depth(&mut depths, SIZE, [0, 1, 2].map(|k| projected[t[k] as usize]));
        }
        for (i, normal) in body.normals.iter().enumerate() {
            let weight = Vec3::from(*normal).dot(towards);
            if weight <= 0.0 {
                continue;
            }
            // Slightly off the surface, so it doesn't hide itself between two texels.
            let p = projected[i] + project(&(center + Vec3::from(*normal) * 0.02).to_array())
                - project(&center.to_array());
            let texel = p.y.max(0.0) as usize * SIZE + p.x.max(0.0) as usize;
            let hidden = depths.get(texel).is_some_and(|&depth| depth > p.z + 0.03);
            open[i].0 += if hidden { 0.0 } else { weight };
            open[i].1 += weight;
        }
    }
    for (uv, (seen, all)) in body.uvs.iter_mut().zip(open) {
        uv[0] = if all > 0.0 { seen / all } else { 1.0 };
    }
}

/// Raises `depths`, `size` texels square, to the triangle where it's nearer.
fn draw_depth(depths: &mut [f32], size: usize, [a, b, c]: [Vec3; 3]) {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1e-9 {
        return;
    }
    let range = |a: f32, b: f32, c: f32| {
        let (low, high) = (a.min(b).min(c) - 0.5, a.max(b).max(c) - 0.5);
        low.ceil().max(0.0) as usize..(high.floor() + 1.0).clamp(0.0, size as f32) as usize
    };
    for y in range(a.y, b.y, c.y) {
        for x in range(a.x, b.x, c.x) {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let v = ((px - a.x) * (c.y - a.y) - (py - a.y) * (c.x - a.x)) / area;
            let w = ((b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x)) / area;
            if v < 0.0 || w < 0.0 || v + w > 1.0 {
                continue;
            }
            let depth = &mut depths[y * size + x];
            *depth = depth.max(a.z + (b.z - a.z) * v + (c.z - a.z) * w);
        }
    }
}

pub fn meshes(detail: Detail) -> DetailedMeshes {
    let carbon = hex(0x1c1e22, 1.0);
    let mut car = Geometry::default();
    add(&mut car, body(detail), Surface::Paint, Vec3::ONE);
    let black = hex(0x040405, 1.0);
    let [cover, airbox] = intake(detail, engine_cover, 0.44, 1.88, 36);
    add(&mut car, cover, Surface::Paint, Vec3::ONE);
    add(&mut car, airbox, Surface::Matte, black);
    let [pod, inlet] = intake(detail, sidepod, -0.62, 1.75, 44);
    add_both(&mut car, pod, Surface::Paint, Vec3::ONE);
    add_both(&mut car, inlet, Surface::Matte, black);
    // The fin on the engine cover.
    let fin = [
        [0.95, 0.88],
        [1.05, 0.955],
        [1.2, 0.985],
        [1.6, 0.975],
        [1.66, 0.95],
        [1.68, 0.7],
        [1.6, 0.66],
    ];
    add(&mut car, plate(&fin, 0.012, |_, _| 0.0), Surface::Paint, Vec3::ONE);

    add(&mut car, floor(detail), Surface::Carbon, carbon);
    for (x, front) in [(0.3, -1.0), (0.44, -0.97), (0.58, -0.9)] {
        // The fences that lead the air under the floor.
        let outline = [
            [front, 0.05],
            [front + 0.03, 0.2],
            [front + 0.12, 0.27],
            [front + 0.3, 0.22],
            [front + 0.42, 0.07],
        ];
        let fence = plate(&outline, 0.01, move |z, _| x + 0.25 * (z - front).powi(2));
        add_both(&mut car, fence, Surface::Carbon, carbon);
    }
    for x in [0.16, 0.33, 0.495] {
        let strake = [[1.62, 0.05], [1.62, 0.09], [2.1, 0.23], [2.1, 0.07]];
        add_both(&mut car, plate(&strake, 0.01, |_, _| x), Surface::Carbon, carbon);
    }
    front_wing(detail, &mut car, carbon);
    rear_wing(detail, &mut car, carbon);
    cockpit(detail, &mut car, carbon);
    suspension(detail, &mut car, carbon);

    // The exhaust, the rear light's housing, the camera on the airbox, and the antenna.
    let pipe = [[0.036, 0.3], [0.036, 0.0], [0.045, -0.004], [0.05, 0.004], [0.05, 0.3]];
    let mut exhaust = Geometry::default();
    let back = (Vec3::new(0.0, 0.52, 1.985), Quat::from_rotation_x(-PI / 2.0), Vec3::ONE);
    geometry::append(&mut exhaust, &lathe(detail, &pipe, 0.7, true), back, Vec3::ONE);
    add(&mut car, exhaust, Surface::Metal, hex(0x8a7a6c, 1.0));
    let housing = rounded_box(detail, Vec3::new(0.0, 0.33, 2.0), Vec3::new(0.085, 0.045, 0.045));
    add(&mut car, housing, Surface::Matte, hex(0x101114, 1.0));
    let camera = rounded_box(detail, Vec3::new(0.0, 1.05, 0.62), Vec3::new(0.085, 0.017, 0.045));
    add(&mut car, camera, Surface::Carbon, carbon);
    let foot = rounded_box(detail, Vec3::new(0.0, 1.01, 0.62), Vec3::new(0.012, 0.04, 0.035));
    add(&mut car, foot, Surface::Carbon, carbon);
    let antenna = [Vec3::new(0.0, 0.5, -1.12), Vec3::new(0.0, 0.64, -1.09)];
    add(&mut car, tube(detail, &antenna, 0.004, 0.008, 6), Surface::Matte, hex(0x101114, 1.0));

    let wheel = wheel(detail);
    occlude(detail, &mut car, &wheel);
    DetailedMeshes { body: car, wheel }
}
