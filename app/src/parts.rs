//! Large designs in parts: a design that is bigger than the field is marked part by part.
//!
//! The operator moves the workpiece between the parts. LaserDesk says how far and which way, shows
//! each part with the red light before it is marked, and counts the piece once, with its last part.
use crate::fields::Num;
use crate::theme::*;
use crate::tr::tr;
use crate::view::{BOLD, El, label};
use crate::{App, Do, Message, Modal};
use iced::mouse;
use iced::widget::canvas::{self, Frame as Paper, Geometry, Path, Stroke, Text};
use iced::widget::{Canvas, button, column, container, row, space, text};
use iced::{Alignment, Color, Length, Point, Rectangle, Renderer, Size, Task, Theme};
use laserdesk_core::entity::Lines;
use laserdesk_core::geometry::{self as g, Bounds, Poly};
use laserdesk_core::laser::compiler::Job;
use laserdesk_core::laser::runner::{MarkOptions, State};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Open,
    /// Choose this part of the list.
    Go(usize),
    Light,
    Mark,
    /// Start again with the first part.
    Again,
}

#[derive(Debug, Default)]
pub struct Parts {
    /// Largest size of a part, mm. Zero: as large as the lens can mark.
    pub width: f64,
    pub height: f64,
    pub list: Vec<Bounds>,
    pub done: Vec<bool>,
    pub at: usize,
    /// The part the workpiece lies ready for: the last one that was marked.
    pub placed: Option<usize>,
    pub whole: Option<Bounds>,
    /// The design, drawn small.
    pub sketch: Vec<Poly>,
    pub problem: String,
}

fn middle(w: &Bounds) -> [f64; 2] {
    [(w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0]
}

impl Parts {
    /// How the workpiece has to move before this part, in words.
    pub fn way(&self) -> String {
        let Some(now) = self.list.get(self.at) else { return String::new() };
        let Some(before) = self.placed.and_then(|i| self.list.get(i)) else {
            return tr("Lay the workpiece so that the blue part of the drawing is under the lens. Check it with the red light.").into();
        };
        let (a, b) = (middle(before), middle(now));
        // the part lies further right in the design: the workpiece goes to the left
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let mut steps = Vec::new();
        if dx.abs() > 1e-6 {
            steps.push(format!("{} mm {}", crate::fields::show(dx.abs()), tr(if dx > 0.0 { "to the left" } else { "to the right" })));
        }
        if dy.abs() > 1e-6 {
            steps.push(format!("{} mm {}", crate::fields::show(dy.abs()), tr(if dy > 0.0 { "towards you (down on the screen)" } else { "away from you (up on the screen)" })));
        }
        if steps.is_empty() {
            return tr("The workpiece lies right for this part. Do not move it.").into();
        }
        format!("{} {}. {}", tr("Move the workpiece"), steps.join(&format!(" {} ", tr("and"))), tr("Keep it straight: it must not turn."))
    }

    fn left(&self) -> usize {
        self.done.iter().filter(|d| !**d).count()
    }
}

impl App {
    /// Largest part the lens can mark.
    fn part_limit(&self) -> f64 {
        self.settings.markable()
    }

    pub fn part_size(&self) -> (f64, f64) {
        let most = self.part_limit();
        let fit = |v: f64| if v > 0.0 { v.min(most) } else { most };
        (fit(self.extra.parts.width), fit(self.extra.parts.height))
    }

    pub fn part_number(&self, n: Num) -> Option<f64> {
        match n {
            Num::PartWidth => Some(self.part_size().0),
            Num::PartHeight => Some(self.part_size().1),
            _ => None,
        }
    }

    pub fn set_part_number(&mut self, n: Num, v: f64) -> bool {
        match n {
            Num::PartWidth => self.extra.parts.width = v,
            Num::PartHeight => self.extra.parts.height = v,
            _ => return false,
        }
        self.plan_parts();
        true
    }

    /// Cut the design into parts. Marks already made are kept only while the parts stay the same.
    fn plan_parts(&mut self) {
        let (width, height) = self.part_size();
        let only = self.selected_only.then(|| self.editor.selected.clone());
        let job = Job::compile(&self.editor.doc, &self.settings, only.as_ref());
        let parts = &mut self.extra.parts;
        let (list, whole, sketch) = match job.and_then(|j| Ok((j.parts(width, height)?, j))) {
            Ok((list, job)) => {
                parts.problem.clear();
                let size = job.bounds().map_or(1.0, |b| b.width().max(b.height()));
                let mut sketch: Vec<Poly> = Vec::new();
                let mut points = 0;
                for b in job.blocks() {
                    if let Lines::Polys(p) = &b.lines {
                        for l in p {
                            let l = g::simplify(l, size / 300.0);
                            points += l.len();
                            sketch.push(l);
                        }
                    }
                    if points > 40_000 {
                        break;
                    }
                }
                (list, job.bounds(), sketch)
            }
            Err(e) => {
                parts.problem = e.to_string();
                (vec![], None, vec![])
            }
        };
        if list != parts.list {
            parts.done = vec![false; list.len()];
            parts.at = 0;
            parts.placed = None;
            parts.list = list;
        }
        parts.whole = whole;
        parts.sketch = sketch;
    }

    pub fn part(&mut self, m: Part) -> Task<Message> {
        // choosing a part is fine without a laser; marking is not
        let free = !self.state.is_busy() || self.state == State::Light;
        let can_fire = matches!(self.state, State::Idle | State::Light);
        match m {
            Part::Open => {
                if self.state.is_busy() {
                    return Task::none();
                }
                self.plan_parts();
                self.modal = Some(Modal::Parts);
            }
            Part::Go(i) => {
                if free && i < self.extra.parts.list.len() {
                    if self.state == State::Light {
                        self.laser.stop();
                    }
                    self.extra.parts.at = i;
                }
            }
            Part::Again => {
                if free {
                    if self.state == State::Light {
                        self.laser.stop();
                    }
                    let parts = &mut self.extra.parts;
                    parts.done.iter_mut().for_each(|d| *d = false);
                    parts.at = 0;
                    parts.placed = None;
                }
            }
            Part::Light => {
                if self.state == State::Light {
                    self.laser.stop();
                } else if self.state == State::Idle && !self.dialog {
                    let parts = &self.extra.parts;
                    let Some(window) = parts.list.get(parts.at).copied() else { return Task::none() };
                    let only = self.selected_only.then(|| self.editor.selected.clone());
                    let r = self.laser.light_part(&self.editor.doc, only, Some(window));
                    self.check(r);
                }
            }
            Part::Mark => {
                if can_fire && !self.dialog {
                    let parts = &mut self.extra.parts;
                    let Some(window) = parts.list.get(parts.at).copied() else { return Task::none() };
                    // the piece is finished, and counted, with the last part that is still open
                    let last = parts.done.iter().enumerate().all(|(i, done)| *done || i == parts.at);
                    let o = MarkOptions {
                        only: self.selected_only.then(|| self.editor.selected.clone()),
                        test: !last,
                        part: Some(window),
                        ..Default::default()
                    };
                    self.progress = 0.0;
                    let r = self.laser.mark(&self.editor.doc, o);
                    self.check(r);
                }
            }
        }
        Task::none()
    }

    /// The laser finished a part.
    pub fn part_marked(&mut self) {
        let parts = &mut self.extra.parts;
        if let Some(done) = parts.done.get_mut(parts.at) {
            *done = true;
        }
        parts.placed = Some(parts.at);
        let count = parts.list.len();
        match (1..=count).map(|step| (parts.at + step) % count).find(|i| !parts.done[*i]) {
            Some(next) => {
                let was = parts.at + 1;
                parts.at = next;
                let way = parts.way();
                self.say(false, format!("{} {was} {} {count} {} {way}", tr("Part"), tr("of"), tr("is marked.")));
            }
            None => self.say(false, tr("All parts are marked. The piece is finished.")),
        }
    }

    pub fn parts_box(&self) -> El<'_> {
        let parts = &self.extra.parts;
        let count = parts.list.len();
        let free = !self.state.is_busy() || self.state == State::Light;
        let ready = matches!(self.state, State::Idle | State::Light) && count > 0;
        let plain = |name: &'static str, m: Option<Message>| button(text(tr(name)).size(13).font(BOLD)).padding([8, 14]).style(outlined).on_press_maybe(m);
        let drawing = Canvas::new(Sketch { parts }).width(330).height(300);

        let mut side = vec![
            label("A design that is bigger than the field is marked part by part. You move the workpiece between the parts."),
            self.num("Part width", Num::PartWidth, "mm"),
            self.num("Part height", Num::PartHeight, "mm"),
        ];
        let small = |s: String, c: Color| -> El<'_> { text(s).size(12).color(c).into() };
        side.push(small(format!("{} {} mm.", tr("The lens can mark"), crate::fields::show(self.part_limit())), MUTED));
        if !parts.problem.is_empty() {
            side.push(small(parts.problem.clone(), RED));
        } else if count == 0 {
            side.push(small(tr("There is nothing to mark.").into(), RED));
        } else if count == 1 {
            side.push(small(tr("The design fits in one part. You can mark it the usual way.").into(), GREEN));
        } else {
            let finished = parts.left() == 0;
            let title = if finished { tr("All parts are marked").to_owned() } else { format!("{} {} {} {count}", tr("Part"), parts.at + 1, tr("of")) };
            side.push(text(title).size(16).font(BOLD).into());
            let words = if finished { tr("The piece is finished. Press \"Start again\" for the next piece.").to_owned() } else { parts.way() };
            side.push(text(words).size(13).into());
            if !finished && parts.placed.is_some() {
                side.push(small(tr("With the red light on, the red lines must end exactly where the marked lines end. If they do not, move the workpiece a little.").into(), MUTED));
            }
            if parts.done.get(parts.at) == Some(&true) && !finished {
                side.push(small(tr("This part is marked already.").into(), AMBER));
            }
        }
        if !self.state.is_connected() {
            side.push(small(tr("Connect the laser first.").into(), AMBER));
        }
        let light = self.state == State::Light;
        let light_button = button(text(tr(if light { "Red light off" } else { "Red light for this part" })).size(13).font(BOLD)).padding([8, 14]).style(move |t: &Theme, status| if light { filled(RED)(t, status) } else { outlined(t, status) }).on_press_maybe(ready.then_some(Message::Part(Part::Light)));
        let mark_button = button(text(tr("Mark this part")).size(13).font(BOLD)).padding([8, 14]).style(filled(BLUE)).on_press_maybe(ready.then_some(Message::Part(Part::Mark)));
        side.push(row![light_button, mark_button].spacing(8).into());
        if self.state.is_busy() && !light {
            side.push(small(format!("{} {:.0} %. {}", tr("Marking:"), self.progress * 100.0, tr("F4 stops at once.")), BLUE));
        }
        if matches!(self.state, State::Marking | State::Paused) {
            side.push(plain(if self.state == State::Paused { "Continue (F7)" } else { "Pause (F7)" }, Some(Message::Do(Do::Pause))).into());
        }
        let go = |i: Option<usize>| i.filter(|_| free).map(|i| Message::Part(Part::Go(i)));
        let steps = row![
            plain("Earlier part", go(parts.at.checked_sub(1))),
            plain("Later part", go(Some(parts.at + 1).filter(|i| *i < count))),
            plain("Start again", (free && count > 0).then_some(Message::Part(Part::Again))),
        ]
        .spacing(8);
        side.push(steps.into());

        let warn = text(tr("The parts only meet if the workpiece moves exactly and stays straight. Push it along a fixed rail or use a sliding table, and try it on a scrap piece first.")).size(12).color(MUTED);
        let bottom = row![
            button(text(tr("Stop (F4)")).size(13).font(BOLD)).padding([8, 14]).style(filled(RED)).on_press(Message::Do(Do::Stop)),
            space::horizontal(),
            button(text(tr("Close")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press_maybe((!self.state.is_busy() || light).then_some(Message::Do(Do::Close))),
        ]
        .align_y(Alignment::Center);
        let body = row![drawing, iced::widget::Column::with_children(side).spacing(8).width(Length::Fill)].spacing(18);
        let inside = column![text(tr("Large design in parts")).size(18).font(BOLD), body, warn, bottom].spacing(14);
        container(inside).padding(22).width(780).style(dialog).into()
    }
}

/// The design with its parts: marked ones green, the one in turn blue.
struct Sketch<'a> {
    parts: &'a Parts,
}

impl canvas::Program<Message> for Sketch<'_> {
    type State = ();

    fn draw(&self, (): &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Paper::new(renderer, bounds.size());
        f.fill_rectangle(Point::ORIGIN, bounds.size(), SOFT);
        let p = self.parts;
        let Some(all) = p.list.iter().fold(p.whole, |b, w| Bounds::union(b, Some(*w))) else { return vec![f.into_geometry()] };
        let Size { width, height } = bounds.size();
        let scale = ((width - 24.0) / all.width().max(1e-6) as f32).min((height - 24.0) / all.height().max(1e-6) as f32);
        let (cx, cy) = ((all.x0 + all.x1) / 2.0, (all.y0 + all.y1) / 2.0);
        let at = |q: [f64; 2]| Point::new(width / 2.0 + (q[0] - cx) as f32 * scale, height / 2.0 - (q[1] - cy) as f32 * scale);
        let frame = |w: &Bounds| (at([w.x0, w.y1]), Size::new(w.width() as f32 * scale, w.height() as f32 * scale));
        for (i, w) in p.list.iter().enumerate() {
            let (corner, size) = frame(w);
            if p.done.get(i) == Some(&true) {
                f.fill_rectangle(corner, size, Color { a: 0.18, ..GREEN });
            }
            if i == p.at {
                f.fill_rectangle(corner, size, Color { a: 0.16, ..BLUE });
            }
        }
        for l in &p.sketch {
            if l.len() == 1 {
                f.fill(&Path::circle(at(l[0]), 1.0), INK);
                continue;
            }
            let path = Path::new(|path| {
                path.move_to(at(l[0]));
                l[1..].iter().for_each(|q| path.line_to(at(*q)));
            });
            f.stroke(&path, Stroke::default().with_color(INK).with_width(1.0));
        }
        for (i, w) in p.list.iter().enumerate() {
            let (corner, size) = frame(w);
            let now = i == p.at;
            f.stroke(&Path::rectangle(corner, size), Stroke::default().with_color(if now { BLUE } else { MUTED }).with_width(if now { 2.0 } else { 1.0 }));
            let done = p.done.get(i) == Some(&true);
            f.fill_text(Text {
                content: if done { format!("{} ✓", i + 1) } else { (i + 1).to_string() },
                position: Point::new(corner.x + 5.0, corner.y + 4.0),
                color: if done { GREEN } else if now { BLUE } else { MUTED },
                size: 13.0.into(),
                ..Text::default()
            });
        }
        vec![f.into_geometry()]
    }
}
