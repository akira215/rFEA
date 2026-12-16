//! The geometry of a section: closed contours of straight and circular segments.
//!
//! A section is drawn in the beam's local **Y-Z plane**: `u` is the horizontal axis
//! (the beam's reference axis, `Y`) and `v` the vertical one (`Z`). Its geometry is one
//! or more **closed loops**; the first is the outer contour and the following ones are
//! holes, distinguished by their orientation - a loop drawn counter-clockwise adds area,
//! a loop drawn clockwise subtracts it.
//!
//! Every loop is a list of [`Edge`]s, each a straight line or a circular [`Arc`]. That
//! one representation covers the parametric profiles (with their fillets), a section
//! drawn in the 2D editor and one read from a drawing, and it makes the properties
//! **exact**: [`Contours::moments`] integrates area, centroid and the second moments in
//! closed form, so a round bar answers `pi d^2 / 4` and not a polygon approximation of
//! it (see [`super::properties`]).
//!
//! Coordinates are SI metres, like the rest of the model.

use bevy::math::DVec2;

/// How far, in metres, two points of a contour may be apart and still be the same one.
///
/// A value read from a file keeps only the decimals it was written with, so a contour
/// coming back from disk is closed to the precision of the text, not to the last bit of
/// the `f64` it was built from.
pub(crate) const TOLERANCE: f64 = 1e-9;

/// A circular arc of an [`Edge`].
///
/// The edge leaves `from` and reaches `to` along the circle of `center` and `radius`,
/// turning counter-clockwise when `ccw`. The two ends lie on that circle (the loader
/// checks it with [`Contours::validate`]), so the radius is a property of the arc rather
/// than something derived from the ends - which keeps a half turn from being ambiguous.
///
/// An arc never spans a whole turn: a full circle is two half-turn arcs, so `from` and
/// `to` stay distinct.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arc {
    /// Centre of the circle the edge runs on.
    pub(crate) center: DVec2,
    /// Radius of that circle, in metres.
    pub(crate) radius: f64,
    /// Whether the edge runs counter-clockwise from `from` to `to`.
    pub(crate) ccw: bool,
}

impl Arc {
    /// The angles the edge spans, from the one of `from` to the one of `to`.
    ///
    /// The turn is normalised to the direction the arc runs in, so a counter-clockwise
    /// arc always ends at a greater angle than it starts (a clockwise one at a smaller
    /// angle), by at most one whole turn.
    pub(crate) fn sweep(&self, from: DVec2, to: DVec2) -> (f64, f64) {
        use std::f64::consts::TAU;
        let start = (from.y - self.center.y).atan2(from.x - self.center.x);
        let end = (to.y - self.center.y).atan2(to.x - self.center.x);
        let mut delta = end - start;
        if self.ccw {
            while delta <= 0.0 {
                delta += TAU;
            }
        } else {
            while delta >= 0.0 {
                delta -= TAU;
            }
        }
        (start, start + delta)
    }
}

/// One edge of a closed contour: a straight line or a circular arc from `from` to `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Edge {
    /// Where the edge starts.
    pub(crate) from: DVec2,
    /// Where the edge ends.
    pub(crate) to: DVec2,
    /// The arc the edge runs on, or `None` for a straight line.
    pub(crate) arc: Option<Arc>,
}

impl Edge {
    /// A straight edge from `from` to `to`.
    pub(crate) fn line(from: DVec2, to: DVec2) -> Self {
        Self {
            from,
            to,
            arc: None,
        }
    }

    /// A counter-clockwise or clockwise arc from `from` to `to` on the given circle.
    pub(crate) fn arc(from: DVec2, to: DVec2, center: DVec2, radius: f64, ccw: bool) -> Self {
        Self {
            from,
            to,
            arc: Some(Arc {
                center,
                radius,
                ccw,
            }),
        }
    }

    /// `∫ u^a v^b dv` along the edge, in closed form.
    fn moment(&self, a: u32, b: u32) -> f64 {
        match self.arc {
            None => line_moment(self.from, self.to, a, b),
            Some(arc) => {
                let (start, end) = arc.sweep(self.from, self.to);
                arc_moment(arc.center, arc.radius, start, end, a, b)
            }
        }
    }

    /// Whether both ends lie on the circle of the arc, within `tolerance`.
    fn arc_is_on_circle(&self, tolerance: f64) -> bool {
        let Some(arc) = self.arc else {
            return true;
        };
        let allowance = tolerance + 1e-9 * arc.radius;
        (self.from.distance(arc.center) - arc.radius).abs() <= allowance
            && (self.to.distance(arc.center) - arc.radius).abs() <= allowance
    }
}

/// One closed contour: its edges, each starting where the previous one ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Loop {
    /// The edges, in order; the last one ends where the first one starts.
    pub(crate) edges: Vec<Edge>,
}

impl Loop {
    /// The signed area the loop encloses: positive counter-clockwise, negative clockwise.
    pub(crate) fn signed_area(&self) -> f64 {
        self.edges.iter().map(|edge| edge.moment(1, 0)).sum()
    }

    /// Whether the loop winds counter-clockwise, i.e. encloses a positive area.
    pub(crate) fn is_ccw(&self) -> bool {
        self.signed_area() > 0.0
    }

    /// The same loop walked the other way round, a hole becoming an outline and back.
    ///
    /// The edges are reversed and their ends swapped; an arc traversed backwards turns the other
    /// way on the same circle, so its `ccw` flag flips with the ends.
    pub(crate) fn reversed(&self) -> Self {
        Self {
            edges: self
                .edges
                .iter()
                .rev()
                .map(|edge| Edge {
                    from: edge.to,
                    to: edge.from,
                    arc: edge.arc.map(|arc| Arc {
                        ccw: !arc.ccw,
                        ..arc
                    }),
                })
                .collect(),
        }
    }

    /// The length of the loop's boundary, in metres: the sum of its edges, arcs by their sweep.
    ///
    /// Exact - a circular arc contributes `radius * sweep`, never the chords that approximate it.
    pub(crate) fn perimeter(&self) -> f64 {
        self.edges
            .iter()
            .map(|edge| match edge.arc {
                None => edge.from.distance(edge.to),
                Some(arc) => {
                    let (start, end) = arc.sweep(edge.from, edge.to);
                    arc.radius * (end - start).abs()
                }
            })
            .sum()
    }

    /// The loop's boundary as a polyline, arcs sampled so their chord error stays under `chord`.
    ///
    /// The points are a ring: the closing edge from the last one back to the first is implicit.
    /// A straight loop comes back exactly as it was drawn, so a section entered by hand is never
    /// altered by the sampling - only its arcs are.
    pub(crate) fn polyline(&self, chord: f64) -> Vec<DVec2> {
        let mut points = Vec::new();
        for edge in &self.edges {
            points.push(edge.from);
            let Some(arc) = edge.arc else {
                continue;
            };
            let (start, end) = arc.sweep(edge.from, edge.to);
            let samples = arc_samples(arc.radius, (end - start).abs(), chord);
            for step in 1..samples {
                let angle = start + (end - start) * step as f64 / samples as f64;
                points.push(DVec2::new(
                    arc.center.x + arc.radius * angle.cos(),
                    arc.center.y + arc.radius * angle.sin(),
                ));
            }
        }
        points
    }
}

/// How many chords an arc of `radius` and `sweep` needs for a sagitta no larger than `chord`.
///
/// A chord spanning `step` radians stands `radius * (1 - cos(step / 2))` off the circle, so the
/// step is the inverse of that and the count is the sweep divided by it. The count is bounded so a
/// tiny tolerance cannot ask for millions of points.
pub(crate) fn arc_samples(radius: f64, sweep: f64, chord: f64) -> usize {
    /// Most samples one arc may take, whatever tolerance it was asked for.
    const MAX_SAMPLES: usize = 4096;
    if !radius.is_finite() || radius <= 0.0 || !sweep.is_finite() {
        return 1;
    }
    // A chord larger than half the radius is not a tolerance but a coarse request; zero is
    // meaningless, and both fall back to a thousandth of the radius.
    let chord = if chord.is_finite() && chord > 0.0 {
        chord.min(radius * 0.5)
    } else {
        radius * 1e-3
    };
    let step = 2.0 * (1.0 - chord / radius).clamp(0.0, 1.0).acos();
    if step <= 0.0 {
        return 1;
    }
    ((sweep / step).ceil() as usize).clamp(1, MAX_SAMPLES)
}

/// A builder for one closed contour: it remembers the point the next edge starts from.
#[derive(Debug, Clone)]
pub(crate) struct Outline {
    /// Where the outline starts, and where its last edge has to come back.
    start: DVec2,
    /// Where the next edge starts.
    current: DVec2,
    /// The edges drawn so far.
    edges: Vec<Edge>,
}

impl Outline {
    /// An outline that starts at `start`.
    pub(crate) fn new(start: DVec2) -> Self {
        Self {
            start,
            current: start,
            edges: Vec::new(),
        }
    }

    /// Adds a straight edge to `to`.
    pub(crate) fn line(&mut self, to: DVec2) {
        self.edges.push(Edge::line(self.current, to));
        self.current = to;
    }

    /// Adds an arc to `to`, on the circle of `center` and `radius`.
    pub(crate) fn arc(&mut self, to: DVec2, center: DVec2, radius: f64, ccw: bool) {
        self.edges
            .push(Edge::arc(self.current, to, center, radius, ccw));
        self.current = to;
    }

    /// The closed contour, if the outline came back to its start.
    pub(crate) fn close(self) -> Option<Loop> {
        if self.edges.is_empty() || self.current != self.start {
            return None;
        }
        Some(Loop { edges: self.edges })
    }
}

/// The raw integrals of a whole section, about the origin of the section plane.
///
/// Every value is a `∮ u^a v^b dv` integral over all loops, so a clockwise hole
/// subtracts from a counter-clockwise outline without a special case.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Moments {
    /// Signed area, `∮ u dv` - positive for a counter-clockwise outline.
    pub(crate) area: f64,
    /// `∫∫ u dA`.
    pub(crate) sx: f64,
    /// `∫∫ v dA`.
    pub(crate) sy: f64,
    /// `∫∫ v^2 dA`, the second moment about the horizontal (`Y`) axis.
    pub(crate) iy: f64,
    /// `∫∫ u^2 dA`, the second moment about the vertical (`Z`) axis.
    pub(crate) iz: f64,
    /// `∫∫ u v dA`, the product of inertia.
    pub(crate) iyz: f64,
}

impl Moments {
    /// Whether every value is a finite number.
    pub(crate) fn is_finite(&self) -> bool {
        [self.area, self.sx, self.sy, self.iy, self.iz, self.iyz]
            .into_iter()
            .all(f64::is_finite)
    }
}

/// Everything a section's geometry is made of.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Contours {
    /// The closed loops: the counter-clockwise outline first, the clockwise holes after it.
    pub(crate) loops: Vec<Loop>,
}

/// Why a contour cannot describe a section.
#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum ContourError {
    /// A loop carries no edge at all.
    #[error("a contour has no edge")]
    EmptyLoop,
    /// A value of the contour is not a finite number.
    #[error("the contour has a value that is not a finite number")]
    NotFinite,
    /// The edges of a loop do not meet end to end.
    #[error("the edges of a contour do not meet end to end")]
    Disconnected,
    /// An arc's ends do not lie on its circle.
    #[error("an arc does not end on the circle its centre and radius describe")]
    OffCircle,
    /// The contour encloses no area (or only holes).
    #[error("the section encloses no area")]
    NoArea,
}

impl Contours {
    /// The loops of a section, the counter-clockwise outline first.
    pub(crate) fn of(loops: Vec<Loop>) -> Self {
        Self { loops }
    }

    /// The raw integrals of the whole section about the origin.
    pub(crate) fn moments(&self) -> Moments {
        let mut moments = Moments::default();
        for edges in self.loops.iter().map(|contour| &contour.edges) {
            for edge in edges {
                moments.area += edge.moment(1, 0);
                moments.sx += 0.5 * edge.moment(2, 0);
                moments.sy += edge.moment(1, 1);
                moments.iz += edge.moment(3, 0) / 3.0;
                moments.iy += edge.moment(1, 2);
                moments.iyz += 0.5 * edge.moment(2, 1);
            }
        }
        moments
    }

    /// The smallest rectangle that holds the section, as `(min, max)`.
    ///
    /// The extreme of an arc is not one of its ends - the top of a circle is neither of the two
    /// points its half turns meet at - so the four cardinal points each arc runs through are
    /// folded in as well.
    pub(crate) fn bounds(&self) -> Option<(DVec2, DVec2)> {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        let mut min = DVec2::splat(f64::INFINITY);
        let mut max = DVec2::splat(f64::NEG_INFINITY);
        let mut include = |point: DVec2| {
            min = min.min(point);
            max = max.max(point);
        };
        for edge in self.loops.iter().flat_map(|contour| &contour.edges) {
            include(edge.from);
            include(edge.to);
            let Some(arc) = edge.arc else {
                continue;
            };
            let (start, end) = arc.sweep(edge.from, edge.to);
            let sweep = (end - start).abs();
            for angle in [0.0, FRAC_PI_2, PI, 1.5 * PI] {
                let distance = if arc.ccw {
                    (angle - start).rem_euclid(TAU)
                } else {
                    (start - angle).rem_euclid(TAU)
                };
                if distance <= sweep {
                    include(DVec2::new(
                        arc.center.x + arc.radius * angle.cos(),
                        arc.center.y + arc.radius * angle.sin(),
                    ));
                }
            }
        }
        (min.x <= max.x && min.y <= max.y).then_some((min, max))
    }

    /// Checks that every loop is closed, every arc ends on its circle, and the section
    /// encloses a positive area.
    ///
    /// `tolerance` is the distance, in metres, two points may be apart and still count as
    /// the same one: a value read from a file keeps only the first decimals of the
    /// `f64` it was written from, so the check cannot be exact.
    ///
    /// # Errors
    ///
    /// [`ContourError`] naming what is wrong; a refused contour is never used.
    pub(crate) fn validate(&self, tolerance: f64) -> Result<(), ContourError> {
        if self.loops.is_empty() {
            return Err(ContourError::NoArea);
        }
        for contour in &self.loops {
            if contour.edges.is_empty() {
                return Err(ContourError::EmptyLoop);
            }
            for edge in &contour.edges {
                if !edge.from.is_finite() || !edge.to.is_finite() {
                    return Err(ContourError::NotFinite);
                }
                if let Some(arc) = edge.arc
                    && (!arc.center.is_finite() || !arc.radius.is_finite() || arc.radius <= 0.0)
                {
                    return Err(ContourError::NotFinite);
                }
                if !edge.arc_is_on_circle(tolerance) {
                    return Err(ContourError::OffCircle);
                }
            }
            let first = contour.edges.first().map(|edge| edge.from);
            let mut current = first;
            for edge in &contour.edges {
                if Some(edge.from) != current {
                    return Err(ContourError::Disconnected);
                }
                current = Some(edge.to);
            }
            if current != first {
                return Err(ContourError::Disconnected);
            }
        }
        let moments = self.moments();
        if !moments.is_finite() {
            return Err(ContourError::NotFinite);
        }
        if moments.area <= 0.0 {
            return Err(ContourError::NoArea);
        }
        Ok(())
    }

    /// Checks the contours and answers their integrals.
    ///
    /// # Errors
    ///
    /// [`ContourError`] when the contours are not a section.
    pub(crate) fn measure(&self, tolerance: f64) -> Result<Moments, ContourError> {
        self.validate(tolerance)?;
        Ok(self.moments())
    }

    /// Whether the contours describe a section: closed loops around a positive area.
    pub(crate) fn is_section(&self) -> bool {
        self.validate(TOLERANCE).is_ok()
    }

    /// Every loop as a polyline, with each arc sampled finely enough to read on screen.
    ///
    /// Preview only - the measurements never use it, so the sampling cannot make a
    /// property drift.
    pub(crate) fn polylines(&self) -> Vec<Vec<DVec2>> {
        const SAMPLES_PER_TURN: f64 = 72.0;
        self.loops
            .iter()
            .map(|contour| {
                let mut points = Vec::new();
                for edge in &contour.edges {
                    points.push(edge.from);
                    if let Some(arc) = edge.arc {
                        let (start, end) = arc.sweep(edge.from, edge.to);
                        let samples = (((end - start).abs() * SAMPLES_PER_TURN
                            / std::f64::consts::TAU)
                            .ceil() as usize)
                            .max(1);
                        for step in 1..samples {
                            let angle = start + (end - start) * step as f64 / samples as f64;
                            points.push(DVec2::new(
                                arc.center.x + arc.radius * angle.cos(),
                                arc.center.y + arc.radius * angle.sin(),
                            ));
                        }
                    }
                }
                points
            })
            .collect()
    }
}

/// The coefficients of `(constant + slope * t)^degree`, lowest power first.
fn poly_pow(constant: f64, slope: f64, degree: u32) -> Vec<f64> {
    (0..=degree)
        .map(|power| {
            binomial(degree, power)
                * constant.powi((degree - power) as i32)
                * slope.powi(power as i32)
        })
        .collect()
}

/// The product of two polynomials, lowest power first.
fn poly_mul(left: &[f64], right: &[f64]) -> Vec<f64> {
    let mut product = vec![0.0; left.len() + right.len() - 1];
    for (index, a) in left.iter().enumerate() {
        for (offset, b) in right.iter().enumerate() {
            product[index + offset] += a * b;
        }
    }
    product
}

/// `∫0^1 p(t) dt` of a polynomial given lowest power first.
fn integrate_unit(polynomial: &[f64]) -> f64 {
    polynomial
        .iter()
        .enumerate()
        .map(|(power, coefficient)| coefficient / (power + 1) as f64)
        .sum()
}

/// The binomial coefficient `n choose k`, for the small degrees a section needs.
fn binomial(n: u32, k: u32) -> f64 {
    if k > n {
        return 0.0;
    }
    let mut coefficient = 1.0;
    for step in 0..k {
        coefficient = coefficient * (n - step) as f64 / (step + 1) as f64;
    }
    coefficient
}

/// `∫ u^a v^b dv` along the straight edge from `from` to `to`.
fn line_moment(from: DVec2, to: DVec2, a: u32, b: u32) -> f64 {
    let du = to.x - from.x;
    let dv = to.y - from.y;
    let u = poly_pow(from.x, du, a);
    let v = poly_pow(from.y, dv, b);
    dv * integrate_unit(&poly_mul(&u, &v))
}

/// `∫ u^a v^b dv` along the arc of `center` and `radius` from angle `start` to `end`.
///
/// The arc is `(cu + r cos θ, cv + r sin θ)` with `dv = r cos θ dθ`, so the integral
/// becomes a sum of `∫ cos^p θ sin^m θ dθ` terms, each of which [`trig_integral`]
/// answers exactly.
fn arc_moment(center: DVec2, radius: f64, start: f64, end: f64, a: u32, b: u32) -> f64 {
    let mut total = 0.0;
    for k in 0..=a {
        let u_term = binomial(a, k) * center.x.powi((a - k) as i32) * radius.powi(k as i32);
        for l in 0..=b {
            let v_term = binomial(b, l) * center.y.powi((b - l) as i32) * radius.powi(l as i32);
            // `cos^k θ sin^l θ` times the `cos θ` of the differential.
            total += u_term * v_term * trig_integral(k + 1, l, start, end);
        }
    }
    radius * total
}

/// `(re, im)`: just enough complex arithmetic to expand a trig power.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Complex {
    /// Real part.
    re: f64,
    /// Imaginary part.
    im: f64,
}

impl Complex {
    /// The zero of the ring.
    const ZERO: Self = Self { re: 0.0, im: 0.0 };
    /// The unit of the ring.
    const ONE: Self = Self { re: 1.0, im: 0.0 };

    /// `re + im i`.
    fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// `e^{i angle}`.
    fn on_circle(angle: f64) -> Self {
        Self::new(angle.cos(), angle.sin())
    }

    /// The sum of two values.
    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }

    /// The difference of two values.
    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }

    /// The product of two values.
    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

/// `∫ start..end cos^p θ sin^m θ dθ`, exactly.
///
/// `cos^p θ sin^m θ` is expanded into complex exponentials (`cos = (z + z^-1)/2`,
/// `sin = (z - z^-1)/(2i)`, `z = e^{iθ}`), so the integral becomes a short sum of
/// `e^{ijθ}` terms, each of which integrates in closed form.
fn trig_integral(p: u32, m: u32, start: f64, end: f64) -> f64 {
    let n = (p + m) as i32;
    let mut coefficients = vec![Complex::ZERO; (2 * n + 1) as usize];
    coefficients[n as usize] = Complex::ONE;
    for _ in 0..p {
        shift(&mut coefficients, n, false);
    }
    for _ in 0..m {
        shift(&mut coefficients, n, true);
    }

    let mut scale = Complex::ONE;
    for _ in 0..p {
        scale = scale.mul(Complex::new(0.5, 0.0));
    }
    for _ in 0..m {
        // `1 / (2i) = -i / 2`.
        scale = scale.mul(Complex::new(0.0, -0.5));
    }

    let mut total = Complex::ZERO;
    for (index, coefficient) in coefficients.iter().enumerate() {
        let frequency = index as i32 - n;
        let integral = if frequency == 0 {
            Complex::new(end - start, 0.0)
        } else {
            let at_end = Complex::on_circle(frequency as f64 * end);
            let at_start = Complex::on_circle(frequency as f64 * start);
            at_end
                .sub(at_start)
                .mul(Complex::new(0.0, -1.0 / frequency as f64))
        };
        total = total.add(coefficient.mul(integral));
    }
    total.mul(scale).re
}

/// Multiplies an exponential expansion by `(z + z^-1)`, or by `(z - z^-1)` when `minus`.
///
/// The exponents of the terms after `t` multiplications lie in `[-(t-1), t-1]`, so a call made
/// while fewer than `n` multiplications have run keeps both neighbours inside the array; a term
/// that is zero is skipped instead of being shifted.
fn shift(coefficients: &mut [Complex], n: i32, minus: bool) {
    let before = coefficients.to_vec();
    for coefficient in coefficients.iter_mut() {
        *coefficient = Complex::ZERO;
    }
    for (index, value) in before.iter().enumerate() {
        if *value == Complex::ZERO {
            continue;
        }
        let frequency = index as i32 - n;
        let up = (frequency + 1 + n) as usize;
        let down = (frequency - 1 + n) as usize;
        coefficients[up] = coefficients[up].add(*value);
        coefficients[down] = if minus {
            coefficients[down].sub(*value)
        } else {
            coefficients[down].add(*value)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::f64::consts::{PI, TAU};

    /// A close-enough comparison for values computed two different ways.
    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
            "{actual} is not {expected}"
        );
    }

    /// The unit square, counter-clockwise.
    fn square() -> Contours {
        let mut outline = Outline::new(DVec2::new(0.0, 0.0));
        outline.line(DVec2::new(1.0, 0.0));
        outline.line(DVec2::new(1.0, 1.0));
        outline.line(DVec2::new(0.0, 1.0));
        outline.line(DVec2::new(0.0, 0.0));
        Contours::of(vec![outline.close().expect("the outline closes")])
    }

    /// A circle of `radius` around the origin: two counter-clockwise half turns.
    fn circle(radius: f64) -> Loop {
        let mut outline = Outline::new(DVec2::new(radius, 0.0));
        outline.arc(DVec2::new(-radius, 0.0), DVec2::ZERO, radius, true);
        outline.arc(DVec2::new(radius, 0.0), DVec2::ZERO, radius, true);
        outline.close().expect("the circle closes")
    }

    #[test]
    fn a_square_measures_itself() {
        let moments = square().moments();
        close(moments.area, 1.0);
        close(moments.sx, 0.5);
        close(moments.sy, 0.5);
        // About the origin: ∫∫u² dA = ∫∫v² dA = 1/3, ∫∫uv dA = 1/4.
        close(moments.iz, 1.0 / 3.0);
        close(moments.iy, 1.0 / 3.0);
        close(moments.iyz, 1.0 / 4.0);
    }

    #[test]
    fn a_clockwise_hole_subtracts_from_the_outline() {
        // The unit square with a half-size square hole, turned the other way round.
        let mut hole = Outline::new(DVec2::new(0.25, 0.25));
        hole.line(DVec2::new(0.25, 0.75));
        hole.line(DVec2::new(0.75, 0.75));
        hole.line(DVec2::new(0.75, 0.25));
        hole.line(DVec2::new(0.25, 0.25));
        let mut contours = square();
        contours.loops.push(hole.close().expect("the hole closes"));

        let moments = contours.moments();
        close(moments.area, 1.0 - 0.25);
        // The centroid is still the centre of the square.
        close(moments.sx / moments.area, 0.5);
        close(moments.sy / moments.area, 0.5);
    }

    #[test]
    fn a_circle_measures_pi_exactly() {
        // An arc is integrated in closed form, so a round bar does not answer a polygon.
        let contours = Contours::of(vec![circle(1.0)]);
        let moments = contours.moments();
        close(moments.area, PI);
        close(moments.sx, 0.0);
        close(moments.sy, 0.0);
        // ∫∫u² dA = ∫∫v² dA = pi / 4 for the unit disc.
        close(moments.iz, PI / 4.0);
        close(moments.iy, PI / 4.0);
        close(moments.iyz, 0.0);
    }

    #[test]
    fn the_trig_integrals_are_exact() {
        close(trig_integral(0, 0, 0.0, 2.0), 2.0);
        close(trig_integral(0, 0, -1.0, 3.0), 4.0);
        // ∫cos = sin, ∫sin = -cos.
        close(trig_integral(1, 0, 0.0, PI / 2.0), 1.0);
        close(trig_integral(0, 1, 0.0, PI / 2.0), 1.0);
        // Over a whole turn every odd power vanishes and the even ones are known.
        close(trig_integral(1, 0, 0.0, TAU), 0.0);
        close(trig_integral(3, 0, 0.0, TAU), 0.0);
        close(trig_integral(0, 2, 0.0, TAU), PI);
        close(trig_integral(2, 0, 0.0, TAU), PI);
        close(trig_integral(4, 0, 0.0, TAU), 3.0 * PI / 4.0);
        close(trig_integral(2, 2, 0.0, TAU), PI / 4.0);
    }

    #[test]
    fn an_arc_integral_agrees_with_a_numerical_one() {
        // ∫ u² v dv over a quarter turn of the unit circle around the origin is
        // ∫ cos²θ sinθ cosθ dθ = ... whatever it is, both routes must agree.
        let exact = arc_moment(DVec2::ZERO, 1.0, 0.0, PI / 2.0, 2, 1);
        let step = PI / 2.0 / 20_000.0;
        let mut numeric = 0.0;
        for panel in 0..20_000 {
            let a = panel as f64 * step;
            let b = a + step;
            let middle = (a + b) * 0.5;
            let function = |angle: f64| angle.cos().powi(2) * angle.sin() * angle.cos();
            numeric += (b - a) / 6.0 * (function(a) + 4.0 * function(middle) + function(b));
        }
        close(exact, numeric);
    }

    #[test]
    fn an_outline_that_does_not_close_is_no_contour() {
        let mut outline = Outline::new(DVec2::new(0.0, 0.0));
        outline.line(DVec2::new(1.0, 0.0));
        assert_eq!(outline.close(), None);
    }

    #[test]
    fn a_well_formed_contour_validates_and_a_broken_one_does_not() {
        assert_eq!(square().validate(1e-9), Ok(()));
        assert_eq!(Contours::of(vec![circle(0.5)]).validate(1e-9), Ok(()));

        // No loop at all is no section.
        assert_eq!(
            Contours::of(Vec::new()).validate(1e-9),
            Err(ContourError::NoArea)
        );

        // A contour whose edges do not meet is refused.
        let mut broken = square();
        broken.loops[0].edges[1].from = DVec2::new(2.0, 0.0);
        assert_eq!(broken.validate(1e-9), Err(ContourError::Disconnected));

        // An arc whose end is off its circle is refused, not silently reshaped.
        let mut off = Outline::new(DVec2::new(1.0, 0.0));
        off.arc(DVec2::new(0.0, 1.5), DVec2::ZERO, 1.0, true);
        off.line(DVec2::new(1.0, 0.0));
        assert_eq!(
            Contours::of(vec![off.close().expect("it closes")]).validate(1e-9),
            Err(ContourError::OffCircle)
        );
    }

    #[test]
    fn the_bounds_hold_every_point() {
        let (min, max) = square().bounds().expect("a square has bounds");
        assert_eq!(min, DVec2::ZERO);
        assert_eq!(max, DVec2::splat(1.0));
        let (min, max) = Contours::of(vec![circle(2.0)])
            .bounds()
            .expect("a circle has bounds");
        close(min.x, -2.0);
        close(max.y, 2.0);
    }
}
