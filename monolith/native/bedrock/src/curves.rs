//! The curves an animation can move along, by name (Settings → Animations → Windows & panels).
//!
//! This file is twice: in native/bar/src (Settings, the previews, Hyprland's file) and in
//! native/bedrock/src (Bedrock moves by them); a test keeps the two equal. An id is written to
//! config files (animations.toml `open_ease = "glide"`, Hyprland's `hl.curve("monolith_glide", …)`):
//! never rename one.
//!
//! The first ones are Hyprland's own under names of ours (its name is in `was`), the families
//! after them the ones of easings.net (Breeze is its sine, Gentle quad, Smooth cubic, Firm quart,
//! Strong quint, Rocket expo, Arc circ, Slingshot back), then the ones from Material and from
//! what people's configs pass round, then the springs.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// a cubic Bézier from (0,0) to (1,1): its two middle points
    Bezier(f64, f64, f64, f64),
    /// a spring by its damping ratio: 1 settles without going past, less bounces
    Spring(f64),
}

#[derive(Clone, Copy, Debug)]
pub struct Curve {
    pub id: &'static str,
    pub name: &'static str,
    /// what others call it ("" where it's only ours)
    pub was: &'static str,
    pub shape: Shape,
}

const fn b(id: &'static str, name: &'static str, was: &'static str, p: [f64; 4]) -> Curve { Curve { id, name, was, shape: Shape::Bezier(p[0], p[1], p[2], p[3]) } }
const fn s(id: &'static str, name: &'static str, was: &'static str, z: f64) -> Curve { Curve { id, name, was, shape: Shape::Spring(z) } }

pub const CURVES: &[Curve] = &[
    // Hyprland's
    b("classic", "Classic", "default", [0.0, 0.75, 0.15, 1.0]),
    b("glide", "Glide", "easeOutQuint", [0.23, 1.0, 0.32, 1.0]),
    b("swell", "Swell", "easeInOutCubic", [0.65, 0.05, 0.36, 1.0]),
    b("swift", "Swift", "quick", [0.15, 0.0, 0.1, 1.0]),
    b("steady", "Steady", "linear", [0.0, 0.0, 1.0, 1.0]),
    b("nearly-steady", "Nearly steady", "almostLinear", [0.5, 0.5, 0.75, 1.0]),
    b("overshoot", "Overshoot", "overshoot", [0.5, 0.9, 0.1, 1.1]),
    b("little-leap", "Little leap", "myBezier", [0.05, 0.9, 0.1, 1.05]),
    // easings.net's families
    b("breeze-out", "Breeze, slowing down", "easeOutSine", [0.61, 1.0, 0.88, 1.0]),
    b("breeze-in", "Breeze, speeding up", "easeInSine", [0.12, 0.0, 0.39, 0.0]),
    b("breeze", "Breeze, both", "easeInOutSine", [0.37, 0.0, 0.63, 1.0]),
    b("gentle-out", "Gentle, slowing down", "easeOutQuad", [0.5, 1.0, 0.89, 1.0]),
    b("gentle-in", "Gentle, speeding up", "easeInQuad", [0.11, 0.0, 0.5, 0.0]),
    b("gentle", "Gentle, both", "easeInOutQuad", [0.45, 0.0, 0.55, 1.0]),
    b("smooth-out", "Smooth, slowing down", "easeOutCubic", [0.33, 1.0, 0.68, 1.0]),
    b("smooth-in", "Smooth, speeding up", "easeInCubic", [0.32, 0.0, 0.67, 0.0]),
    b("firm-out", "Firm, slowing down", "easeOutQuart", [0.25, 1.0, 0.5, 1.0]),
    b("firm-in", "Firm, speeding up", "easeInQuart", [0.5, 0.0, 0.75, 0.0]),
    b("firm", "Firm, both", "easeInOutQuart", [0.76, 0.0, 0.24, 1.0]),
    b("strong-in", "Strong, speeding up", "easeInQuint", [0.64, 0.0, 0.78, 0.0]),
    b("strong", "Strong, both", "easeInOutQuint", [0.83, 0.0, 0.17, 1.0]),
    b("rocket-out", "Rocket, slowing down", "easeOutExpo", [0.16, 1.0, 0.3, 1.0]),
    b("rocket-in", "Rocket, speeding up", "easeInExpo", [0.7, 0.0, 0.84, 0.0]),
    b("rocket", "Rocket, both", "easeInOutExpo", [0.87, 0.0, 0.13, 1.0]),
    b("arc-out", "Arc, slowing down", "easeOutCirc", [0.0, 0.55, 0.45, 1.0]),
    b("arc-in", "Arc, speeding up", "easeInCirc", [0.55, 0.0, 1.0, 0.45]),
    b("arc", "Arc, both", "easeInOutCirc", [0.85, 0.0, 0.15, 1.0]),
    b("slingshot-out", "Slingshot, past the end", "easeOutBack", [0.34, 1.56, 0.64, 1.0]),
    b("slingshot-in", "Slingshot, pulled back first", "easeInBack", [0.36, 0.0, 0.66, -0.56]),
    b("slingshot", "Slingshot, both", "easeInOutBack", [0.68, -0.6, 0.32, 1.6]),
    // Material's, and what configs pass round
    b("arrive", "Arrive", "md3_decel", [0.05, 0.7, 0.1, 1.0]),
    b("depart", "Depart", "md3_accel", [0.3, 0.0, 0.8, 0.15]),
    b("paper", "Paper", "md3_standard", [0.2, 0.0, 0.0, 1.0]),
    b("pop", "Pop", "winIn", [0.1, 1.1, 0.1, 1.1]),
    b("wind-up", "Wind up", "winOut", [0.3, -0.3, 0.0, 1.0]),
    b("fluid", "Fluid", "fluent_decel", [0.1, 1.0, 0.0, 1.0]),
    // springs
    s("landing", "Soft landing (spring)", "", 1.0),
    s("easy-spring", "Easy spring", "easy", 0.78),
    s("rubber", "Rubber (spring)", "rubber", 0.6),
    s("bouncy", "Bouncy (spring)", "", 0.45),
    s("jelly", "Jelly (spring)", "", 0.3),
];

pub fn find(id: &str) -> Option<&'static Curve> { CURVES.iter().find(|c| c.id == id) }

/// "0.25, 0.1, 0.25, 1" as a curve of one's own: four numbers, the first and third within 0 to 1
/// (time only goes forwards), the others within what Hyprland takes too
pub fn typed(t: &str) -> Option<Shape> {
    let n: Vec<f64> = t.split(|c: char| c == ',' || c == ';' || c == '(' || c == ')' || c == '{' || c == '}' || c.is_whitespace()).filter(|w| !w.is_empty())
        .map(|w| w.parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<Vec<_>>>()?;
    let [x1, y1, x2, y2] = n[..] else { return None };
    ((0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2) && (-2.0..=3.0).contains(&y1) && (-2.0..=3.0).contains(&y2)).then_some(Shape::Bezier(x1, y1, x2, y2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_are_one_of_each_and_the_same_in_both_programs() {
        for (i, c) in CURVES.iter().enumerate() {
            assert!(CURVES[..i].iter().all(|o| o.id != c.id && o.name != c.name && o.shape != c.shape), "{} twice", c.id);
            assert!(c.id.chars().all(|x| x.is_ascii_lowercase() || x == '-'));
            if let Shape::Bezier(x1, _, x2, _) = c.shape { assert!((0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2), "{}: time goes back", c.id); }
        }
        let here = env!("CARGO_MANIFEST_DIR");
        let read = |p: &str| std::fs::read_to_string(format!("{here}/../{p}/src/curves.rs"));
        if let (Ok(a), Ok(b)) = (read("bar"), read("bedrock")) { assert!(a == b, "curves.rs differs between bar and bedrock: copy one over the other"); }
    }

    #[test]
    fn a_curve_of_ones_own() {
        assert_eq!(typed("0.25, 0.1, 0.25, 1"), Some(Shape::Bezier(0.25, 0.1, 0.25, 1.0)));
        assert_eq!(typed("{ {0.5, 0.9}, {0.1, 1.1} }"), Some(Shape::Bezier(0.5, 0.9, 0.1, 1.1)));
        for bad in ["", "1 2 3", "0.1 0.2 0.3 x", "1.2 0 0 1", "0 9 0 1", "nan 0 0 1", "0 0 1 1 1"] { assert_eq!(typed(bad), None, "{bad}"); }
    }
}
