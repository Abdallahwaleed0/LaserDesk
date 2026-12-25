//! Precise drawing, the way AutoCAD does it. No window is needed here, so it is easy to test.
//!
//! * angle snapping (free, or steps of 90 / 45 / 30 / 15 degrees);
//! * the values typed while drawing: length and angle for a line, radius or diameter for a circle, width and
//!   height for a rectangle, X and Y for a start point. Arabic-Indic digits, a comma as decimal point and
//!   simple sums such as `100/3` or `12.5+4` are understood;
//! * where a line, circle or rectangle ends for the mouse position and the typed values.
//!
//! Angles are in degrees, 0 = to the right, counter-clockwise positive (Y points up).

use crate::geometry::Pt;

/// 0 = free
pub const ANGLE_STEPS: [f64; 5] = [0.0, 90.0, 45.0, 30.0, 15.0];

fn western(c: char) -> Option<char> {
    Some(match c {
        '٠'..='٩' => char::from_digit(c as u32 - '٠' as u32, 10)?,
        '۰'..='۹' => char::from_digit(c as u32 - '۰' as u32, 10)?,
        '٫' | '،' | ',' => '.',
        '−' => '-',
        '×' => '*',
        '÷' => '/',
        '0'..='9' | '.' | '+' | '-' | '*' | '/' | '(' | ')' => c,
        _ => return None,
    })
}

/// Can this character be part of a typed number?
pub fn allowed(c: char) -> bool {
    c == ' ' || western(c).is_some()
}

struct Sum<'a> {
    s: &'a [u8],
    p: usize,
    depth: u32,
}

impl Sum<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.p).copied()
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.p += 1;
            let r = self.product()?;
            v = if op == b'+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.signed()?;
        while let Some(op @ (b'*' | b'/')) = self.peek() {
            self.p += 1;
            let r = self.signed()?;
            if op == b'/' && r == 0.0 {
                return None;
            }
            v = if op == b'*' { v * r } else { v / r };
        }
        Some(v)
    }

    fn signed(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 200 {
            return None;
        }
        let v = match self.peek()? {
            b'+' => {
                self.p += 1;
                self.signed()
            }
            b'-' => {
                self.p += 1;
                self.signed().map(|v| -v)
            }
            b'(' => {
                self.p += 1;
                let v = self.sum()?;
                (self.peek()? == b')').then(|| self.p += 1)?;
                Some(v)
            }
            _ => {
                let start = self.p;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
                    self.p += 1;
                }
                std::str::from_utf8(&self.s[start..self.p]).ok()?.parse().ok()
            }
        };
        self.depth -= 1;
        v
    }
}

/// "25" gives 25, "٢٥٫٥" 25.5, "2,5" 2.5, "100/3" 33.33; nothing for text that is not a number.
pub fn parse_number(text: &str) -> Option<f64> {
    let s: String = text.chars().filter(|c| *c != ' ').map(western).collect::<Option<_>>()?;
    let mut sum = Sum { s: s.as_bytes(), p: 0, depth: 0 };
    let v = sum.sum()?;
    (sum.p == s.len() && v.is_finite()).then_some(v)
}

/// Nearest multiple of `step` (0 = free), in 0 to 360.
pub fn snap_angle(deg: f64, step: f64) -> f64 {
    let deg = if step > 0.0 { (deg / step).round_ties_even() * step } else { deg };
    deg.rem_euclid(360.0)
}

pub fn angle_of(dx: f64, dy: f64) -> f64 {
    dy.atan2(dx).to_degrees().rem_euclid(360.0)
}

pub fn polar(origin: Pt, length: f64, deg: f64) -> Pt {
    let a = deg.to_radians();
    [origin[0] + length * a.cos(), origin[1] + length * a.sin()]
}

/// End of a line from `start`: (point, angle, length).
/// Direction: the typed angle, else the mouse direction snapped to `step`.
/// Length: the typed length, else the mouse distance measured along that direction.
pub fn line_target(start: Pt, mouse: Pt, step: f64, length: Option<f64>, angle: Option<f64>) -> (Pt, f64, f64) {
    let (dx, dy) = (mouse[0] - start[0], mouse[1] - start[1]);
    let raw = angle_of(dx, dy);
    let dist = dx.hypot(dy);
    let a = angle.map_or_else(|| snap_angle(raw, step), |a| a.rem_euclid(360.0));
    let len = match length {
        Some(l) => l,
        None if angle.is_none() && step <= 0.0 => return (mouse, raw, dist),
        None => (dist * (raw - a).to_radians().cos()).max(0.0),
    };
    (polar(start, len, a), a, len)
}

pub fn circle_radius(center: Pt, mouse: Pt, radius: Option<f64>, diameter: Option<f64>) -> f64 {
    match (radius, diameter) {
        (Some(r), _) => r.abs(),
        (None, Some(d)) => d.abs() / 2.0,
        _ => (mouse[0] - center[0]).hypot(mouse[1] - center[1]),
    }
}

/// Opposite corner of a rectangle. A typed size goes the way the mouse points.
pub fn corner_target(start: Pt, mouse: Pt, width: Option<f64>, height: Option<f64>) -> Pt {
    let side = |typed: Option<f64>, d: f64| match typed {
        Some(t) if t >= 0.0 => t.copysign(if d == 0.0 { 1.0 } else { d }),
        Some(t) => t,
        None => d,
    };
    [start[0] + side(width, mouse[0] - start[0]), start[1] + side(height, mouse[1] - start[1])]
}

/// The two boxes next to the cursor while drawing. Typing goes into the active one, Tab moves on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typed {
    pub texts: [String; 2],
    pub active: usize,
}

impl Typed {
    pub fn type_text(&mut self, s: &str) -> bool {
        let before = self.texts[self.active].len();
        self.texts[self.active].extend(s.chars().filter(|c| allowed(*c)));
        self.texts[self.active].len() > before
    }

    pub fn backspace(&mut self) -> bool {
        self.texts[self.active].pop().is_some()
    }

    pub fn next(&mut self) {
        self.active = 1 - self.active;
    }

    pub fn value(&self, i: usize) -> Option<f64> {
        parse_number(&self.texts[i])
    }

    pub fn has_input(&self) -> bool {
        self.texts.iter().any(|t| !t.trim().is_empty())
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers() {
        assert_eq!(parse_number("25"), Some(25.0));
        assert_eq!(parse_number("٢٥٫٥"), Some(25.5));
        assert_eq!(parse_number("2,5"), Some(2.5));
        assert_eq!(parse_number(" 12.5 + 4 "), Some(16.5));
        assert_eq!(parse_number("-(2+3)*4"), Some(-20.0));
        assert!((parse_number("100/3").unwrap() - 33.333_333).abs() < 1e-5);
        for bad in ["", "abc", "1/0", "2+", "(3", "1..2", "3)"] {
            assert_eq!(parse_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn typed_boxes() {
        let mut t = Typed::default();
        assert!(t.type_text("12x"));
        assert!(!t.type_text("mm"));
        t.next();
        t.type_text("٤٥");
        assert_eq!((t.value(0), t.value(1)), (Some(12.0), Some(45.0)));
        assert!(t.backspace() && t.has_input());
        t.clear();
        assert!(!t.has_input() && !t.backspace());
    }
}
