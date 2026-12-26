//! The drawing area: grid, rulers, objects, handles, and what the mouse does there.

use crate::editor::{Drawn, Editor, Tool};
use crate::theme::*;
use iced::advanced::mouse::click;
use iced::mouse::{self, Button, ScrollDelta};
use iced::widget::canvas::{self, Action, Cache, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Font, Point, Rectangle, Renderer, Size, Theme, keyboard};
use laserdesk_core::cad::Snap;
use laserdesk_core::geometry::{Bounds, Matrix, Poly, Pt};
use laserdesk_core::jig::Jig;

const RULER: f32 = 22.0;
/// Lines drawn for one object at most; more cannot be told apart on a screen.
const MAX_LINES: usize = 12_000;

/// What part of the field is on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    /// Show all of this, whatever the size of the window.
    Fit(Bounds),
    Free { center: Pt, zoom: f64 },
}

/// Converts between the screen and millimetres.
#[derive(Debug, Clone, Copy)]
pub struct Map {
    center: Pt,
    /// pixels per mm
    pub zoom: f64,
    middle: [f64; 2],
}

impl Map {
    pub fn new(view: View, size: Size) -> Self {
        let (w, h) = (f64::from(size.width - RULER).max(10.0), f64::from(size.height - RULER).max(10.0));
        let middle = [f64::from(RULER) + w / 2.0, f64::from(RULER) + h / 2.0];
        match view {
            View::Free { center, zoom } => Self { center, zoom, middle },
            View::Fit(b) => {
                let zoom = (w / b.width().max(0.5)).min(h / b.height().max(0.5)) * 0.92;
                Self { center: b.center(), zoom: zoom.clamp(0.05, 2000.0), middle }
            }
        }
    }

    pub fn screen(&self, p: Pt) -> Point {
        Point::new(
            ((p[0] - self.center[0]) * self.zoom + self.middle[0]) as f32,
            (self.middle[1] - (p[1] - self.center[1]) * self.zoom) as f32,
        )
    }

    pub fn world(&self, p: Point) -> Pt {
        [
            (f64::from(p.x) - self.middle[0]) / self.zoom + self.center[0],
            (self.middle[1] - f64::from(p.y)) / self.zoom + self.center[1],
        ]
    }
}

/// What the mouse is doing.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Act {
    #[default]
    None,
    /// `grip` is the point of the selection that snaps.
    Move { from: Pt, grip: Pt, by: Matrix },
    /// `handle` as in `handles`; 8 turns the selection.
    Stretch { handle: usize, area: Bounds, by: Matrix },
    Band { from: Pt, to: Pt },
    Draw { from: Pt, to: Pt },
    /// Clicked corners of a line, and where the pointer is.
    Points { done: Poly, next: Pt },
    /// Move, copy or turn the selection from a base point to where the pointer is.
    Base { base: Pt, to: Pt, by: Matrix },
}

impl Act {
    pub fn matrix(&self) -> Option<Matrix> {
        match self {
            Self::Move { by, .. } | Self::Stretch { by, .. } | Self::Base { by, .. } => Some(*by),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Mouse {
    /// `spot` is the same place in pixels, from the top left corner of the field view.
    Down { at: Pt, zoom: f64, twice: bool, spot: Point },
    To { at: Pt, zoom: f64, spot: Point },
    Up,
    /// right click
    Finish,
    View(View),
}

/// Eight handles around the selection, then the one that turns it.
pub fn handles(b: Bounds, zoom: f64) -> [Pt; 9] {
    let [cx, cy] = b.center();
    [
        [b.x0, b.y0], [cx, b.y0], [b.x1, b.y0], [b.x1, cy], [b.x1, b.y1], [cx, b.y1], [b.x0, b.y1], [b.x0, cy],
        [cx, b.y1 + 26.0 / zoom],
    ]
}

/// The change made by pulling `handle` to `to`. Corners keep the proportions unless `free`.
pub fn stretch(handle: usize, b: Bounds, to: Pt, free: bool) -> Matrix {
    let [cx, cy] = b.center();
    if handle == 8 {
        let mut a = (to[1] - cy).atan2(to[0] - cx).to_degrees() - 90.0;
        if free {
            a = (a / 15.0).round() * 15.0;
        }
        return Matrix::rotate(a).about(cx, cy);
    }
    let h = handles(b, 1.0);
    let (own, fixed) = (h[handle], h[(handle + 4) % 8]);
    let k = |i: usize| {
        let len = own[i] - fixed[i];
        if len.abs() < 1e-9 { 1.0 } else { ((to[i] - fixed[i]) / len).max(0.01) }
    };
    let (mut kx, mut ky) = (k(0), k(1));
    match handle {
        1 | 5 => kx = 1.0,
        3 | 7 => ky = 1.0,
        _ if !free => {
            kx = kx.max(ky);
            ky = kx;
        }
        _ => {}
    }
    Matrix::scale(kx, ky).about(fixed[0], fixed[1])
}

#[derive(Default)]
pub struct Caches {
    pub grid: Cache,
    pub still: Cache,
}

pub struct Board<'a> {
    pub editor: &'a Editor,
    pub caches: &'a Caches,
    pub view: View,
    pub tool: Tool,
    pub act: &'a Act,
    pub even: bool,
    pub field: f64,
    pub lens: f64,
    pub jig: Option<&'a Jig>,
    /// Where the pointer has snapped to.
    pub snap: Option<(Pt, Snap)>,
    /// Names of the two boxes for typed sizes, and what is in them.
    pub typed: Option<([&'static str; 2], &'a laserdesk_core::drafting::Typed)>,
    pub pointer: Option<Pt>,
    /// Lines other objects are lined up with: (upright, where).
    pub guides: &'a [(bool, f64)],
    /// The frame the red light shows.
    pub light: Option<Bounds>,
    /// The object the laser marks now.
    pub marking: Option<Bounds>,
    pub show_grid: bool,
    pub show_fill: bool,
    /// The picture of the camera, laid on the field.
    pub camera: Option<&'a iced::widget::image::Handle>,
    /// With the camera on, the field is drawn in two sheets, so the picture lies under the objects.
    pub part: Part,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    All,
    /// Grid and camera picture.
    Back,
    /// Objects, handles and rulers.
    Front,
}

#[derive(Default)]
pub struct Hand {
    pan: Option<(Point, Pt)>,
    moved: bool,
    click: Option<click::Click>,
    down: bool,
}

impl Board<'_> {
    fn draw_object(&self, f: &mut Frame, map: &Map, d: &Drawn, on: bool, by: Option<Matrix>) {
        let rgb = |pen: usize| {
            let [r, g, b] = self.editor.doc.pens.get(pen).map_or([0; 3], laserdesk_core::pens::Pen::rgb);
            if on { [r, g, b] } else { [195, 200, 208] }
        };
        let at = |p: Pt| map.screen(by.map_or(p, |m| m.apply(p)));
        for (pen, p) in &d.pictures {
            let c = rgb(*pen);
            let b = by.map_or(p.bounds, |m| Bounds::of(&p.bounds.corners().map(|c| m.apply(c))).unwrap_or(p.bounds));
            let rgba: Vec<u8> = p.dark.iter().flat_map(|&a| [c[0], c[1], c[2], a]).collect();
            let (a, z) = (map.screen([b.x0, b.y1]), map.screen([b.x1, b.y0]));
            let area = Rectangle::new(a, Size::new(z.x - a.x, z.y - a.y));
            f.draw_image(area, canvas::Image::new(iced::widget::image::Handle::from_rgba(p.size[0], p.size[1], rgba)));
        }
        // without the fill lines, only the outline is drawn
        let outline = d.outline.as_ref().filter(|_| !self.show_fill).map(std::slice::from_ref);
        for (pen, lines) in outline.unwrap_or(&d.lines) {
            let [r, g, b] = rgb(*pen);
            let color = Color::from_rgb8(r, g, b);
            let step = lines.len().div_ceil(MAX_LINES).max(1);
            let path = Path::new(|p| {
                for l in lines.iter().step_by(step) {
                    if let [dot] = l[..] {
                        p.circle(at(dot), 1.6);
                        continue;
                    }
                    let mut last = at(l[0]);
                    p.move_to(last);
                    for &q in &l[1..] {
                        let q = at(q);
                        if q.distance(last) > 0.4 {
                            p.line_to(q);
                            last = q;
                        }
                    }
                    if l.len() > 2 && l.first() == l.last() {
                        p.close();
                    }
                }
            });
            f.stroke(&path, Stroke::default().with_color(color).with_width(1.0));
        }
    }

    fn draw_grid(&self, f: &mut Frame, map: &Map) {
        let size = f.size();
        f.fill_rectangle(Point::ORIGIN, size, CANVAS);
        let square = |side: f64| {
            let (a, b) = (map.screen([-side / 2.0, side / 2.0]), map.screen([side / 2.0, -side / 2.0]));
            (a, Size::new(b.x - a.x, b.y - a.y))
        };
        let (at, area) = square(self.field);
        f.fill_rectangle(at, area, Color::WHITE);
        let step = grid_step(map.zoom);
        let lines = |every: f64| {
            Path::new(|p| {
                let n = (self.field / 2.0 / every).floor() as i64;
                if n > 2000 {
                    return;
                }
                for i in -n..=n {
                    let v = i as f64 * every;
                    let x = map.screen([v, 0.0]).x;
                    let y = map.screen([0.0, v]).y;
                    p.move_to(Point::new(x, at.y));
                    p.line_to(Point::new(x, at.y + area.height));
                    p.move_to(Point::new(at.x, y));
                    p.line_to(Point::new(at.x + area.width, y));
                }
            })
        };
        if self.show_grid {
            f.stroke(&lines(step), Stroke::default().with_color(Color::from_rgb8(0xee, 0xf1, 0xf5)));
            f.stroke(&lines(step * 5.0), Stroke::default().with_color(Color::from_rgb8(0xdd, 0xe2, 0xea)));
        }
        let zero = map.screen([0.0, 0.0]);
        let cross = Path::new(|p| {
            p.move_to(Point::new(zero.x, at.y));
            p.line_to(Point::new(zero.x, at.y + area.height));
            p.move_to(Point::new(at.x, zero.y));
            p.line_to(Point::new(at.x + area.width, zero.y));
        });
        f.stroke(&cross, Stroke::default().with_color(BLUE_EDGE));
        f.stroke_rectangle(at, area, Stroke::default().with_color(Color::from_rgb8(0x94, 0xa3, 0xb8)).with_width(1.5));
        if self.lens > 0.0 && self.lens < self.field {
            let (at, area) = square(self.lens);
            f.stroke_rectangle(at, area, Stroke::default().with_color(RED).with_width(1.0));
        }
        let Some(j) = self.jig else { return };
        let dashed = Stroke { line_dash: canvas::LineDash { segments: &[5.0, 4.0], offset: 0 }, ..Stroke::default().with_color(AMBER) };
        for (i, [x, y]) in j.slots().into_iter().enumerate() {
            let (a, b) = (map.screen([x - j.slot_w / 2.0, y + j.slot_h / 2.0]), map.screen([x + j.slot_w / 2.0, y - j.slot_h / 2.0]));
            f.stroke_rectangle(a, Size::new(b.x - a.x, b.y - a.y), dashed);
            if b.x - a.x > 14.0 {
                f.fill_text(small_text((i + 1).to_string(), Point::new(a.x + 4.0, a.y + 9.0), AMBER));
            }
        }
    }

    fn draw_rulers(&self, f: &mut Frame, map: &Map) {
        let size = f.size();
        f.fill_rectangle(Point::ORIGIN, Size::new(size.width, RULER), Color::WHITE);
        f.fill_rectangle(Point::ORIGIN, Size::new(RULER, size.height), Color::WHITE);
        let step = grid_step(map.zoom) * 5.0;
        let (a, b) = (map.world(Point::new(RULER, size.height)), map.world(Point::new(size.width, RULER)));
        let ticks = Path::new(|p| {
            p.move_to(Point::new(0.0, RULER));
            p.line_to(Point::new(size.width, RULER));
            p.move_to(Point::new(RULER, 0.0));
            p.line_to(Point::new(RULER, size.height));
            for i in (a[0] / step).ceil() as i64..=(b[0] / step) as i64 {
                let x = map.screen([i as f64 * step, 0.0]).x;
                p.move_to(Point::new(x, RULER - 5.0));
                p.line_to(Point::new(x, RULER));
            }
            for i in (a[1] / step).ceil() as i64..=(b[1] / step) as i64 {
                let y = map.screen([0.0, i as f64 * step]).y;
                p.move_to(Point::new(RULER - 5.0, y));
                p.line_to(Point::new(RULER, y));
            }
        });
        f.stroke(&ticks, Stroke::default().with_color(Color::from_rgb8(0xc3, 0xc9, 0xd3)));
        let label = |v: f64, position: Point| Text { align_x: iced::alignment::Horizontal::Center.into(), ..small_text(crate::fields::show(v), position, MUTED) };
        for i in (a[0] / step).ceil() as i64..=(b[0] / step) as i64 {
            let v = i as f64 * step;
            f.fill_text(label(v, Point::new(map.screen([v, 0.0]).x, 8.0)));
        }
        for i in (a[1] / step).ceil() as i64..=(b[1] / step) as i64 {
            let v = i as f64 * step;
            let y = map.screen([0.0, v]).y;
            if y > RULER + 6.0 {
                f.fill_text(label(v, Point::new(9.0, y)));
            }
        }
        f.fill_rectangle(Point::ORIGIN, Size::new(RULER - 1.0, RULER - 1.0), Color::WHITE);
    }

    fn draw_overlay(&self, f: &mut Frame, map: &Map) {
        let blue = Stroke::default().with_color(BLUE).with_width(1.2);
        let by = self.act.matrix();
        if let Some(b) = self.editor.selection_bounds() {
            let m = by.unwrap_or_default();
            let turned = matches!(self.act, Act::Stretch { handle: 8, .. });
            let b = if turned { b } else { Bounds::of(&b.corners().map(|c| m.apply(c))).unwrap_or(b) };
            let h = handles(b, map.zoom).map(|p| map.screen(if turned { m.apply(p) } else { p }));
            let frame = Path::new(|p| {
                p.move_to(h[0]);
                [h[2], h[4], h[6]].iter().for_each(|&q| p.line_to(q));
                p.close();
                p.move_to(h[5]);
                p.line_to(h[8]);
            });
            f.stroke(&frame, blue);
            if self.tool == Tool::Select {
                for p in &h[..8] {
                    let at = Point::new(p.x - 4.0, p.y - 4.0);
                    f.fill_rectangle(at, Size::new(8.0, 8.0), Color::WHITE);
                    f.stroke_rectangle(at, Size::new(8.0, 8.0), blue);
                }
                f.fill(&Path::circle(h[8], 5.0), Color::WHITE);
                f.stroke(&Path::circle(h[8], 5.0), blue);
            }
        }
        let open = |points: &[Pt]| {
            Path::new(|p| {
                for (i, &q) in points.iter().enumerate() {
                    if i == 0 { p.move_to(map.screen(q)) } else { p.line_to(map.screen(q)) }
                }
            })
        };
        match self.act {
            Act::Band { from, to } => {
                let (a, b) = (map.screen(*from), map.screen(*to));
                let area = Size::new((b.x - a.x).abs(), (b.y - a.y).abs());
                let at = Point::new(a.x.min(b.x), a.y.min(b.y));
                f.fill_rectangle(at, area, Color { a: 0.08, ..BLUE });
                f.stroke_rectangle(at, area, blue);
            }
            Act::Draw { from, to } => {
                let e = crate::editor::shape(self.tool, *from, *to, self.even, 0);
                for l in e.and_then(|e| e.shape(&Default::default()).ok()).iter().flatten() {
                    f.stroke(&open(l), blue);
                }
            }
            Act::Points { done, next } if self.tool == Tool::Measure => {
                let (a, b) = (done[0], *done.get(1).unwrap_or(next));
                f.stroke(&open(&[a, b]), Stroke { width: 1.5, ..blue });
                [a, b].iter().for_each(|&p| f.fill(&Path::circle(map.screen(p), 3.5), BLUE));
                let (words, at) = (measured(a, b), map.screen(b));
                let wide = words.chars().count() as f32 * 6.6 + 14.0;
                let at = Point::new((at.x + 12.0).min(f.size().width - wide).max(RULER), (at.y - 30.0).max(RULER + 4.0));
                f.fill_rectangle(at, Size::new(wide, 22.0), INK);
                f.fill_text(Text { size: 12.0.into(), ..small_text(words, Point::new(at.x + 7.0, at.y + 11.0), Color::WHITE) });
            }
            Act::Points { done, next } if self.tool == Tool::Arc && done.len() == 2 => {
                let e = crate::editor::arc([done[0], done[1], *next], 0);
                for l in e.and_then(|e| e.shape(&Default::default()).ok()).iter().flatten() {
                    f.stroke(&open(l), blue);
                }
                done.iter().for_each(|&p| f.fill(&Path::circle(map.screen(p), 3.0), BLUE));
            }
            Act::Points { done, next } => {
                let all: Poly = done.iter().chain([next]).copied().collect();
                f.stroke(&open(&all), blue);
                done.iter().for_each(|&p| f.fill(&Path::circle(map.screen(p), 3.0), BLUE));
            }
            Act::Base { base, to, .. } => {
                let dashed = Stroke { line_dash: canvas::LineDash { segments: &[5.0, 4.0], offset: 0 }, ..blue };
                f.stroke(&open(&[*base, *to]), dashed);
                f.fill(&Path::circle(map.screen(*base), 3.5), BLUE);
            }
            _ => {}
        }
        let size = f.size();
        let green = Stroke { line_dash: canvas::LineDash { segments: &[6.0, 4.0], offset: 0 }, ..Stroke::default().with_color(GREEN) };
        for &(upright, v) in self.guides {
            let p = map.screen([v, v]);
            let (a, b) = if upright { (Point::new(p.x, RULER), Point::new(p.x, size.height)) } else { (Point::new(RULER, p.y), Point::new(size.width, p.y)) };
            f.stroke(&Path::line(a, b), green);
        }
        if let Some(b) = self.light {
            let (a, z) = (map.screen([b.x0, b.y1]), map.screen([b.x1, b.y0]));
            let red = Stroke { line_dash: canvas::LineDash { segments: &[7.0, 4.0], offset: 0 }, ..Stroke::default().with_color(RED).with_width(1.6) };
            f.stroke_rectangle(a, Size::new(z.x - a.x, z.y - a.y), red);
        }
        if let Some(b) = self.marking {
            let (a, z) = (map.screen([b.x0, b.y1]), map.screen([b.x1, b.y0]));
            let (a, area) = (Point::new(a.x - 4.0, a.y - 4.0), Size::new(z.x - a.x + 8.0, z.y - a.y + 8.0));
            f.fill_rectangle(a, area, Color { a: 0.14, ..AMBER });
            f.stroke_rectangle(a, area, Stroke::default().with_color(AMBER).with_width(2.5));
        }
        if let (Some((names, typed)), Some(at)) = (self.typed, self.pointer) {
            let at = map.screen(at);
            let mut x = (at.x + 16.0).min(size.width - 230.0).max(RULER + 2.0);
            let y = (at.y + 18.0).min(size.height - 30.0);
            for (i, name) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                let words = format!("{name}  {}", typed.texts[i]);
                let wide = (words.chars().count() as f32 * 6.4 + 16.0).max(74.0);
                let on = typed.active == i;
                f.fill_rectangle(Point::new(x, y), Size::new(wide, 22.0), if on { Color::WHITE } else { CANVAS });
                f.stroke_rectangle(Point::new(x, y), Size::new(wide, 22.0), Stroke::default().with_color(if on { BLUE } else { MUTED }).with_width(if on { 1.6 } else { 1.0 }));
                f.fill_text(Text { size: 12.0.into(), ..small_text(words, Point::new(x + 7.0, y + 11.0), INK) });
                x += wide + 5.0;
            }
        }
        if let Some((p, kind)) = self.snap {
            let c = map.screen(p);
            let mark = Stroke::default().with_color(GREEN).with_width(2.0);
            match kind {
                Snap::End => f.stroke_rectangle(Point::new(c.x - 5.0, c.y - 5.0), Size::new(10.0, 10.0), mark),
                Snap::Center => f.stroke(&Path::circle(c, 6.0), mark),
                Snap::Middle => f.stroke(&Path::new(|p| {
                    p.move_to(Point::new(c.x, c.y - 6.0));
                    p.line_to(Point::new(c.x + 6.0, c.y + 5.0));
                    p.line_to(Point::new(c.x - 6.0, c.y + 5.0));
                    p.close();
                }), mark),
            }
        }
    }
}

fn small_text(content: String, position: Point, color: Color) -> Text {
    Text { content, position, color, size: 10.0.into(), font: Font::with_name("Inter"), align_y: iced::alignment::Vertical::Center, ..Text::default() }
}

/// Length and direction from `a` to `b`, in words.
pub fn measured(a: Pt, b: Pt) -> String {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    format!("{:.2} mm   X {dx:.2}   Y {dy:.2}   {:.1}°", dx.hypot(dy), dy.atan2(dx).to_degrees())
}

/// Distance between grid lines in mm: 1, 2 or 5 times a power of ten, some 10 pixels apart.
fn grid_step(zoom: f64) -> f64 {
    let least = 9.0 / zoom;
    let ten = 10f64.powf(least.log10().floor());
    [1.0, 2.0, 5.0, 10.0].map(|k| k * ten).into_iter().find(|&s| s >= least).unwrap_or(ten * 10.0)
}

impl canvas::Program<Mouse> for Board<'_> {
    type State = Hand;

    fn update(&self, hand: &mut Hand, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Mouse>> {
        if self.part == Part::Back {
            return None;
        }
        let map = Map::new(self.view, bounds.size());
        // while a button is held the pointer may leave the area
        let screen = cursor.position().map(|p| Point::new(p.x - bounds.x, p.y - bounds.y))?;
        let over = cursor.is_over(bounds);
        let at = map.world(screen);
        let send = |m: Mouse| Some(Action::publish(m).and_capture());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if over && self.tool == Tool::Pan => {
                hand.pan = Some((screen, map.center));
                hand.moved = true;
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if hand.pan.is_some() && self.tool == Tool::Pan => {
                hand.pan = None;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if over => {
                let click = click::Click::new(screen, Button::Left, hand.click);
                let twice = click.kind() == click::Kind::Double;
                hand.click = Some(click);
                hand.down = true;
                // not captured, so that a box being typed in loses the keyboard
                Some(Action::publish(Mouse::Down { at, zoom: map.zoom, twice, spot: screen }))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if hand.down => {
                hand.down = false;
                send(Mouse::Up)
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Middle | Button::Right)) if over => {
                hand.pan = Some((screen, map.center));
                hand.moved = false;
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(b @ (Button::Middle | Button::Right))) => {
                let was = hand.pan.take();
                if was.is_some() && !hand.moved && *b == Button::Right { send(Mouse::Finish) } else { None }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((from, center)) = hand.pan {
                    hand.moved |= from.distance(screen) > 3.0;
                    let (dx, dy) = (f64::from(screen.x - from.x), f64::from(screen.y - from.y));
                    let center = [center[0] - dx / map.zoom, center[1] + dy / map.zoom];
                    return send(Mouse::View(View::Free { center, zoom: map.zoom }));
                }
                (over || hand.down).then(|| Action::publish(Mouse::To { at, zoom: map.zoom, spot: screen }))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if over => {
                let y = match delta {
                    ScrollDelta::Lines { y, .. } => f64::from(*y),
                    ScrollDelta::Pixels { y, .. } => f64::from(*y) / 60.0,
                };
                let zoom = (map.zoom * 1.18f64.powf(y)).clamp(0.2, 2000.0);
                // the point under the pointer stays where it is
                let k = map.zoom / zoom;
                let center = [at[0] - (at[0] - map.center[0]) * k, at[1] - (at[1] - map.center[1]) * k];
                send(Mouse::View(View::Free { center, zoom }))
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(_)) => None,
            _ => None,
        }
    }

    fn draw(&self, _: &Hand, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let map = Map::new(self.view, bounds.size());
        let by = self.act.matrix();
        let objects = || self.editor.doc.entities.iter().zip(&self.editor.drawn).filter(|(e, _)| e.visible);
        let on = |e: &laserdesk_core::entity::Entity| e.mark_enabled && self.editor.doc.pens.get(e.pen).is_none_or(|p| p.enabled);
        let grid = || self.caches.grid.draw(renderer, bounds.size(), |f| self.draw_grid(f, &map));
        if self.part == Part::Back {
            let mut behind = Frame::new(renderer, bounds.size());
            if let Some(picture) = self.camera {
                let (a, b) = (map.screen([-self.field / 2.0, self.field / 2.0]), map.screen([self.field / 2.0, -self.field / 2.0]));
                behind.draw_image(Rectangle::new(a, Size::new(b.x - a.x, b.y - a.y)), canvas::Image::new(picture.clone()));
            }
            return vec![grid(), behind.into_geometry()];
        }
        let still = self.caches.still.draw(renderer, bounds.size(), |f| {
            for (e, d) in objects().filter(|(e, _)| by.is_none() || !self.editor.is_selected(e)) {
                self.draw_object(f, &map, d, on(e), None);
            }
        });
        let mut moving = Frame::new(renderer, bounds.size());
        if by.is_some() {
            for (e, d) in objects().filter(|(e, _)| self.editor.is_selected(e)) {
                self.draw_object(&mut moving, &map, d, on(e), by.filter(|_| !e.locked));
            }
        }
        self.draw_overlay(&mut moving, &map);
        let mut rulers = Frame::new(renderer, bounds.size());
        self.draw_rulers(&mut rulers, &map);
        if self.part == Part::Front {
            return vec![still, moving.into_geometry(), rulers.into_geometry()];
        }
        vec![grid(), still, moving.into_geometry(), rulers.into_geometry()]
    }

    fn mouse_interaction(&self, hand: &Hand, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let Some(p) = cursor.position_in(bounds) else { return mouse::Interaction::default() };
        if hand.pan.is_some() {
            return mouse::Interaction::Grabbing;
        }
        if self.tool == Tool::Pan {
            return mouse::Interaction::Grab;
        }
        if self.tool != Tool::Select {
            return mouse::Interaction::Crosshair;
        }
        let map = Map::new(self.view, bounds.size());
        let near = self.editor.selection_bounds().and_then(|b| handles(b, map.zoom).iter().position(|&h| map.screen(h).distance(p) < 9.0));
        match near {
            Some(8) => mouse::Interaction::Grab,
            Some(0 | 4) => mouse::Interaction::ResizingDiagonallyUp,
            Some(2 | 6) => mouse::Interaction::ResizingDiagonallyDown,
            Some(1 | 5) => mouse::Interaction::ResizingVertically,
            Some(_) => mouse::Interaction::ResizingHorizontally,
            None => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_back() {
        let m = Map::new(View::Free { center: [3.0, -4.0], zoom: 7.5 }, Size::new(800.0, 600.0));
        let p = m.world(m.screen([12.0, 34.0]));
        assert!((p[0] - 12.0).abs() < 1e-3 && (p[1] - 34.0).abs() < 1e-3);
    }

    #[test]
    fn opposite_side_stays_when_stretching() {
        let b = Bounds { x0: 0.0, y0: 0.0, x1: 10.0, y1: 20.0 };
        let m = stretch(4, b, [20.0, 0.0], false);
        assert_eq!((m.apply([0.0, 0.0]), m.apply([10.0, 20.0])), ([0.0, 0.0], [20.0, 40.0]));
        let m = stretch(3, b, [5.0, 99.0], false);
        assert_eq!(m.apply([10.0, 20.0]), [5.0, 20.0]);
    }
}
