//! One short placement check at a time, before starting a home pet's async task.
//! Pets have contact disabled, so a world probe alone misses other pets.
use super::{POSTS, Post, Staff, call, mm3, place, shoppets, unplace};
use crate::shoprooms as rooms;
use rooms::{PropState, Rooms};

type Point = [f32; 3];
type Handle = [u64; 2];

pub(super) fn available(image: usize) -> bool {
    image != 0
        && [
            rooms::GET_INTERIOR_AT_COORDS,
            rooms::GET_INTERIOR_FROM_ENTITY,
            rooms::IS_INTERIOR_READY,
            rooms::LOS_PROBE,
            rooms::SHAPE_RESULT,
            rooms::MODEL_DIMENSIONS,
            rooms::GET_ENTITY_COORDS,
        ]
        .iter()
        .all(|&key| image + key != 0)
}

#[derive(Default, Clone, Copy)]
struct Attempt {
    key: Option<(u32, usize)>,
    index: u8,
    due: u64,
}

#[derive(Default)]
pub(crate) struct PetSearch {
    slots: [Attempt; 5],
    next: u64,
}

impl PetSearch {
    // Budget across all missing pets. A blocked anchor must yield to other
    // posts and never run a full grid of synchronous rays in one frame.
    pub(super) fn candidate(&mut self, post: &Post, id: usize, now: u64) -> Option<u8> {
        if now < self.next {
            return None;
        }
        // The visitor audit can place a different species on the large floor post.
        // A visitor must never restart a resident's in-progress search.
        let slot = post.pet_slot()?;
        let state = &mut self.slots[slot];
        if state.key != Some((post.home, id)) {
            *state = Attempt {
                key: Some((post.home, id)),
                ..Attempt::default()
            };
        }
        if now < state.due {
            return None;
        }
        self.next = now + 40;
        let index = state.index;
        state.index += 1;
        // A perched bird always needs its own table. Keep checking the
        // table instead of moving the bird onto an unrelated surface.
        if slot == 0 || state.index == 25 {
            state.index = 0;
            state.due = now + 2500;
        } else {
            state.due = now + 110;
        }
        Some(index)
    }

    pub(super) fn placed(&mut self, post: &Post) {
        if let Some(slot) = post.pet_slot() {
            self.slots[slot] = Attempt::default();
        }
    }
}

fn offset(mut at: [f32; 4], index: u8) -> [f32; 4] {
    if index > 0 {
        let ring = (index - 1) / 8;
        let radius = 0.65 * f32::from(1 + ring);
        let angle = (45.0 * f32::from((index - 1) % 8) + 22.5 * f32::from(ring % 2)).to_radians();
        at[0] += radius * angle.cos();
        at[1] += radius * angle.sin();
    }
    at
}

// A footprint is a line of overlapping circles along the animal's spine.
// Use conservative minima when a model hasn't streamed in yet.
#[derive(Clone, Copy)]
struct Body {
    radius: f32,
    half_length: f32,
    forward: f32,
    height: f32,
}

impl Body {
    fn for_pet(id: usize, bounds: Option<(Point, Point)>) -> Self {
        let (r, l, h): (f32, f32, f32) = match id {
            12..=15 => (0.42, 1.65, 0.65),
            16 => (0.33, 1.10, 0.40),
            44 => (0.42, 0.60, 1.40),
            45 => (0.35, 0.60, 1.40),
            _ => match shoppets::slot(id) {
                0 => (0.22, 0.25, 0.62),
                1 => (0.21, 0.36, 0.50),
                2 => (0.30, 0.60, 0.85),
                3 => (0.22, 0.48, 0.34),
                _ => (0.46, 1.10, 1.25),
            },
        };
        // The resident peacock stands with its train folded behind it.
        // The full fan bounds are 3.74 m across. Reserve the long end
        // behind the feet even before the model has finished streaming.
        let peacock = id == 44;
        let (mut radius, mut front, mut rear, mut height) =
            (r, l, if peacock { 1.87 } else { l }, h);
        if let Some((lo, hi)) = bounds {
            if !peacock {
                radius = radius.max(lo[0].abs().max(hi[0].abs()) + 0.04);
            }
            front = front.max(hi[1] + 0.04).max(radius);
            rear = rear.max(-lo[1] + 0.04).max(radius);
            height = height.max(hi[2] - lo[2] + 0.05);
        }
        Self {
            radius,
            half_length: (front + rear) * 0.5,
            forward: (front - rear) * 0.5,
            height,
        }
    }

    fn centres(self, at: [f32; 4]) -> impl Iterator<Item = Point> {
        let (sin, cos) = at[3].to_radians().sin_cos();
        let span = (self.half_length - self.radius).max(0.0);
        let n = (span / self.radius).ceil().min(5.0) as i32;
        (-n..=n).map(move |i| {
            let d = self.forward + i as f32 * span / n.max(1) as f32;
            [at[0] - sin * d, at[1] + cos * d, at[2]]
        })
    }

    fn hits_prop(self, at: [f32; 4], prop: Point, heading: f32, (lo, hi): (Point, Point)) -> bool {
        if prop[2] + hi[2] <= at[2] + 0.065 || prop[2] + lo[2] >= at[2] + self.height {
            return false; // underfoot rug, own perch or overhead fixture
        }
        let (s, c) = heading.to_radians().sin_cos();
        self.centres(at).any(|[x, y, _]| {
            let (dx, dy) = (x - prop[0], y - prop[1]);
            let (u, v) = (c * dx + s * dy, c * dy - s * dx);
            (u - u.clamp(lo[0], hi[0])).hypot(v - v.clamp(lo[1], hi[1])) < self.radius
        })
    }

    fn overlaps(self, at: [f32; 4], other: Body, there: [f32; 4]) -> bool {
        at[2] < there[2] + other.height
            && there[2] < at[2] + self.height
            && self.centres(at).any(|a| {
                other
                    .centres(there)
                    .any(|b| (a[0] - b[0]).hypot(a[1] - b[1]) < self.radius + other.radius + 0.06)
            })
    }
}

fn same_floor(z: f32, floor: f32) -> bool {
    (z - floor).abs() <= 0.16
}

/// # Safety
/// Only on the maker thread before asking for a new pet.
pub(super) unsafe fn check(
    image: usize,
    me: Handle,
    s: &Rooms,
    staff: &[Staff],
    post: &Post,
    id: usize,
    index: u8,
    now: u64,
) -> Option<[f32; 4]> {
    if !available(image) {
        return None;
    }
    // SAFETY: the maker owns the room's live handles. No entity is changed.
    unsafe {
        let original = post.spawn_at(image, s)?;
        let mut at = offset(original, index);
        if !at.iter().all(|v| v.is_finite()) {
            return None;
        }
        let perch = post.pet_slot()? == 0;
        let here = call(image + rooms::GET_INTERIOR_FROM_ENTITY, &me)[0] as u32;
        let mid = place([at[0], at[1], at[2] + 0.45]);
        if here == 0
            || call(image + rooms::IS_INTERIOR_READY, &[u64::from(here)])[0] & 255 == 0
            || call(image + rooms::GET_INTERIOR_AT_COORDS, &mid)[0] as u32 != here
        {
            return None;
        }
        if index != 0 {
            let eye = |p: [f32; 4]| [p[0], p[1], p[2] + 0.55];
            if rooms::ray(image, eye(original), eye(at), 1).is_some() {
                return None;
            }
        }
        let shape = |id| Body::for_pet(id, rooms::dims(image, mm3(shoppets::model(id))));
        let body = shape(id);
        if index == 0 && rooms::switch("LARP_PET_AUDIT").as_deref() == Some("1") {
            tracing::info!(
                "pet footprint: id={id} radius={:.2} front={:.2} rear={:.2} height={:.2}",
                body.radius,
                body.half_length + body.forward,
                body.half_length - body.forward,
                body.height
            );
        }
        let foot = |x, y| {
            rooms::ray(
                image,
                [x, y, original[2] + 0.40],
                [x, y, original[2] - 0.35],
                1,
            )
            .map(|(_, hit)| hit[2])
            .filter(|&z| same_floor(original[2], z))
        };
        // The table's measured top is the bird's support. Other feet need
        // a real floor at the surveyed level, including near stairs.
        if !perch {
            at[2] = foot(at[0], at[1])? + 0.03;
        }
        let person = Body {
            radius: 0.35,
            half_length: 0.35,
            forward: 0.0,
            height: 1.9,
        };
        let [x, y, z] = unplace(&call(image + rooms::GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        if body.overlaps(at, person, [x, y, z - 1.0, 0.0]) {
            return None;
        }
        // Reserve both pending tasks and frozen pets. Disabled collision
        // makes the latter invisible to the game's scene queries.
        for other in staff {
            let p = &POSTS[other.post];
            if p.home != post.home || (other.entity == [0; 2] && other.task.is_none()) {
                continue;
            }
            let mut there = p.at;
            if let Some(pos) = other.at.filter(|_| other.variant.is_some()) {
                there[..3].copy_from_slice(&pos);
            }
            if body.overlaps(at, other.variant.map_or(person, shape), there) {
                return None;
            }
        }
        // Use final snapped coordinates and oriented model bounds for
        // furnishings, including upgrades with disabled collision.
        for prop in &s.props {
            if (prop.room != s.room && prop.extra != Some(post.home))
                || rooms::gone(prop, s.room, now)
            {
                continue;
            }
            if !matches!(prop.state, PropState::Made) {
                if matches!(
                    prop.state,
                    PropState::Asked | PropState::Making | PropState::Late
                ) && (at[0] - prop.at[0]).hypot(at[1] - prop.at[1])
                    < 3.0 + body.half_length + body.forward.abs()
                {
                    return None;
                }
                continue;
            }
            let [a, b] = prop.entity;
            if call(image + super::DOES_EXIST, &[a, b])[0] & 255 == 0 {
                continue;
            }
            let pos = unplace(&call(image + rooms::GET_ENTITY_COORDS, &[a, b, 1]));
            if let Some(bounds) = rooms::dims(image, prop.model) {
                if body.hits_prop(at, pos, prop.heading, bounds) {
                    return None;
                }
            } else if (at[0] - pos[0]).hypot(at[1] - pos[1]) < body.radius + 0.4
                && (pos[2] - at[2]).abs() < body.height
            {
                return None;
            }
        }
        // Cross-sections catch walls and built-in furniture. A missing or
        // incomplete shape result must not count as an empty volume.
        let clear = |a, b| rooms::air::probe(image, a, b, [0; 2]).is_ok();
        let r = body.radius;
        for [x, y, z] in body.centres(at) {
            if !perch {
                foot(x, y)?;
            }
            if !clear([x, y, z + 0.08], [x, y, z + body.height]) {
                return None;
            }
            for level in [0.14, body.height * 0.72] {
                let h = z + level;
                if !clear([x - r, y, h], [x + r, y, h]) || !clear([x, y - r, h], [x, y + r, h]) {
                    return None;
                }
            }
        }
        if matches!(id, 16..=18) {
            at[2] += 0.12;
        }
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chair_rotation_and_rug_height_matter() {
        let cat = Body::for_pet(1, None);
        let at = [1.0, 0.0, 0.0, 0.0];
        let bench = ([-0.2, -1.3, 0.0], [0.2, 1.3, 0.8]);
        assert!(!cat.hits_prop(at, [0.0; 3], 0.0, bench));
        assert!(cat.hits_prop(at, [0.0; 3], 90.0, bench));
        assert!(!cat.hits_prop(at, [0.0; 3], 90.0, (bench.0, [0.2, 1.3, 0.01])));
        assert!(cat.hits_prop(at, [1.0, 0.0, 0.0], 0.0, bench));
    }

    #[test]
    fn long_pet_reserves_the_tail_even_before_its_task_completes() {
        let gator = Body::for_pet(12, None);
        let dog = Body::for_pet(2, None);
        let at = [0.0; 4];
        assert!(gator.overlaps(at, dog, [0.0, -1.6, 0.0, 90.0]));
        assert!(!gator.overlaps(at, dog, [1.5, -1.6, 0.0, 90.0]));
        assert!(!gator.overlaps(at, dog, [0.0, 0.0, 3.0, 90.0]));
    }

    #[test]
    fn asymmetric_tail_does_not_extend_through_the_head() {
        let bird = Body::for_pet(44, Some(([-0.25, -1.5, 0.0], [0.25, 0.3, 1.2])));
        let at = [0.0; 4];
        let post = ([-0.05, -0.05, 0.0], [0.05, 0.05, 0.7]);
        assert!(bird.hits_prop(at, [0.0, -1.48, 0.0], 0.0, post));
        assert!(!bird.hits_prop(at, [0.0, 1.0, 0.0], 0.0, post));
        let turned = [0.0, 0.0, 0.0, 90.0];
        assert!(bird.hits_prop(turned, [1.48, 0.0, 0.0], 0.0, post));
        assert!(!bird.hits_prop(turned, [-1.0, 0.0, 0.0], 0.0, post));
    }

    #[test]
    fn folded_peacock_keeps_its_tail_clear_without_reserving_a_full_fan() {
        let bounds = ([-1.83, -1.76, -0.25], [1.83, 0.5, 1.43]);
        let chair = ([-0.1, -0.1, 0.0], [0.1, 0.1, 0.8]);
        let at = [0.0; 4];
        for model in [None, Some(bounds)] {
            let bird = Body::for_pet(44, model);
            assert!(!bird.hits_prop(at, [0.75, 0., 0.], 0., chair));
            assert!(bird.hits_prop(at, [0.36, 0., 0.], 0., chair));
            assert!(bird.hits_prop(at, [0., -1.8, 0.], 0., chair));
            assert!(bird.overlaps(at, Body::for_pet(1, None), [0., -1.6, 0., 0.]));
        }
        assert!(Body::for_pet(45, Some(bounds)).hits_prop(at, [0.75, 0., 0.], 0., chair));
    }

    #[test]
    fn candidate_budget_defers_blocked_posts_and_keeps_birds_on_stands() {
        let p = POSTS
            .iter()
            .find(|p| p.groups == super::super::MACAW.group)
            .unwrap();
        let floor = POSTS.iter().find(|p| p.pet_slot() == Some(1)).unwrap();
        let visitor = POSTS.iter().find(|p| p.pet_slot() == Some(4)).unwrap();
        let mut search = PetSearch::default();
        assert_eq!(search.candidate(p, 0, 0), Some(0));
        assert_eq!(search.candidate(floor, 1, 0), None);
        assert_eq!(search.candidate(p, 0, 500), None);
        for k in 0..25u8 {
            assert_eq!(
                search.candidate(floor, 1, 500 + u64::from(k) * 120),
                Some(k)
            );
            let [x, y, z, h] = offset(p.at, k);
            assert!((x - p.at[0]).hypot(y - p.at[1]) <= 1.96);
            assert_eq!([z, h], [p.at[2], p.at[3]]);
        }
        assert_eq!(search.candidate(floor, 1, 3500), None);
        assert_eq!(search.candidate(p, 0, 3500), Some(0));
        assert_eq!(search.candidate(floor, 1, 6000), Some(0));
        assert_eq!(search.candidate(visitor, 1, 6040), Some(0));
        search.placed(visitor);
        assert_eq!(search.candidate(floor, 1, 6120), Some(1));
        assert!(!same_floor(1.0, 1.3) && !same_floor(1.0, f32::NAN));
        assert!(same_floor(1.0, 1.025));
    }
}
