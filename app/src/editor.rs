//! The open project and everything that changes it. No window code, so it can be tested alone.

use laserdesk_core::cad::{self, Snap};
use laserdesk_core::document::Document;
use laserdesk_core::entity::{BarcodeParams, Context, EllipseParams, Entity, Kind, Lines, PathParams, PointParams, PolygonParams, RectParams, SpiralParams};
use laserdesk_core::geometry::{self as g, Bounds, Matrix, Poly, Pt};
use laserdesk_core::text::TextParams;
use laserdesk_core::{Error, Result};
use std::collections::BTreeSet;
use std::sync::Arc;

const UNDO_STEPS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Line,
    Arc,
    Measure,
    Rect,
    Ellipse,
    Polygon,
    Star,
    Spiral,
    Point,
    Text,
    Code,
    Circle,
    /// Text on a circle.
    ArcText,
    Pan,
    // these work on the selection
    MoveBy,
    CopyBy,
    RotateBy,
    /// Parallel line on the side that is clicked.
    OffsetSide,
}

/// A picture as it lies on the field, one pixel per cell of its bounds.
#[derive(Debug)]
pub struct Picture {
    pub bounds: Bounds,
    pub size: [u32; 2],
    /// 0 = no mark, 255 = full
    pub dark: Vec<u8>,
}

/// An object, worked out and ready to be drawn.
#[derive(Debug)]
pub struct Drawn {
    source: Entity,
    count: i64,
    pub lines: Vec<(usize, Vec<Poly>)>,
    /// For filled objects: the outline alone, for the view without fill lines.
    pub outline: Option<(usize, Vec<Poly>)>,
    pub pictures: Vec<(usize, Picture)>,
    pub bounds: Option<Bounds>,
    /// Where the pointer and other objects snap to.
    pub snaps: Vec<(Pt, Snap)>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Editor {
    pub doc: Document,
    pub selected: BTreeSet<String>,
    pub changed: bool,
    /// Another number for every state of the project.
    pub revision: u64,
    /// Pen for new objects.
    pub pen: usize,
    /// In the order of `doc.entities`.
    pub drawn: Vec<Arc<Drawn>>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    last_edit: String,
    clipboard: Vec<Entity>,
}

impl Editor {
    pub fn open(&mut self, doc: Document) {
        *self = Self { doc, clipboard: std::mem::take(&mut self.clipboard), revision: self.revision, ..Self::default() };
        self.refresh();
    }

    /// Change the project. Edits in a row with the same `key` (typing in one box) are one undo step;
    /// an empty key always starts a new one.
    pub fn edit(&mut self, key: &str, change: impl FnOnce(&mut Document)) {
        let before = self.doc.clone();
        change(&mut self.doc);
        if self.doc == before {
            return;
        }
        if key.is_empty() || key != self.last_edit {
            self.undo.push(before);
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
        }
        self.last_edit = key.into();
        self.redo.clear();
        self.changed = true;
        self.refresh();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            let now = self.restore(d);
            self.redo.push(now);
        }
    }

    pub fn redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            let now = self.restore(d);
            self.undo.push(now);
        }
    }

    /// The number of marks and the file stay as they are: undo must never bring back a used serial number.
    fn restore(&mut self, mut d: Document) -> Document {
        d.mark_count = self.doc.mark_count;
        d.path.clone_from(&self.doc.path);
        let now = std::mem::replace(&mut self.doc, d);
        self.last_edit.clear();
        self.changed = true;
        self.refresh();
        now
    }

    /// A mark was finished, or the user set another number.
    pub fn set_count(&mut self, count: i64) {
        if self.doc.mark_count != count {
            self.doc.mark_count = count;
            self.changed = true;
            self.refresh();
        }
    }

    /// Work out what changed since the last time.
    fn refresh(&mut self) {
        self.revision += 1;
        let ctx = self.doc.context();
        let old = std::mem::take(&mut self.drawn);
        for (i, e) in self.doc.entities.iter().enumerate() {
            let known = old.get(i).filter(|d| d.source.id == e.id).or_else(|| old.iter().find(|d| d.source.id == e.id));
            let same = known.filter(|d| (d.count == self.doc.mark_count || !e.uses_mark_count()) && d.source == *e);
            self.drawn.push(same.cloned().unwrap_or_else(|| {
                let mut d = Drawn { source: e.clone(), count: self.doc.mark_count, lines: vec![], outline: None, pictures: vec![], bounds: None, snaps: vec![], error: None };
                let made = e.bounds(&ctx).and_then(|b| {
                    d.bounds = b;
                    // letters and codes have too many corners: only the box around them
                    let shape = match (&e.kind, b) {
                        (Kind::Text(_) | Kind::Barcode(_) | Kind::Image(_), Some(b)) => vec![b.corners().into_iter().chain([b.corners()[0]]).collect()],
                        (Kind::Point(_), _) => vec![],
                        _ => e.shape(&ctx)?,
                    };
                    d.snaps = cad::snap_points(&shape, b.map(|b| b.center()));
                    pictures(e, Matrix::default(), &mut d.pictures)?;
                    if filled(e) {
                        d.outline = Some((e.pen, e.shape(&ctx)?));
                    }
                    if !matches!(e.kind, Kind::Image(_)) {
                        for (pen, lines) in e.toolpaths(&ctx, 0)? {
                            if let Lines::Polys(p) = lines {
                                d.lines.push((pen, p));
                            }
                        }
                    }
                    Ok(())
                });
                d.error = made.err().map(|e| e.to_string());
                Arc::new(d)
            }));
        }
        let ids: BTreeSet<_> = self.doc.entities.iter().map(|e| e.id.clone()).collect();
        self.selected.retain(|id| ids.contains(id));
    }

    // ------------------------------------------------------------ selection

    pub fn is_selected(&self, e: &Entity) -> bool {
        self.selected.contains(&e.id)
    }

    pub fn select_only(&mut self, ids: impl IntoIterator<Item = String>) {
        self.selected = ids.into_iter().collect();
        self.last_edit.clear();
        if let Some(e) = self.single() {
            self.pen = e.pen;
        }
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.selected.remove(id) {
            self.selected.insert(id.into());
        }
        self.last_edit.clear();
    }

    pub fn single(&self) -> Option<&Entity> {
        let id = self.selected.first().filter(|_| self.selected.len() == 1)?;
        self.doc.find(id)
    }

    pub fn selection_bounds(&self) -> Option<Bounds> {
        self.drawn.iter().filter(|d| self.selected.contains(&d.source.id)).map(|d| d.bounds).fold(None, Bounds::union)
    }

    /// The object under the pointer: a line close by first, else the smallest one around it.
    pub fn hit(&self, p: Pt, near: f64) -> Option<&Entity> {
        let inside = self.doc.entities.iter().zip(&self.drawn).filter(|(e, d)| e.visible && !e.locked && d.bounds.is_some_and(|b| b.contains(p, near)));
        let mut best: Option<(bool, f64, &Entity)> = None;
        for (e, d) in inside {
            let b = d.bounds?;
            let far = !d.lines.iter().flat_map(|(_, l)| l).any(|l| g::distance_to_poly(p, l) <= near);
            let area = (b.width() + near) * (b.height() + near);
            if far && !b.contains(p, 0.0) {
                continue;
            }
            if best.is_none_or(|(f, a, _)| (far, area) <= (f, a)) {
                best = Some((far, area, e));
            }
        }
        best.map(|b| b.2)
    }

    pub fn inside(&self, area: Bounds) -> BTreeSet<String> {
        self.doc.entities.iter().zip(&self.drawn)
            .filter(|(e, d)| e.visible && !e.locked && d.bounds.is_some_and(|b| b.corners().iter().all(|&c| area.contains(c, 0.0))))
            .map(|(e, _)| e.id.clone())
            .collect()
    }

    /// The snap point closest to `p`, of all objects or only of those that are (not) selected.
    pub fn snap(&self, p: Pt, near: f64, selected: Option<bool>) -> Option<(Pt, Snap)> {
        let points = self.doc.entities.iter().zip(&self.drawn)
            .filter(|(e, d)| e.visible && selected.is_none_or(|on| self.is_selected(e) == on) && d.bounds.is_some_and(|b| b.contains(p, near)))
            .flat_map(|(_, d)| &d.snaps);
        cad::nearest(points, p, near)
    }

    // ------------------------------------------------------------ CAD tools

    /// Replace selected objects by `new`, which keeps their ids. Returns how many could not be changed.
    fn replace(&mut self, new: impl Fn(&Entity, &Context) -> Result<Option<Entity>>) -> Result<usize> {
        let ctx = self.doc.context();
        let (mut changed, mut left) = (vec![], 0);
        for e in self.doc.entities.iter().filter(|e| self.is_selected(e) && !e.locked) {
            match new(e, &ctx)? {
                Some(n) => changed.push(n),
                None => left += 1,
            }
        }
        self.edit("", |d| for n in changed {
            if let Some(e) = d.find_mut(&n.id) { *e = n }
        });
        Ok(left)
    }

    pub fn round_corners(&mut self, radius: f64) -> Result<usize> {
        self.replace(|e, c| cad::round_corners(e, radius, c))
    }

    pub fn make_lines(&mut self) -> Result<usize> {
        self.replace(cad::to_lines)
    }

    /// Parallel copies of the selection.
    pub fn offset(&mut self, distance: f64) -> Result<()> {
        let ctx = self.doc.context();
        let new = self.doc.entities.iter().filter(|e| self.is_selected(e)).map(|e| cad::offset(e, distance, &ctx)).collect::<Result<Vec<_>>>()?;
        self.add(new);
        Ok(())
    }

    pub fn array(&mut self, columns: u32, rows: u32, dx: f64, dy: f64, count_on: bool) -> Result<()> {
        let source: Vec<_> = self.doc.entities.iter().filter(|e| self.is_selected(e)).cloned().collect();
        let n = u64::from(columns) * u64::from(rows) * source.len() as u64;
        if n > 5000 {
            return Err(Error(format!("That would be {n} objects. 5000 is the most")));
        }
        let new = cad::array(&source, columns, rows, dx, dy, count_on);
        if !new.is_empty() {
            self.add(new);
            self.selected.extend(source.into_iter().map(|e| e.id));
        }
        Ok(())
    }

    /// Put each selected object in the middle of the next place.
    pub fn move_to(&mut self, places: &[Pt]) -> Result<()> {
        let moves: Vec<_> = self.doc.entities.iter().zip(&self.drawn).filter(|(e, _)| self.is_selected(e) && !e.locked)
            .filter_map(|(e, d)| Some((e.id.clone(), d.bounds?.center()))).collect();
        if moves.len() > places.len() {
            return Err(Error(format!("{} objects are selected, but the jig has only {} slots", moves.len(), places.len())));
        }
        self.edit("", |d| for ((id, c), to) in moves.iter().zip(places) {
            if let Some(e) = d.find_mut(id) { e.apply_transform(Matrix::translate(to[0] - c[0], to[1] - c[1])) }
        });
        Ok(())
    }

    // ------------------------------------------------------------ changes

    /// Change every selected object.
    pub fn each(&mut self, key: &str, mut change: impl FnMut(&mut Entity)) {
        let sel = self.selected.clone();
        self.edit(key, |d| d.entities.iter_mut().filter(|e| sel.contains(&e.id)).for_each(&mut change));
    }

    pub fn transform(&mut self, key: &str, m: Matrix) {
        self.each(key, |e| if !e.locked { e.apply_transform(m) });
    }

    /// Turn, mirror or stretch around the middle of the selection.
    pub fn transform_centered(&mut self, m: Matrix) {
        if let Some(b) = self.selection_bounds() {
            let [x, y] = b.center();
            self.transform("", m.about(x, y));
        }
    }

    pub fn add(&mut self, new: Vec<Entity>) {
        let ids: Vec<_> = new.iter().map(|e| e.id.clone()).collect();
        self.edit("", |d| d.entities.extend(new));
        self.select_only(ids);
    }

    /// Copies of the selection, moved by `m`. The copies are selected.
    pub fn copy_moved(&mut self, m: Matrix) {
        let new: Vec<_> = self.doc.entities.iter().filter(|e| self.is_selected(e)).map(|e| {
            let mut e = e.duplicate();
            e.apply_transform(m);
            e
        }).collect();
        if !new.is_empty() {
            self.add(new);
        }
    }

    pub fn delete(&mut self) {
        let sel = std::mem::take(&mut self.selected);
        self.edit("", |d| d.entities.retain(|e| !sel.contains(&e.id)));
    }

    pub fn copy(&mut self) {
        let sel: Vec<_> = self.doc.entities.iter().filter(|e| self.is_selected(e)).cloned().collect();
        if !sel.is_empty() {
            self.clipboard = sel;
        }
    }

    /// Pasted objects land beside the originals, and the next paste beside those.
    pub fn paste(&mut self) {
        let new: Vec<_> = self.clipboard.iter().map(|e| {
            let mut e = e.duplicate();
            e.apply_transform(Matrix::translate(3.0, -3.0));
            e
        }).collect();
        if !new.is_empty() {
            self.clipboard.clone_from(&new);
            self.add(new);
        }
    }

    pub fn group(&mut self) {
        let sel = self.selected.clone();
        if sel.len() > 1 {
            let mut id = None;
            self.edit("", |d| id = d.group(&sel));
            self.select_only(id);
        }
    }

    pub fn ungroup(&mut self) {
        let sel = self.selected.clone();
        let mut ids = vec![];
        self.edit("", |d| {
            for id in &sel {
                let inside = d.ungroup(id);
                if inside.is_empty() { ids.push(id.clone()) } else { ids.extend(inside) }
            }
        });
        self.select_only(ids);
    }

    /// Mark the selected objects one place earlier or later.
    pub fn reorder(&mut self, later: bool) {
        let sel = self.selected.clone();
        self.edit("", |d| {
            let v = &mut d.entities;
            let n = v.len();
            for i in 1..n {
                let (a, b) = if later { (n - 1 - i, n - i) } else { (i, i - 1) };
                if sel.contains(&v[a].id) && !sel.contains(&v[b].id) {
                    v.swap(a, b);
                }
            }
        });
    }
}

/// All pictures in an object, also inside groups.
/// Does the object, or one inside it, have fill lines?
fn filled(e: &Entity) -> bool {
    e.hatch.enabled && e.can_hatch() || matches!(&e.kind, Kind::Group(g) if g.children.iter().any(filled))
}

fn pictures(e: &Entity, outer: Matrix, out: &mut Vec<(usize, Picture)>) -> laserdesk_core::Result<()> {
    let m = outer.then_inner(e.transform);
    match &e.kind {
        Kind::Group(grp) => grp.children.iter().try_for_each(|c| pictures(c, m, out)),
        Kind::Image(p) => {
            let src = p.preview(700)?;
            let (sw, sh) = (f64::from(src.width()), f64::from(src.height()));
            let k = p.width_mm / sw;
            let frame = g::rect(0.0, 0.0, p.width_mm, sh * k, 0.0, g::TOLERANCE);
            let (Some(b), det) = (Bounds::of(&m.apply_shape(&[frame])[0]), m.determinant()) else { return Ok(()) };
            if det.abs() < 1e-9 {
                return Ok(());
            }
            let cell = (b.width().max(b.height()) / 700.0).max(1e-6);
            let size = [b.width(), b.height()].map(|v| (v / cell).ceil().max(1.0) as u32);
            let mut dark = Vec::with_capacity((size[0] * size[1]) as usize);
            for y in 0..size[1] {
                for x in 0..size[0] {
                    let (px, py) = (b.x0 + (f64::from(x) + 0.5) * cell - m.e, b.y1 - (f64::from(y) + 0.5) * cell - m.f);
                    let (u, v) = ((m.d * px - m.c * py) / det / k, sh - (m.a * py - m.b * px) / det / k);
                    let hit = u >= 0.0 && v >= 0.0 && u < sw && v < sh;
                    dark.push(if hit { 255 - src.get_pixel(u as u32, v as u32).0[0] } else { 0 });
                }
            }
            out.push((e.pen, Picture { bounds: b, size, dark }));
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The object drawn by dragging from `a` to `b`. `even` keeps width and height the same.
pub fn shape(tool: Tool, a: Pt, b: Pt, even: bool, pen: usize) -> Option<Entity> {
    let (mut w, mut h) = (b[0] - a[0], b[1] - a[1]);
    if even {
        let s = w.abs().max(h.abs());
        (w, h) = (s.copysign(w), s.copysign(h));
    }
    let (x, y) = (a[0] + w.min(0.0), a[1] + h.min(0.0));
    let r = g::dist(a, b);
    let big = w.abs() > 0.05 && h.abs() > 0.05;
    let (kind, name) = match tool {
        Tool::Rect if big => (Kind::Rect(RectParams { x, y, w: w.abs(), h: h.abs(), corner_radius: 0.0 }), "Rectangle"),
        Tool::Circle if r > 0.05 => (Kind::Ellipse(EllipseParams { cx: a[0], cy: a[1], rx: r, ry: r, ..Default::default() }), "Circle"),
        Tool::Ellipse if big => (Kind::Ellipse(EllipseParams { cx: a[0] + w / 2.0, cy: a[1] + h / 2.0, rx: w.abs() / 2.0, ry: h.abs() / 2.0, ..Default::default() }), "Ellipse"),
        Tool::Polygon if r > 0.05 => (Kind::Polygon(PolygonParams { cx: a[0], cy: a[1], radius: r, sides: 6, star_ratio: 0.0 }), "Polygon"),
        Tool::Star if r > 0.05 => (Kind::Polygon(PolygonParams { cx: a[0], cy: a[1], radius: r, sides: 5, star_ratio: 0.45 }), "Star"),
        Tool::Spiral if r > 0.05 => (Kind::Spiral(SpiralParams { cx: a[0], cy: a[1], r_outer: r, r_inner: 0.0, pitch: (r / 8.0).max(0.02) }), "Spiral"),
        _ => return None,
    };
    Some(Entity::new(kind, name, pen))
}

pub fn path(points: Poly, pen: usize) -> Option<Entity> {
    (points.len() > 1).then(|| Entity::new(Kind::Path(PathParams { polylines: Arc::new(vec![points]) }), "Line", pen))
}

pub fn arc([a, b, c]: [Pt; 3], pen: usize) -> Option<Entity> {
    Some(Entity::new(Kind::Ellipse(cad::arc_through(a, b, c)?), "Arc", pen))
}

/// Objects that are placed with one click.
pub fn placed(tool: Tool, at: Pt, pen: usize, font: &str) -> Option<Entity> {
    let (kind, name) = match tool {
        Tool::Point => (Kind::Point(PointParams { points: vec![[0.0, 0.0]] }), "Dot"),
        Tool::Text => (Kind::Text(TextParams { font: font.into(), ..Default::default() }), "Text"),
        Tool::ArcText => (Kind::Text(TextParams { font: font.into(), text: "TEXT ON A CIRCLE".into(), height: 3.0, align: laserdesk_core::text::Align::Center, arc_radius: 15.0, ..Default::default() }), "Text"),
        Tool::Code => (Kind::Barcode(BarcodeParams { font: font.into(), ..Default::default() }), "Barcode"),
        _ => return None,
    };
    let mut e = Entity::new(kind, name, pen);
    e.apply_transform(Matrix::translate(at[0], at[1]));
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(n: usize) -> Editor {
        let mut e = Editor::default();
        for i in 0..n {
            e.add(vec![shape(Tool::Rect, [i as f64 * 20.0, 0.0], [i as f64 * 20.0 + 10.0, 10.0], false, 0).unwrap()]);
        }
        e
    }

    #[test]
    fn undo_keeps_the_mark_count() {
        let mut e = with(2);
        e.set_count(5);
        e.undo();
        assert_eq!((e.doc.entities.len(), e.doc.mark_count), (1, 5));
        e.redo();
        assert_eq!((e.doc.entities.len(), e.doc.mark_count), (2, 5));
    }

    #[test]
    fn typing_is_one_undo_step() {
        let mut e = with(1);
        for x in 1..5 {
            e.transform("x", Matrix::translate(f64::from(x), 0.0));
        }
        e.undo();
        assert_eq!(e.selection_bounds().map(|b| b.x0), None.or(e.drawn[0].bounds.map(|b| b.x0)).filter(|_| !e.selected.is_empty()));
        assert_eq!(e.drawn[0].bounds.unwrap().x0, 0.0);
    }

    #[test]
    fn order_group_and_paste() {
        let mut e = with(3);
        let ids: Vec<_> = e.doc.entities.iter().map(|x| x.id.clone()).collect();
        e.reorder(false);
        e.reorder(false);
        e.reorder(false);
        assert_eq!(e.doc.entities[0].id, ids[2]);
        e.selected = ids[..2].iter().cloned().collect();
        e.group();
        assert_eq!(e.doc.entities.len(), 2);
        e.copy();
        e.paste();
        assert_eq!(e.doc.entities.len(), 3);
        e.ungroup();
        assert_eq!((e.doc.entities.len(), e.selected.len()), (4, 2));
    }

    #[test]
    fn the_line_under_the_pointer_wins() {
        let mut e = Editor::default();
        let r = |s: f64| shape(Tool::Rect, [-s, -s], [s, s], false, 0).unwrap();
        e.add(vec![r(20.0), r(5.0)]);
        assert_eq!(e.hit([0.0, 0.0], 0.5).unwrap().id, e.doc.entities[1].id);
        assert_eq!(e.hit([20.1, 0.0], 0.5).unwrap().id, e.doc.entities[0].id);
        assert!(e.hit([30.0, 0.0], 0.5).is_none());
    }

    #[test]
    fn cad_tools_are_one_undo_step_each() {
        let mut e = with(1);
        e.offset(2.0).unwrap();
        assert_eq!((e.doc.entities.len(), e.selection_bounds().unwrap().width()), (2, 14.0));
        e.undo();
        e.select_only([e.doc.entities[0].id.clone()]);
        e.array(3, 2, 15.0, 12.0, false).unwrap();
        assert_eq!((e.doc.entities.len(), e.selected.len()), (6, 6));
        assert_eq!(e.selection_bounds().unwrap().height(), 22.0);
        assert!(e.array(100, 100, 1.0, 1.0, false).is_err());
        let slots: Vec<Pt> = (0..6).map(|i| [f64::from(i), 0.0]).collect();
        e.move_to(&slots).unwrap();
        assert_eq!(e.drawn[5].bounds.unwrap().center(), [5.0, 0.0]);
        e.undo();
        e.undo();
        assert_eq!(e.doc.entities.len(), 1);
        e.select_only([e.doc.entities[0].id.clone()]);
        assert_eq!(e.round_corners(2.0).unwrap(), 0);
        assert_eq!(e.make_lines().unwrap(), 0);
        assert!(matches!(e.doc.entities[0].kind, Kind::Path(_)));
        assert_eq!(e.selected.len(), 1);
    }

    #[test]
    fn snapping_leaves_out_what_is_being_moved() {
        let mut e = with(2); // the second one is selected
        assert_eq!(e.snap([20.2, 0.1], 0.5, None), Some(([20.0, 0.0], Snap::End)));
        assert_eq!(e.snap([20.2, 0.1], 0.5, Some(false)), None);
        e.select_only([]);
        assert_eq!(e.snap([25.0, 5.2], 0.5, Some(false)), Some(([25.0, 5.0], Snap::Center)));
    }
}
