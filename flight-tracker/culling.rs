// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

//! Leaves out what the camera doesn't see, before it costs the GPU any vertices.

use std::ops::Range;

use glam::{Mat4, Vec3, Vec4};

/// How many instances a `Chunks` tests at once.
const CHUNK: usize = 64;
/// How far beyond the edges of the screen something still counts as seen, as a part of the
/// screen's half: lines have a width on the screen that their points don't tell.
const MARGIN: f32 = 0.02;

pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

impl Sphere {
    fn around(points: &[Vec3]) -> Self {
        let center = points.iter().sum::<Vec3>() / points.len().max(1) as f32;
        let radius = points.iter().map(|point| point.distance(center)).fold(0.0, f32::max);
        Self { center, radius }
    }
}

/// What the camera sees: the four sides of its view, as planes that face inwards.
pub struct View {
    sides: [Vec4; 4],
    eye: Vec3,
}

impl View {
    pub fn new(view_projection: Mat4, eye: Vec3) -> Self {
        let (x, y, w) = (view_projection.row(0), view_projection.row(1), view_projection.row(3));
        let edge = w * (1.0 + MARGIN);
        let sides =
            [edge + x, edge - x, edge + y, edge - y].map(|side| side / side.truncate().length());
        Self { sides, eye }
    }

    /// Whether any of `sphere` may be on the screen. The globe doesn't hide it here.
    pub fn sees(&self, sphere: &Sphere) -> bool {
        self.sides.iter().all(|side| side.dot(sphere.center.extend(1.0)) >= -sphere.radius)
    }

    /// Whether any of `sphere`, which holds points of the ground, may be on the near side of the
    /// horizon and on the screen.
    fn sees_ground(&self, sphere: &Sphere) -> bool {
        // The ground at `point` is before the horizon where `point.dot(eye) >= 1`.
        sphere.center.dot(self.eye) + sphere.radius * self.eye.length() >= 1.0 && self.sees(sphere)
    }
}

/// The instances of a buffer that never changes, in chunks of neighbors.
pub struct Chunks {
    spheres: Vec<Sphere>,
    count: u32,
}

impl Chunks {
    /// `points` gives the points of an instance.
    pub fn new<T>(instances: &[T], points: impl Fn(&T) -> Vec<Vec3>) -> Self {
        let sphere =
            |chunk: &[T]| Sphere::around(&chunk.iter().flat_map(&points).collect::<Vec<_>>());
        Self {
            spheres: instances.chunks(CHUNK).map(sphere).collect(),
            count: instances.len() as u32,
        }
    }

    /// The instances to draw for borders, which are on the ground.
    pub fn on_ground(&self, view: &View) -> Vec<Range<u32>> {
        self.ranges(|sphere| view.sees_ground(sphere))
    }

    /// The instances to draw for stars, whose points are directions from the camera.
    pub fn in_sky(&self, view: &View) -> Vec<Range<u32>> {
        self.ranges(|sphere| {
            view.sees(&Sphere { center: view.eye + sphere.center, radius: sphere.radius })
        })
    }

    /// The chunks that are `seen`, with those that follow each other as one range.
    fn ranges(&self, seen: impl Fn(&Sphere) -> bool) -> Vec<Range<u32>> {
        let mut ranges: Vec<Range<u32>> = Vec::new();
        for (index, _) in self.spheres.iter().enumerate().filter(|(_, sphere)| seen(sphere)) {
            let start = (index * CHUNK) as u32;
            let end = (start + CHUNK as u32).min(self.count);
            match ranges.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => ranges.push(start..end),
            }
        }
        ranges
    }
}
