//! The pens panel on the right and the status bar at the bottom, laid out as in LaserDesk 0.23.

use super::*;
use crate::extra::Extra;
use iced::widget::column;
use laserdesk_core::drafting::ANGLE_STEPS;
use laserdesk_core::inbox::Online;

/// An angle step in the list of the status bar.
#[derive(Debug, Clone, PartialEq)]
struct Step(f64);

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 > 0.0 { write!(f, "{} {}°", tr("Angle:"), fields::show(self.0)) } else { write!(f, "{} {}", tr("Angle:"), tr("Free")) }
    }
}

/// A field size in the list of the status bar.
#[derive(Debug, Clone, PartialEq)]
struct Lens(f64);

impl std::fmt::Display for Lens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = fields::show(self.0);
        write!(f, "{} {v} × {v} mm", tr("Field"))
    }
}

fn x(e: Extra) -> Message {
    Message::Extra(e)
}

/// Button with a picture before its name.
fn with_icon<'a>(i: Icon, name: &'a str, tip: &'a str, on: Option<Message>) -> El<'a> {
    let inside = row![icon(i, 15.0), text(tr(name)).size(12)].spacing(5).align_y(Alignment::Center);
    hint(button(inside).padding([5, 8]).style(outlined).on_press_maybe(on), tip)
}

impl App {
    /// Pens and Inbox, side by side as two halves of one bar.
    pub(super) fn side_tabs(&self) -> El<'_> {
        let tab = |t: Tab, i: Icon, name: String| {
            let on = self.tab == t;
            let inside = row![icon(i, 17.0), text(name).size(14).font(if on { BOLD } else { Font::with_name("Inter") }).color(if on { INK } else { MUTED })]
                .spacing(6).align_y(Alignment::Center);
            button(container(inside).center_x(Length::Fill)).padding([7, 8]).width(Length::Fill).on_press(Message::Tab(t)).style(move |_, _| button::Style {
                background: Some(if on { Color::WHITE } else { Color::TRANSPARENT }.into()),
                border: edge(if on { LINE } else { Color::TRANSPARENT }, 8.0),
                text_color: INK,
                ..Default::default()
            })
        };
        let new = self.desk.new_tags();
        let inbox = if new > 0 { format!("{} ({new})", tr("Inbox")) } else { tr("Inbox").into() };
        container(row![tab(Tab::Pens, Icon::pen, tr("Pens").into()), tab(Tab::Inbox, Icon::inbox, inbox)].spacing(4))
            .padding(4)
            .style(|_| container::Style { background: Some(SOFT.into()), border: edge(SOFT, 11.0), ..Default::default() })
            .into()
    }

    /// A section that folds away under its title.
    fn fold<'a>(&'a self, at: usize, mark: El<'a>, name: String, rows: Vec<El<'a>>) -> El<'a> {
        let open = self.extra.open[at];
        let head = row![icon(if open { Icon::chev_down } else { Icon::chev_right }, 14.0), mark, text(name).size(14).font(BOLD).color(BLUE)].spacing(8).align_y(Alignment::Center);
        let head = button(head).padding([2, 0]).width(Length::Fill).on_press(x(Extra::Fold(at))).style(|_, _| button::Style { text_color: BLUE, ..Default::default() });
        let mut all = Column::new().spacing(8).push(head);
        if open {
            all = all.extend(rows);
        }
        container(all).padding(12).width(Length::Fill).style(card(Color::WHITE)).into()
    }

    /// A value of the pen: name, box with small arrows, and its unit.
    fn value<'a>(&'a self, name: &'a str, n: Num, unit: &'a str) -> El<'a> {
        row![container(label(name)).width(98), self.number_wide(n, 100.0), label(unit)].spacing(6).align_y(Alignment::Center).into()
    }

    pub(super) fn pens(&self) -> El<'_> {
        let simple = self.extra.simple;
        let at = self.edited_pen.min(self.editor.doc.pens.len() - 1);
        let p = &self.editor.doc.pens[at];
        let mode = row![icon(Icon::sliders, 16.0), text(tr(if simple { "Show all pens" } else { "One parameter for everything" })).size(13)].spacing(7).align_y(Alignment::Center);
        let mode = hint(
            button(container(mode).center_x(Length::Fill)).padding([8, 10]).width(Length::Fill).style(outlined).on_press(x(Extra::Simple(!simple))),
            "One parameter: you see only the marking values, and every drawing on the field uses them. All pens: the full list again.",
        );
        let mut all = Column::new().spacing(10).push(mode);
        if !simple {
            let mut list = Column::new().spacing(2);
            let mut in_use = std::collections::BTreeSet::new();
            self.editor.doc.entities.iter().for_each(|e| e.pens(&mut in_use));
            for i in (0..self.editor.doc.pens.len()).filter(|i| *i < 16 || *i == self.edited_pen || in_use.contains(i)) {
                let pen = &self.editor.doc.pens[i];
                let used = in_use.contains(&i);
                let name = text(&pen.name).size(13).font(if used { BOLD } else { Font::with_name("Inter") }).color(if pen.enabled { INK } else { MUTED }).wrapping(text::Wrapping::None).width(Length::Fill);
                let values = text(format!("{} mm/s · {} %", fields::show(pen.speed), fields::show(pen.power))).size(11).color(MUTED);
                list = list.push(button(row![self.dot(i), name, values].spacing(8).align_y(Alignment::Center)).padding([5, 8]).width(Length::Fill).style(flat(self.edited_pen == i)).on_press(Message::EditPen(i)));
            }
            let list = container(scrollable(container(list).padding(Padding::ZERO.right(10)))).height(190).padding(4).width(Length::Fill).style(card(Color::WHITE));
            let sel = !self.editor.selected.is_empty();
            let buttons = column![
                row![
                    with_icon(Icon::select, "Apply to selection", "The selected objects use this pen", sel.then(|| x(Extra::PenToSelection))),
                    with_icon(Icon::selall, "Use for all", "Every object on the field uses this pen", Some(x(Extra::PenToAll))),
                ].spacing(6),
                row![
                    with_icon(Icon::save, "Save", "Save this pen to a parameter file (.gfpen)", Some(x(Extra::SavePen))),
                    with_icon(Icon::open, "Load", "Load a parameter file into this pen", Some(x(Extra::LoadPen))),
                    space::horizontal(),
                    label("Pen number"), self.number_wide(Num::PenNo, 52.0),
                ].spacing(6).align_y(Alignment::Center),
            ].spacing(6);
            all = all.push(list).push(buttons);
            all = all.push(self.fold(0, icon(Icon::material, 18.0).into(), tr("Material preset").into(), self.preset_rows()));
        }
        let colors = ["#111827", "#2563eb", "#dc2626", "#16a34a", "#d97706", "#9333ea", "#0891b2", "#db2777"];
        let colors = Row::with_children(colors.map(|c| {
            let [_, r, g, b] = u32::from_str_radix(&c[1..], 16).unwrap_or_default().to_be_bytes();
            mouse_area(container(space()).width(17).height(17).style(dot(Color::from_rgb8(r, g, b)))).on_press(Message::Pick(Pick::PenColor(c.into()))).into()
        })).spacing(5);
        let name = text_input("", &p.name).size(13).padding([5, 8]).style(input(false)).on_input(|s| Message::Text(Txt::PenName, s));
        let main = vec![
            row![container(label("Name")).width(98), name].spacing(6).align_y(Alignment::Center).into(),
            row![container(label("Colour")).width(98), colors].spacing(6).align_y(Alignment::Center).into(),
            row![container(space()).width(98), self.check_box("Output this pen", Flag::PenOn)].spacing(6).into(),
            self.value("Loop count", Num::Passes, ""),
            self.value("Speed", Num::Speed, "mm/s"),
            self.value("Power", Num::Power, "%"),
            self.value("Frequency", Num::Frequency, "kHz"),
            hint(self.value("Pulse width", Num::Pulse, "ns"), "MOPA sources only"),
        ];
        let timing = vec![
            self.value("Start TC", Num::OnDelay, "µs"),
            self.value("Laser off TC", Num::OffDelay, "µs"),
            self.value("End TC", Num::EndDelay, "µs"),
            self.value("Polygon TC", Num::CornerDelay, "µs"),
            self.value("Jump speed", Num::JumpSpeed, "mm/s"),
            self.value("Jump position TC", Num::JumpMin, "µs"),
            self.value("Jump distance TC", Num::JumpMax, "µs"),
            self.value("Long jump above", Num::JumpLimit, "mm"),
            self.value("Point dwell", Num::DotTime, "ms"),
        ];
        let wobble = vec![
            row![container(space()).width(98), self.check_box("Wobble", Flag::Wobble)].spacing(6).into(),
            self.value("Diameter", Num::WobbleSize, "mm"),
            self.value("Spacing", Num::WobbleStep, "mm"),
        ];
        let round = |i: Icon| -> El<'_> { icon(i, 18.0).into() };
        all.push(self.fold(1, container(space()).width(14).height(14).style(dot(self.pen_color(at))).into(), p.name.clone(), main))
            .push(self.fold(2, round(Icon::clock), tr("Timing").into(), timing))
            .push(self.fold(3, round(Icon::spiral), tr("Wobble").into(), wobble))
            .into()
    }

    // ------------------------------------------------------------ status bar

    pub(super) fn status(&self) -> El<'_> {
        let at = self.pointer.map(|[x, y]| format!("X {x:.3}  Y {y:.3} mm")).unwrap_or_else(|| "X 0.000  Y 0.000 mm".into());
        let part = |i: Icon, words: String, color: Color| -> El<'_> { row![icon(i, 15.0), text(words).size(12).color(color)].spacing(5).align_y(Alignment::Center).into() };
        let now = self.settings.field_size;
        let mut sizes: Vec<Lens> = [70.0, 100.0, 110.0, 145.0, 150.0, 175.0, 200.0, 220.0, 300.0, 400.0, 600.0].map(Lens).into();
        if !sizes.iter().any(|l| (l.0 - now).abs() < 1e-9) {
            sizes.push(Lens(now));
        }
        let chosen = sizes.iter().find(|l| (l.0 - now).abs() < 1e-9).cloned();
        let field = hint(
            row![icon(Icon::field, 15.0), pick_list(sizes, chosen, |l| x(Extra::Lens(l.0))).text_size(12).padding([2, 6]).style(theme::list)].spacing(4).align_y(Alignment::Center),
            "Field size of your lens. Click to change",
        );
        let (laser, laser_color) = match self.state {
            State::Disconnected => ("Not connected", MUTED),
            State::Connecting => ("Connecting", AMBER),
            State::Idle => ("Connected", GREEN),
            State::Light => ("Red light on", RED),
            State::Waiting => ("Waiting for the footswitch", AMBER),
            State::Marking => ("Marking", RED),
            State::Paused => ("Paused, laser off", AMBER),
            State::Turning => ("Rotary turns", RED),
        };
        let folder = self.desk.inbox.mode == "folder";
        let (web, web_color) = match self.desk.online.0 {
            Online::Off => ("Website off", MUTED),
            Online::Checking => ("Checking", AMBER),
            Online::Yes => (if folder { "Watching the folder" } else { "Website online" }, GREEN),
            Online::No => ("No connection", RED),
            Online::Refused => ("Not accepted", RED),
        };
        let bad = self.editor.drawn.iter().filter(|d| d.error.is_some()).count();
        let note: El<'_> = if bad > 0 {
            text(format!("{} {bad}", tr("Objects with a problem:"))).size(12).color(RED).into()
        } else {
            // what to do next with the tool in hand
            text(self.log.front().filter(|_| self.tool != Tool::Select).map(|l| l.1.as_str()).unwrap_or_default()).size(12).color(BLUE).wrapping(text::Wrapping::None).into()
        };
        let snap = self.desk.cad.snap;
        let snap_button = hint(
            button(row![icon(Icon::snap, 15.0), text(tr("Snap")).size(12)].spacing(5).align_y(Alignment::Center)).padding([3, 10]).on_press(Message::Flag(Flag::Snap, !snap)).style(move |_, _| button::Style {
                background: Some(if snap { Color::from_rgb8(0xdc, 0xfc, 0xe7) } else { Color::WHITE }.into()),
                border: edge(if snap { Color::from_rgb8(0x86, 0xef, 0xac) } else { LINE }, 7.0),
                text_color: if snap { GREEN } else { MUTED },
                ..Default::default()
            }),
            "Lock onto corners, middles and centres of other objects (F9)",
        );
        let steps: Vec<Step> = ANGLE_STEPS.iter().map(|s| Step(*s)).collect();
        let step = steps.iter().find(|s| (s.0 - self.extra.angle_step).abs() < 1e-9).cloned();
        let angle = hint(
            row![icon(Icon::angle, 15.0), pick_list(steps, step, |s| x(Extra::Angle(s.0))).text_size(12).padding([2, 6]).style(theme::list)].spacing(4).align_y(Alignment::Center),
            "Line angle snap. F8 goes through the steps",
        );
        let line = row![
            container(text(at).size(12).color(MUTED)).width(176),
            field,
            part(Icon::usb, tr(laser).into(), laser_color),
            part(Icon::globe, tr(web).into(), web_color),
            container(note).width(Length::Fill).clip(true),
            snap_button,
            angle,
            part(Icon::clock, self.estimate.clone(), MUTED),
        ].spacing(16).align_y(Alignment::Center);
        container(line).padding([3, 12]).width(Length::Fill).style(panel).into()
    }
}
