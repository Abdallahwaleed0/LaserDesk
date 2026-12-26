//! Plays the job on the screen, line by line, in the order and at the speed of the laser.

use crate::theme::*;
use crate::tr::tr;
use crate::view::{BOLD, El};
use crate::{App, Do, Message, Modal};
use iced::mouse;
use iced::widget::canvas::{self, Cache, Frame as Paper, Geometry, LineDash, Path, Stroke};
use iced::widget::{Canvas, button, column, container, row, slider, space, text};
use iced::{Alignment, Color, Length, Point, Rectangle, Renderer, Size, Task, Theme};
use laserdesk_core::entity::Lines;
use laserdesk_core::geometry::{self as g, Bounds, Poly, Pt};
use laserdesk_core::laser::compiler::Job;
use std::sync::Arc;
use std::time::Instant;

/// More lines than this cannot be told apart, so only some of them are drawn.
const MOST: usize = 24_000;
/// Lines drawn once and kept.
const SHEET: usize = 300;

#[derive(Debug, Clone)]
pub enum Prev {
    Open,
    Ready(Result<Arc<Plan>, String>),
    Play,
    Frame(Instant),
    Seek(f64),
    Speed(f64),
}

/// One line of the job: the jump to it starts at `from`, the laser is on from `on` to `end` (seconds).
#[derive(Debug)]
struct Line {
    points: Poly,
    from: f64,
    on: f64,
    end: f64,
    color: Color,
}

#[derive(Debug)]
pub struct Plan {
    lines: Vec<Line>,
    /// Name of each object in turn, and when it is finished.
    names: Vec<(String, f64)>,
    pub total: f64,
    pub mm: f64,
    bounds: Bounds,
}

impl Plan {
    pub fn new(job: &Job) -> Option<Self> {
        let bounds = job.bounds()?;
        let count: usize = job.blocks().map(|b| b.lines.len()).sum();
        let every = count.div_ceil(MOST).max(1);
        let fine = bounds.width().max(bounds.height()) / 3000.0;
        let (mut at, mut pos): (f64, Pt) = (0.0, [0.0; 2]);
        let mut out = Self { lines: vec![], names: vec![], total: 0.0, mm: job.stats().mark_mm, bounds };
        let mut n = 0;
        for b in job.blocks() {
            let [red, green, blue] = b.pen.rgb();
            for (i, l) in b.lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                let all = b.seconds(pos, l);
                let marking = g::length(l) / b.pen.speed.max(0.1);
                if n % every == 0 {
                    let mut color = Color::from_rgb8(red, green, blue);
                    if let Lines::Grey(grey) = &b.lines {
                        let levels = &grey.rows[i].levels;
                        color.a = levels.iter().map(|&v| f32::from(v)).sum::<f32>() / levels.len().max(1) as f32 / 255.0;
                    }
                    out.lines.push(Line { points: g::simplify(l, fine), from: at, on: at + all - marking, end: at + all, color });
                }
                n += 1;
                at += all;
                pos = l[l.len() - 1];
            }
            out.names.push((b.name.clone(), at));
        }
        out.total = at;
        (!out.lines.is_empty()).then_some(out)
    }

    fn name(&self, at: f64) -> &str {
        self.names.iter().find(|n| n.1 > at).or(self.names.last()).map_or("", |n| n.0.as_str())
    }
}

pub struct Preview {
    pub plan: Option<Arc<Plan>>,
    sheets: Vec<Cache>,
    pale: Cache,
    pub at: f64,
    pub playing: bool,
    pub speed: f64,
    last: Option<Instant>,
}

impl Default for Preview {
    fn default() -> Self {
        Self { plan: None, sheets: vec![], pale: Cache::new(), at: 0.0, playing: false, speed: 1.0, last: None }
    }
}

const SPEEDS: [f64; 5] = [1.0, 5.0, 20.0, 100.0, 500.0];

pub fn clock(seconds: f64) -> String {
    let t = seconds.max(0.0).round() as u64;
    if t < 3600 { format!("{}:{:02}", t / 60, t % 60) } else { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) }
}

impl App {
    pub fn preview(&mut self, m: Prev) -> Task<Message> {
        let p = &mut self.preview;
        match m {
            Prev::Open => {
                if self.state.is_busy() {
                    self.say(true, tr("Stop the laser first (F4)"));
                    return Task::none();
                }
                *p = Preview::default();
                self.modal = Some(Modal::Preview);
                let only = self.selected_only.then(|| self.editor.selected.clone());
                let doc = self.editor.doc.clone();
                // the rotary would cut the design into strips that lie on each other
                let settings = laserdesk_core::laser::settings::DeviceSettings { rotary_enabled: false, ..self.settings.clone() };
                return Task::perform(async move {
                    let job = Job::compile(&doc, &settings, only.as_ref()).map_err(|e| e.0)?;
                    Plan::new(&job).map(Arc::new).ok_or_else(|| "There is nothing to mark".to_owned())
                }, |r| Message::Preview(Prev::Ready(r)));
            }
            Prev::Ready(r) => {
                if self.modal != Some(Modal::Preview) {
                    return Task::none();
                }
                match r {
                    Ok(plan) => {
                        // a long job plays in about twenty seconds, the real speed is one click away
                        p.speed = SPEEDS.into_iter().find(|s| plan.total / s <= 25.0).unwrap_or(SPEEDS[4]);
                        p.sheets = plan.lines.chunks(SHEET).map(|_| Cache::new()).collect();
                        p.plan = Some(plan);
                        p.playing = true;
                        p.last = None;
                    }
                    Err(e) => self.modal = Some(Modal::Note(crate::tr::sentence(&e))),
                }
            }
            Prev::Play => {
                if p.plan.as_ref().is_some_and(|plan| p.at >= plan.total) {
                    p.at = 0.0;
                }
                p.playing = !p.playing;
                p.last = None;
            }
            Prev::Frame(now) => {
                let Some(plan) = &p.plan else { return Task::none() };
                if let Some(last) = p.last {
                    p.at = (p.at + now.saturating_duration_since(last).as_secs_f64().min(0.25) * p.speed).min(plan.total);
                }
                p.last = Some(now);
                if p.at >= plan.total {
                    p.playing = false;
                }
            }
            Prev::Seek(v) => {
                p.at = v;
                p.playing = false;
            }
            Prev::Speed(s) => p.speed = s,
        }
        Task::none()
    }

    pub fn preview_box(&self) -> El<'_> {
        let p = &self.preview;
        let close = button(text(tr("Close")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close));
        let title = text(tr("Preview of the job")).size(18).font(BOLD);
        let Some(plan) = &p.plan else {
            let inside = column![title, text(tr("Working out the lines…")).size(13).color(MUTED), row![space::horizontal(), close]].spacing(14);
            return container(inside).padding(20).width(420).style(dialog).into();
        };
        let sheet = Canvas::new(Player { p, plan, field: self.settings.markable() }).width(Length::Fill).height(Length::Fill);
        let play = button(text(tr(if p.playing { "Hold" } else { "Play" })).size(13).font(BOLD).center().width(56)).padding([8, 10]).style(filled(BLUE)).on_press(Message::Preview(Prev::Play));
        let time = text(format!("{} / {}", clock(p.at), clock(plan.total))).size(13).width(108);
        let bar = slider(0.0..=plan.total.max(0.001), p.at, |v| Message::Preview(Prev::Seek(v))).step((plan.total / 1000.0).max(1e-6));
        let mut speeds = row![text(tr("Speed")).size(12).color(MUTED)].spacing(3).align_y(Alignment::Center);
        for s in SPEEDS {
            speeds = speeds.push(button(text(format!("{s}×")).size(12)).padding([5, 8]).style(flat((p.speed - s).abs() < 1e-9)).on_press(Message::Preview(Prev::Speed(s))));
        }
        let outside = {
            let half = self.settings.markable() / 2.0 + 1e-6;
            let b = &plan.bounds;
            b.x0 < -half || b.y0 < -half || b.x1 > half || b.y1 > half
        };
        let note = if outside {
            text(tr("A part of the design lies outside the field. The laser would refuse this job.")).color(RED)
        } else if self.settings.rotary_enabled {
            text(tr("The design is shown flat, without the turns of the rotary.")).color(AMBER)
        } else {
            text(tr("Dashed: the beam jumps with the laser off. The red dot is the beam. The times are an estimate.")).color(MUTED)
        }.size(12);
        let now = format!("{} {}   ·   {:.0} mm", tr("Object:"), plan.name(p.at), plan.mm);
        let inside = column![
            row![title, space::horizontal(), text(now).size(12).color(MUTED)].align_y(Alignment::Center),
            sheet,
            row![play, time, bar].spacing(12).align_y(Alignment::Center),
            row![speeds, space::horizontal(), close].align_y(Alignment::Center),
            note,
        ].spacing(10);
        container(inside).padding(20).width(820).height(650).style(dialog).into()
    }
}

struct Player<'a> {
    p: &'a Preview,
    plan: &'a Plan,
    field: f64,
}

impl Player<'_> {
    /// From millimetres to the drawing.
    fn map(&self, size: Size) -> impl Fn(Pt) -> Point {
        let b = self.plan.bounds;
        let k = (f64::from(size.width) * 0.92 / b.width().max(1.0)).min(f64::from(size.height) * 0.92 / b.height().max(1.0));
        let [cx, cy] = b.center();
        move |q: Pt| Point::new(size.width / 2.0 + ((q[0] - cx) * k) as f32, size.height / 2.0 - ((q[1] - cy) * k) as f32)
    }
}

fn draw(f: &mut Paper, points: &[Pt], at: &impl Fn(Pt) -> Point, color: Color, width: f32) {
    if let [dot] = points {
        f.fill(&Path::circle(at(*dot), width), color);
        return;
    }
    let path = Path::new(|p| {
        p.move_to(at(points[0]));
        points[1..].iter().for_each(|&q| p.line_to(at(q)));
    });
    f.stroke(&path, Stroke::default().with_color(color).with_width(width));
}

/// The first part of a line, and the point where it ends.
fn part(l: &[Pt], share: f64) -> (Poly, Pt) {
    let mut left = g::length(l) * share.clamp(0.0, 1.0);
    let mut out = vec![l[0]];
    for w in l.windows(2) {
        let d = g::dist(w[0], w[1]);
        if d >= left {
            let end = if d > 0.0 { g::lerp(w[0], w[1], left / d) } else { w[0] };
            out.push(end);
            return (out, end);
        }
        left -= d;
        out.push(w[1]);
    }
    let end = l[l.len() - 1];
    (out, end)
}

impl canvas::Program<Message> for Player<'_> {
    type State = ();

    fn draw(&self, (): &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let size = bounds.size();
        let at = self.map(size);
        let lines = &self.plan.lines;
        let mut all = vec![self.p.pale.draw(renderer, size, |f| {
            f.fill_rectangle(Point::ORIGIN, size, Color::WHITE);
            let h = self.field / 2.0;
            let (a, z) = (at([-h, h]), at([h, -h]));
            f.stroke_rectangle(a, Size::new(z.x - a.x, z.y - a.y), Stroke::default().with_color(BLUE_EDGE));
            lines.iter().for_each(|l| draw(f, &l.points, &at, LINE, 1.0));
        })];
        let now = self.p.at;
        let done = lines.partition_point(|l| l.end <= now);
        for (i, sheet) in self.p.sheets.iter().enumerate().take(done / SHEET) {
            all.push(sheet.draw(renderer, size, |f| lines[i * SHEET..((i + 1) * SHEET).min(lines.len())].iter().for_each(|l| draw(f, &l.points, &at, l.color, 1.4))));
        }
        let mut f = Paper::new(renderer, size);
        lines[done / SHEET * SHEET..done].iter().for_each(|l| draw(&mut f, &l.points, &at, l.color, 1.4));
        let last = done.checked_sub(1).and_then(|i| lines[i].points.last().copied()).unwrap_or([0.0, 0.0]);
        let mut beam = last;
        if let Some(l) = lines.get(done) {
            if now >= l.on {
                let (half, end) = part(&l.points, if l.end > l.on { (now - l.on) / (l.end - l.on) } else { 1.0 });
                draw(&mut f, &half, &at, l.color, 1.8);
                beam = end;
            } else if now > l.from {
                let share = (now - l.from) / (l.on - l.from).max(1e-9);
                beam = g::lerp(last, l.points[0], share);
                let dashed = Stroke { line_dash: LineDash { segments: &[4.0, 4.0], offset: 0 }, ..Stroke::default().with_color(MUTED) };
                f.stroke(&Path::line(at(last), at(l.points[0])), dashed);
            }
        }
        f.fill(&Path::circle(at(beam), 7.0), Color { a: 0.2, ..RED });
        f.fill(&Path::circle(at(beam), 3.0), RED);
        all.push(f.into_geometry());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_parts() {
        assert_eq!((clock(65.4), clock(3725.0), clock(-1.0)), ("1:05".into(), "1:02:05".into(), "0:00".into()));
        let l = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(part(&l, 0.75), (vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]], [10.0, 5.0]));
        assert_eq!(part(&l, 1.0).1, [10.0, 10.0]);
    }
}
