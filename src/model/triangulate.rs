//! Triangulation of a simple polygon, shared by the section mesher and the lasso.
//!
//! Ear clipping is the one algorithm the interface and the model both need: the selection
//! lasso fills a concave path with it (`crate::ui::selection_overlay`) and the section mesher
//! turns an outline into the triangles the stress computation runs on
//! (`crate::model::section::mesh`). Keeping one implementation is what stops the two from
//! disagreeing about what "inside" a polygon means.
//!
//! The clipper is **strict**: a ring that crosses itself has no ear to clip and is refused
//! ([`TriangulateError::SelfIntersecting`]) instead of being filled with a fan - the lasso
//! falls back to its own fan, the mesher refuses the section.

use bevy::math::DVec2;

/// Why a polygon could not be triangulated.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum TriangulateError {
    /// Fewer than three points describe no polygon.
    #[error("a polygon needs three points")]
    TooFewPoints,
    /// The ring crosses itself, so no ear can be clipped.
    #[error("the polygon crosses itself")]
    SelfIntersecting,
}

/// Twice the signed area of the triangle `a`, `b`, `c`; positive when the turn is left.
pub(crate) fn cross(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Whether `point` is inside the positively wound triangle `a`, `b`, `c`, within `eps`.
pub(crate) fn point_in_triangle(point: DVec2, a: DVec2, b: DVec2, c: DVec2, eps: f64) -> bool {
    cross(a, b, point) >= -eps && cross(b, c, point) >= -eps && cross(c, a, point) >= -eps
}

/// Whether the segments `a`–`b` and `c`–`d` meet, on-or-inside counting as meeting.
///
/// Two touching ends, a point lying on the other segment and a collinear overlap all count: the
/// section mesher must refuse any contact that would make its rings ambiguous. `eps` is a
/// distance, in the same units as the points.
pub(crate) fn segments_intersect(a: DVec2, b: DVec2, c: DVec2, d: DVec2, eps: f64) -> bool {
    let ab_c = cross(a, b, c);
    let ab_d = cross(a, b, d);
    let cd_a = cross(c, d, a);
    let cd_b = cross(c, d, b);
    // A proper crossing: the two ends of each segment lie strictly on opposite sides of the
    // other. A zero cross is not "opposite", so a touching end is caught below instead.
    if ab_c * ab_d < 0.0 && cd_a * cd_b < 0.0 {
        return true;
    }
    on_segment(c, a, b, eps)
        || on_segment(d, a, b, eps)
        || on_segment(a, c, d, eps)
        || on_segment(b, c, d, eps)
}

/// Whether `point` lies on the segment `a`–`b`, within `eps` metres of it.
pub(crate) fn on_segment(point: DVec2, a: DVec2, b: DVec2, eps: f64) -> bool {
    let along = b - a;
    let length = along.length();
    if length <= eps {
        return point.distance(a) <= eps;
    }
    let t = ((point - a).dot(along) / (length * length)).clamp(0.0, 1.0);
    (a + along * t).distance(point) <= eps
}

/// How far two points may be apart and count as one, for the points' own extent.
pub(crate) fn length_tolerance(points: &[DVec2]) -> f64 {
    let mut min = DVec2::splat(f64::INFINITY);
    let mut max = DVec2::splat(f64::NEG_INFINITY);
    for point in points {
        min = min.min(*point);
        max = max.max(*point);
    }
    let extent = if min.is_finite() && max.is_finite() {
        (max - min).length()
    } else {
        0.0
    };
    (extent * 1e-12).max(1e-15)
}

/// Whether the ring `points` crosses or touches itself anywhere but between its own neighbours.
pub(crate) fn self_intersects(points: &[DVec2], eps: f64) -> bool {
    let count = points.len();
    if count < 4 {
        return false;
    }
    for i in 0..count {
        let (a, b) = (points[i], points[(i + 1) % count]);
        for j in (i + 1)..count {
            // Neighbouring edges share an end by construction.
            if j == i + 1 || (i == 0 && j + 1 == count) {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % count]);
            if segments_intersect(a, b, c, d, eps) {
                return true;
            }
        }
    }
    false
}

/// How far a turn may be off and still count as on the line, as an area for `points`' extent.
///
/// Every comparison of the clipper is scaled by this, so a millimetre-sized section and a
/// metre-sized one are handled alike.
pub(crate) fn tolerance(points: &[DVec2]) -> f64 {
    let length = length_tolerance(points);
    (length * length).max(1e-30)
}

/// Ear clipping of the simple polygon `points`, as counter-clockwise index triples.
///
/// The winding is normalised here, so a clockwise ring clips as well as a counter-clockwise one.
/// Collinear corners are skipped (they carry no area), and a ring that has no ear left - one that
/// crosses itself - is refused.
pub(crate) fn ear_clip(points: &[DVec2]) -> Result<Vec<[u32; 3]>, TriangulateError> {
    if points.len() < 3 {
        return Err(TriangulateError::TooFewPoints);
    }
    // Ear clipping cannot see a ring that crosses itself - both lobes may offer ears - so the
    // ring is checked first and refused here, before anything is clipped.
    if self_intersects(points, length_tolerance(points)) {
        return Err(TriangulateError::SelfIntersecting);
    }
    ear_clip_ring(points, (0..points.len()).collect())
}

/// Ear clipping of the ring `ring`, whose entries are indices into `points`.
///
/// The mesher calls this with a ring that has the holes bridged into it: the ring may visit a
/// position twice (the two sides of a bridge), which is why the ring is a list of indices rather
/// than the points themselves - a bridge is two copies of a point, not one point visited twice.
///
/// An ear is a convex corner with **no other vertex inside it or on its boundary**, apart from a
/// twin sitting on one of its own corners - the way the two sides of a bridge read. Blocking the
/// boundary is what stops a vertex that lines up with the ear's diagonal from folding the ring
/// over itself; the flat, collinear ring a polygon can be clipped down to encloses no area and
/// simply ends the clip.
pub(crate) fn ear_clip_ring(
    points: &[DVec2],
    mut ring: Vec<usize>,
) -> Result<Vec<[u32; 3]>, TriangulateError> {
    if ring.len() < 3 {
        return Err(TriangulateError::TooFewPoints);
    }
    let eps = tolerance(points);
    let touch = length_tolerance(points);
    let mut area = 0.0;
    let mut previous = ring.len() - 1;
    for (index, at) in ring.iter().enumerate() {
        area += points[ring[previous]].x * points[*at].y - points[*at].x * points[ring[previous]].y;
        previous = index;
    }
    if area < 0.0 {
        ring.reverse();
    }
    let mut triangles = Vec::with_capacity(ring.len().saturating_sub(2));
    // The guard is scaled by the ring it started with: the ring shrinks as ears are clipped, and
    // a limit read off the *current* length would refuse a long ring (a sampled circle is a
    // fifty-corner polygon) before its last corners are clipped.
    let guard_limit = 2 * ring.len() * ring.len();
    let mut guard = 0usize;
    while ring.len() > 3 {
        guard += 1;
        // A simple polygon always has an ear, so a full pass without one means the ring crosses
        // itself; the guard also bounds rings whose tiny corners all get skipped.
        if guard > guard_limit {
            return Err(TriangulateError::SelfIntersecting);
        }
        let mut clipped = false;
        let count = ring.len();
        for index in 0..count {
            let previous = ring[(index + count - 1) % count];
            let current = ring[index];
            let next = ring[(index + 1) % count];
            let (a, b, c) = (points[previous], points[current], points[next]);
            // A clockwise or collinear corner is not an ear.
            if cross(a, b, c) <= eps {
                continue;
            }
            let blocked = ring.iter().copied().any(|other| {
                if other == previous || other == current || other == next {
                    return false;
                }
                let point = points[other];
                // A point on a corner of the ear is a twin - the two sides of a bridge, or one
                // corner visited twice - and lies in no interior.
                if [a, b, c]
                    .iter()
                    .any(|corner| corner.distance(point) <= touch)
                {
                    return false;
                }
                // A point inside the ear **or on its boundary** blocks it: a vertex sitting on the
                // ear's diagonal would fold the ring over it when the ear is clipped, and the
                // remainder would stop being a polygon (the corners of an I shape line up so).
                point_in_triangle(point, a, b, c, eps)
            });
            if blocked {
                continue;
            }
            triangles.push([previous as u32, current as u32, next as u32]);
            ring.remove(index);
            clipped = true;
            break;
        }
        if !clipped {
            // A ring that still has a convex corner but no ear crosses itself. A ring with **no
            // convex corner left** is the flat remainder ear clipping can end on - an I shape
            // leaves its last corners on one line - and it encloses no area, so it is dropped
            // (the triangles already clipped cover the material) rather than refused.
            let convex = (0..count).any(|index| {
                let previous = ring[(index + count - 1) % count];
                let current = ring[index];
                let next = ring[(index + 1) % count];
                cross(points[previous], points[current], points[next]) > eps
            });
            if convex {
                return Err(TriangulateError::SelfIntersecting);
            }
            break;
        }
    }
    // The three points left are the last ear, unless they lie exactly on one line.
    if cross(points[ring[0]], points[ring[1]], points[ring[2]]) > eps {
        triangles.push([ring[0] as u32, ring[1] as u32, ring[2] as u32]);
    }
    Ok(triangles)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A counter-clockwise 10 x 5 rectangle at the origin.
    fn rectangle() -> Vec<DVec2> {
        vec![
            DVec2::ZERO,
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 5.0),
            DVec2::new(0.0, 5.0),
        ]
    }

    #[test]
    fn a_rectangle_is_two_triangles_whatever_its_winding() {
        let points = rectangle();
        let triangles = ear_clip(&points).expect("the rectangle clips");
        assert_eq!(triangles.len(), 2);
        let area: f64 = triangles
            .iter()
            .map(|[a, b, c]| {
                cross(
                    points[*a as usize],
                    points[*b as usize],
                    points[*c as usize],
                )
                .abs()
                    / 2.0
            })
            .sum();
        assert!((area - 50.0).abs() < 1e-9, "{area}");

        // The same corners the other way round clip too, and come out counter-clockwise.
        let mut clockwise = points.clone();
        clockwise.reverse();
        let triangles = ear_clip(&clockwise).expect("the clockwise rectangle clips");
        assert_eq!(triangles.len(), 2);
        for [a, b, c] in triangles {
            assert!(
                cross(
                    clockwise[a as usize],
                    clockwise[b as usize],
                    clockwise[c as usize]
                ) > 0.0,
                "a clockwise ring must still clip counter-clockwise"
            );
        }
    }

    #[test]
    fn a_concave_polygon_keeps_its_notch_empty() {
        // An L: the notch is the quarter the polygon does not have.
        let l = vec![
            DVec2::ZERO,
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 4.0),
            DVec2::new(4.0, 4.0),
            DVec2::new(4.0, 10.0),
            DVec2::new(0.0, 10.0),
        ];
        let triangles = ear_clip(&l).expect("the L clips");
        assert_eq!(triangles.len(), 4, "n - 2 triangles");
        let notch = DVec2::new(7.0, 7.0);
        for [a, b, c] in triangles {
            let (a, b, c) = (l[a as usize], l[b as usize], l[c as usize]);
            assert!(
                !point_in_triangle(notch, a, b, c, 1e-9),
                "the notch was covered"
            );
        }
    }

    #[test]
    fn a_long_convex_ring_clips_all_the_way_down() {
        // A sampled circle: fifty corners, all convex. Every corner is an ear, so the clipper
        // must not stop when the ring it holds is down to its last few corners.
        let count = 50;
        let ring: Vec<DVec2> = (0..count)
            .map(|index| {
                let angle = index as f64 * std::f64::consts::TAU / count as f64;
                DVec2::new(0.025 * angle.cos(), 0.025 * angle.sin())
            })
            .collect();
        let triangles = ear_clip(&ring).expect("the sampled circle clips");
        assert_eq!(triangles.len(), count - 2);
        let area: f64 = triangles
            .iter()
            .map(|[a, b, c]| cross(ring[*a as usize], ring[*b as usize], ring[*c as usize]) / 2.0)
            .sum();
        let exact = std::f64::consts::PI * 0.025_f64.powi(2);
        assert!(
            (area - exact).abs() < exact * 1e-2,
            "the triangles cover the sampled circle: {area} vs {exact}"
        );
    }

    #[test]
    fn an_i_shaped_ring_clips_down_to_its_collinear_remainder() {
        // The twelve corners of an I: two flanges joined by a web (the shape of the `heb` section
        // of the test project, in metres). Ear clipping runs out of convex corners while four of
        // them are still left, all on the line `z = -0.029114`: the flat remainder encloses no
        // area and must be dropped, not refused as a self-crossing ring.
        let i_shape = vec![
            DVec2::new(-0.019313, -0.039113999999999996),
            DVec2::new(0.034938000000000004, -0.039113999999999996),
            DVec2::new(0.034938000000000004, -0.029114),
            DVec2::new(0.017188, -0.029114),
            DVec2::new(0.017188, 0.029114),
            DVec2::new(0.034938000000000004, 0.029114),
            DVec2::new(0.034938000000000004, 0.039113999999999996),
            DVec2::new(-0.019313, 0.039113999999999996),
            DVec2::new(-0.019313, 0.029114),
            DVec2::new(0.007813, 0.029114),
            DVec2::new(0.007813, -0.029114),
            DVec2::new(-0.019313, -0.029114),
        ];
        let triangles = ear_clip(&i_shape).expect("the I clips");
        assert_eq!(triangles.len(), i_shape.len() - 2, "n - 2 triangles");
        // Every triangle turns the same way, and together they cover the I exactly: the two
        // flanges of 10 mm and the web between them.
        for [a, b, c] in &triangles {
            assert!(
                cross(
                    i_shape[*a as usize],
                    i_shape[*b as usize],
                    i_shape[*c as usize]
                ) > 0.0,
                "a triangle turned backwards"
            );
        }
        let area: f64 = triangles
            .iter()
            .map(|[a, b, c]| {
                cross(
                    i_shape[*a as usize],
                    i_shape[*b as usize],
                    i_shape[*c as usize],
                ) / 2.0
            })
            .sum();
        let flanges = 2.0 * 0.054251 * 0.01;
        let web = 0.009375 * 0.058228;
        let exact = flanges + web;
        assert!(
            (area - exact).abs() < 1e-9 * exact.max(1.0),
            "the triangles cover the I: {area} vs {exact}"
        );
    }

    #[test]
    fn a_ring_that_crosses_itself_is_refused() {
        // A bow tie: the two lobes wind opposite ways, so no ear is ever convex enough.
        let bow = vec![
            DVec2::ZERO,
            DVec2::new(10.0, 10.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(0.0, 10.0),
        ];
        assert_eq!(ear_clip(&bow), Err(TriangulateError::SelfIntersecting));
        assert_eq!(
            ear_clip(&[DVec2::ZERO, DVec2::new(1.0, 0.0)]),
            Err(TriangulateError::TooFewPoints)
        );
    }

    #[test]
    fn two_segments_meet_only_when_they_really_do() {
        let eps = 1e-12;
        let (a, b) = (DVec2::ZERO, DVec2::new(10.0, 0.0));
        // A crossing, a touching end and a point on the segment all meet.
        assert!(segments_intersect(
            a,
            b,
            DVec2::new(5.0, -5.0),
            DVec2::new(5.0, 5.0),
            eps
        ));
        assert!(segments_intersect(
            a,
            b,
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 5.0),
            eps
        ));
        assert!(segments_intersect(
            a,
            b,
            DVec2::new(3.0, 0.0),
            DVec2::new(3.0, 5.0),
            eps
        ));
        // A collinear overlap meets, two separate collinear runs do not.
        assert!(segments_intersect(
            a,
            b,
            DVec2::new(5.0, 0.0),
            DVec2::new(15.0, 0.0),
            eps
        ));
        assert!(!segments_intersect(
            a,
            b,
            DVec2::new(11.0, 0.0),
            DVec2::new(15.0, 0.0),
            eps
        ));
        // Parallel and apart, or beyond an end, do not.
        assert!(!segments_intersect(
            a,
            b,
            DVec2::new(0.0, 1.0),
            DVec2::new(10.0, 1.0),
            eps
        ));
        assert!(!segments_intersect(
            a,
            b,
            DVec2::new(20.0, -5.0),
            DVec2::new(20.0, 5.0),
            eps
        ));
    }
}
