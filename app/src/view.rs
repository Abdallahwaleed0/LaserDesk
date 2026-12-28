//! The layout of the window.

use crate::canvas::Board;
use crate::editor::Tool;
use crate::fields::{self, Flag, Num, Txt};
use crate::theme::{self, *};
use crate::tr::tr;
use crate::tools::More;
use crate::{App, Do, Message, Modal, Pick, Tab};
use iced::font::Weight;
use iced::widget::{Column, Row, button, canvas, center, checkbox, column, container, mouse_area, opaque, pick_list, progress_bar, row, rule, scrollable, space, stack, svg, text, text_editor, text_input, tooltip};
use iced::{Alignment, Color, Element, Font, Length, Padding};
use laserdesk_core::barcode;
use laserdesk_core::entity::{Entity, Kind};
use laserdesk_core::hatch::HatchMode;
use laserdesk_core::laser::runner::State;
use laserdesk_core::laser::settings::Source;
use laserdesk_core::text::{Align, fonts, missing_letters};

#[path = "pens_view.rs"]
mod pens_view;
#[path = "ribbon.rs"]
mod ribbon;

pub type El<'a> = Element<'a, Message>;

pub const BOLD: Font = Font { weight: Weight::Semibold, ..Font::with_name("Inter") };

/// A choice in a list: what is shown, and what it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Item(pub String, pub Pick);

impl std::fmt::Display for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub fn icon<'a>(i: Icon, size: f32) -> svg::Svg<'a> {
    svg(i.handle()).width(size).height(size)
}

pub fn label<'a>(s: &'a str) -> El<'a> {
    text(tr(s)).size(12).color(MUTED).into()
}

pub fn heading<'a>(s: &'a str) -> El<'a> {
    text(tr(s)).size(13).font(BOLD).into()
}

fn hint<'a>(inside: impl Into<El<'a>>, tip: &'a str) -> El<'a> {
    if tip.is_empty() {
        return inside.into();
    }
    let tip = container(text(tr(tip)).size(12).color(Color::WHITE)).padding([4, 8]).style(|_| container::Style {
        background: Some(INK.into()),
        border: edge(INK, 6.0),
        ..Default::default()
    });
    tooltip(inside, tip, tooltip::Position::Bottom).gap(4).into()
}

fn small<'a>(i: Icon, tip: &'a str, on: Option<Do>) -> El<'a> {
    hint(button(icon(i, 18.0)).padding(5).style(flat(false)).on_press_maybe(on.map(Message::Do)), tip)
}

pub fn row_of<'a>(name: &'a str, inside: impl Into<El<'a>>) -> El<'a> {
    row![container(label(name)).width(116), inside.into()].align_y(Alignment::Center).spacing(8).into()
}

pub fn section<'a>(name: &'a str, rows: Vec<El<'a>>) -> El<'a> {
    container(Column::with_children([heading(name)]).extend(rows).spacing(8)).padding(12).width(Length::Fill).style(card(Color::WHITE)).into()
}

impl App {
    pub fn view(&self) -> El<'_> {
        let middle = row![self.left(), self.board(), self.right()].height(Length::Fill);
        let page = column![self.ribbon(), middle, self.bottom(), self.status()];
        let base = container(page).style(|_| container::Style { background: Some(SOFT.into()), ..Default::default() });
        match &self.modal {
            None => base.into(),
            Some(m) => stack![base, opaque(center(self.modal_box(m)).style(veil))].into(),
        }
    }

    fn left(&self) -> El<'_> {
        let tools = [
            (Tool::Select, Icon::select, "Select and move (S)"),
            (Tool::Pan, Icon::pan, "Move the view (H). The right mouse button does the same"),
            (Tool::Line, Icon::line, "Line (L): click the corners, double-click or right-click to end"),
            (Tool::Arc, Icon::arc, "Arc (A): click its start, a point on it, then its end"),
            (Tool::Rect, Icon::rect, "Rectangle (R). Drag, or click twice. Shift makes a square"),
            (Tool::Circle, Icon::circle, "Circle (C): click the middle, then the edge, or type the radius"),
            (Tool::Ellipse, Icon::ellipse, "Ellipse (E)"),
            (Tool::Polygon, Icon::polygon, "Polygon (P)"),
            (Tool::Star, Icon::star, "Star"),
            (Tool::Spiral, Icon::spiral, "Spiral"),
            (Tool::Point, Icon::point, "Dot"),
            (Tool::Text, Icon::text, "Text (T)"),
            (Tool::ArcText, Icon::arctext, "Text on a circle"),
            (Tool::Code, Icon::qr, "QR code or barcode (Ctrl+B)"),
            (Tool::Measure, Icon::measure, "Measure (D): click two points"),
            (Tool::MoveBy, Icon::moveby, "Move the selection from a base point (M)"),
            (Tool::CopyBy, Icon::copyby, "Copy the selection from a base point (O)"),
            (Tool::RotateBy, Icon::rotateby, "Turn the selection around a point"),
            (Tool::OffsetSide, Icon::offset, "Parallel line (F): click the side it goes to"),
        ];
        let mut strip = Column::new().spacing(2).padding([4, 6]);
        for pair in tools.chunks(2) {
            let mut line = Row::new().spacing(2);
            for &(t, i, tip) in pair {
                let b = button(icon(i, 22.0)).padding([6, 7]).style(flat(self.tool == t)).on_press(Message::Tool(t));
                line = line.push(hint(b, tip));
            }
            strip = strip.push(line);
        }
        let mut list = Column::new().spacing(2);
        for (e, d) in self.editor.doc.entities.iter().zip(&self.editor.drawn) {
            list = list.push(self.list_row(e, d.error.is_some()));
        }
        if self.editor.doc.entities.is_empty() {
            list = list.push(container(text(tr("Nothing here yet. Pick a tool on the left, or press Import.")).size(12).color(MUTED)).padding(8));
        }
        let sel = !self.editor.selected.is_empty();
        let order = row![
            button(row![icon(Icon::up, 14.0), text(tr("Earlier")).size(12)].spacing(4).align_y(Alignment::Center)).padding([5, 9]).style(outlined).on_press_maybe(sel.then_some(Message::Do(Do::Earlier))),
            button(row![icon(Icon::down, 14.0), text(tr("Later")).size(12)].spacing(4).align_y(Alignment::Center)).padding([5, 9]).style(outlined).on_press_maybe(sel.then_some(Message::Do(Do::Later))),
        ].spacing(6);
        let objects = column![
            row![heading("Objects"), space::horizontal(), label("marked from top to bottom")].align_y(Alignment::Center),
            scrollable(list).height(Length::Fill),
            order,
        ].spacing(8).padding(10);
        row![
            container(strip).height(Length::Fill).style(panel),
            container(objects).width(232).height(Length::Fill).style(panel),
        ].into()
    }

    fn pen_color(&self, pen: usize) -> Color {
        let [r, g, b] = self.editor.doc.pens.get(pen).map_or([0; 3], laserdesk_core::pens::Pen::rgb);
        Color::from_rgb8(r, g, b)
    }

    fn dot<'a>(&self, pen: usize) -> El<'a> {
        container(space()).width(12).height(12).style(dot(self.pen_color(pen))).into()
    }

    fn list_row<'a>(&'a self, e: &'a Entity, bad: bool) -> El<'a> {
        let name = match &e.kind {
            Kind::Text(t) if e.name == "Text" => t.text.lines().next().unwrap_or_default().chars().take(22).collect(),
            _ => e.name.clone(),
        };
        let color = if bad { RED } else if e.mark_enabled { INK } else { MUTED };
        let id = e.id.clone();
        let chosen = self.editor.is_selected(e);
        let inside = row![
            icon(kind_icon(&e.kind), 16.0),
            self.dot(e.pen),
            container(text(name).size(13).color(color).wrapping(text::Wrapping::None)).width(Length::Fill).clip(true),
            checkbox(e.mark_enabled).size(15).style(check).on_toggle(move |on| Message::Marked(id.clone(), on)),
        ].spacing(8).align_y(Alignment::Center);
        let now = e.id == self.marking_now;
        let look = move |theme: &iced::Theme, status| {
            let mut s = flat(chosen)(theme, status);
            if now {
                s.border = iced::Border { width: 1.5, ..edge(AMBER, 7.0) };
            }
            s
        };
        button(inside).padding([5, 8]).width(Length::Fill).style(look).on_press(Message::Select(e.id.clone())).into()
    }

    fn board(&self) -> El<'_> {
        let sheet = |part: crate::canvas::Part| Element::from(canvas(Board {
            part,
            editor: &self.editor,
            caches: &self.caches,
            view: self.view,
            tool: self.tool,
            act: &self.act,
            even: self.keys.shift(),
            field: self.settings.field_size,
            lens: self.settings.lens_area,
            jig: Some(&self.desk.jig).filter(|j| j.show),
            snap: self.snapped,
            typed: self.typed_names().map(|n| (n, &self.extra.typed)),
            pointer: self.pointer,
            guides: &self.extra.guide_lines,
            light: self.light_frame(),
            marking: self.editor.doc.entities.iter().zip(&self.editor.drawn).find(|(e, _)| e.id == self.marking_now).and_then(|(_, d)| d.bounds),
            show_grid: self.extra.show_grid,
            show_fill: self.extra.show_fill,
            camera: self.extra.camera.on_field.as_ref(),
        }).width(Length::Fill).height(Length::Fill)).map(Message::Mouse);
        let with_camera = self.extra.camera.on_field.is_some();
        let board = sheet(if with_camera { crate::canvas::Part::Front } else { crate::canvas::Part::All });
        let sel = !self.editor.selected.is_empty();
        let zoom = container(row![
            small(Icon::field, "Show the whole field", Some(Do::ZoomField)),
            small(Icon::zoomsel, "Show all objects", Some(Do::ZoomAll)),
            small(Icon::eye, "Show the selection", sel.then_some(Do::ZoomSelected)),
        ].spacing(2)).padding(3).style(card(Color::WHITE));
        let mut all = stack![].width(Length::Fill);
        if with_camera {
            all = all.push(sheet(crate::canvas::Part::Back));
        }
        let mut all = all.push(board).push(container(zoom).align_right(Length::Fill).align_bottom(Length::Fill).padding(12));
        if let Some(typing) = self.inline_box() {
            all = all.push(typing);
        }
        all.into()
    }

    // ------------------------------------------------------------ boxes

    pub fn number_box(&self, n: Num) -> El<'_> {
        self.number_wide(n, 78.0)
    }

    pub fn number_wide(&self, n: Num, wide: f32) -> El<'_> {
        let shown = self.number(n).map(|(v, _)| fields::show(v)).unwrap_or_default();
        let (value, wrong) = match &self.typing {
            Some((t, s)) if *t == n => (s.clone(), !fields::read(s).is_some_and(|v| self.fits(n, v))),
            _ => (if n == Num::Turn { String::new() } else { shown }, false),
        };
        let input_box = text_input(if n == Num::Turn { "0" } else { "" }, &value).size(13).padding([5, 8]).width(wide).style(input(wrong))
            .on_input(move |s| Message::Num(n, s)).on_submit(Message::NumDone(n));
        if n == Num::Turn {
            return input_box.into();
        }
        // small arrows that step the value up and down, as in LaserDesk 0.23
        let by = fields::step(n);
        let arrow = |i: Icon, by: f64| button(icon(i, 10.0)).padding([2, 3]).style(flat(false)).on_press(Message::Extra(crate::extra::Extra::Step(n, by)));
        row![input_box, column![arrow(Icon::spin_up, by), arrow(Icon::spin_down, -by)]].spacing(1).align_y(Alignment::Center).into()
    }

    pub fn num<'a>(&'a self, name: &'a str, n: Num, unit: &'a str) -> El<'a> {
        row_of(name, row![self.number_box(n), label(unit)].spacing(6).align_y(Alignment::Center))
    }

    pub fn check_box<'a>(&'a self, name: &'a str, f: Flag) -> El<'a> {
        checkbox(self.flag(f).unwrap_or_default()).label(tr(name)).size(16).text_size(13).style(check).on_toggle(move |on| Message::Flag(f, on)).into()
    }

    pub fn list<'a>(&self, name: &'a str, items: Vec<Item>, now: &Pick) -> El<'a> {
        let chosen = items.iter().find(|i| i.1 == *now).cloned();
        row_of(name, pick_list(items, chosen, |i| Message::Pick(i.1)).text_size(13).padding([5, 8]).width(Length::Fill).style(theme::list))
    }

    fn words_box<'a>(&'a self, name: &'a str, value: &str, t: Txt) -> El<'a> {
        row_of(name, text_input("", value).size(13).padding([5, 8]).style(input(false)).on_input(move |s| Message::Text(t, s)))
    }

    // ------------------------------------------------------------ right side

    fn right(&self) -> El<'_> {
        let tabs = self.side_tabs();
        let inside = match self.tab {
            Tab::Pens => self.pens(),
            Tab::Inbox => self.inbox_tab(),
        };
        let inside = scrollable(container(inside).padding(Padding::ZERO.right(12)).width(Length::Fill)).height(Length::Fill);
        container(column![tabs, inside].spacing(10).padding(10)).width(330).height(Length::Fill).style(panel).into()
    }

    fn font_list(&self, now: &str) -> El<'_> {
        let mut items: Vec<_> = std::iter::once(laserdesk_core::strokefont::NAME.to_owned())
            .chain(fonts().iter().map(laserdesk_core::text::FontInfo::label))
            .map(|f| Item(f.clone(), Pick::Font(f)))
            .collect();
        items.dedup();
        self.list("Font", items, &Pick::Font(now.into()))
    }

    fn kind_rows<'a>(&'a self, e: &'a Entity) -> Vec<El<'a>> {
        match &e.kind {
            // a text has its own groups in the ribbon
            Kind::Text(_) => vec![],
            Kind::Barcode(b) => {
                let types = barcode::TYPES.map(|t| Item(t.into(), Pick::Code(t.into())));
                let mut rows = vec![
                    self.words_box("Content", &b.data, Txt::CodeData),
                    self.list("Type", types.into(), &Pick::Code(b.barcode_type.clone())),
                    self.num("Module", Num::Module, "mm"),
                ];
                if barcode::is_2d(&b.barcode_type) {
                    if b.barcode_type == "QR" {
                        let levels = [("L", "7 %"), ("M", "15 %"), ("Q", "25 %"), ("H", "30 %")].map(|(l, n)| Item(format!("{l} ({n})"), Pick::Correct(l.into())));
                        rows.push(self.list("Repairs damage", levels.into(), &Pick::Correct(b.ecl.clone())));
                    }
                } else {
                    rows.push(self.num("Bar height", Num::BarHeight, "mm"));
                    rows.push(self.check_box("Write the content below", Flag::CodeLabel));
                    if b.human_readable {
                        rows.push(self.num("Letter height", Num::LabelHeight, "mm"));
                        rows.push(self.font_list(&b.font));
                    }
                }
                rows.push(self.num("Make bars thinner", Num::Shrink, "mm"));
                rows.push(self.check_box("Invert (for dark material)", Flag::CodeInvert));
                rows
            }
            Kind::Image(i) => {
                let ways = [("floyd", "Fine dots"), ("jarvis", "Soft dots"), ("ordered", "Pattern"), ("threshold", "Black and white"), ("grey", "True grey (power)")].map(|(d, n)| Item(tr(n).into(), Pick::Dither(d.into())));
                let swap = button(text(tr("Use another picture file")).size(12)).padding([4, 9]).style(outlined).on_press(Message::Extra(crate::extra::Extra::ReplacePicture));
                let trace = button(text(tr("To outlines")).size(12)).padding([4, 9]).style(outlined).on_press(Message::Extra(crate::extra::Extra::Small(crate::extra::Small::Trace)));
                let mut rows = vec![row![space::horizontal(), trace, swap].spacing(6).into(), self.num("Resolution", Num::Dpi, "DPI"), self.list("Shading", ways.into(), &Pick::Dither(i.dither.clone()))];
                if i.dither == "threshold" {
                    rows.push(self.num("Black below", Num::Threshold, "0 to 255"));
                }
                if i.is_grey() {
                    rows.push(hint(self.num("Power for light grey", Num::GreyLeast, "%"), "Black gets the power of the pen, the lightest grey gets this. Set it just high enough to leave a mark"));
                }
                rows.extend([
                    self.num("Brightness", Num::Brightness, ""),
                    self.num("Contrast", Num::Contrast, ""),
                    self.num("Gamma", Num::Gamma, ""),
                    self.check_box("Invert (for dark material)", Flag::PictureInvert),
                    self.check_box("Mark in both directions", Flag::PictureBothWays),
                ]);
                rows
            }
            Kind::Rect(_) => vec![self.num("Round corners", Num::Corner, "mm")],
            Kind::Ellipse(_) => vec![self.num("Arc starts at", Num::ArcStart, "°"), self.num("Arc length", Num::ArcSweep, "°, 360 = closed")],
            Kind::Polygon(_) => vec![self.num("Corners", Num::Sides, ""), self.num("Star depth", Num::StarDepth, "0 = no star")],
            Kind::Spiral(_) => vec![self.num("Line distance", Num::Pitch, "mm"), self.num("Inner radius", Num::Inner, "mm")],
            Kind::Group(_) => vec![self.check_box("Fill everything as one shape", Flag::AsOne)],
            Kind::Path(_) | Kind::Point(_) => vec![],
        }
    }

    fn fill_rows<'a>(&'a self, e: &'a Entity) -> Vec<El<'a>> {
        let mut rows = vec![self.check_box("Fill this object", Flag::Fill)];
        if !e.hatch.enabled {
            return rows;
        }
        let at = fields::fill();
        rows.push(self.fill_choice(e));
        if at > 0 || e.hatch.sets.len() > 1 {
            rows.push(self.check_box("Use this fill", Flag::SetOn));
        }
        let Some(h) = e.hatch.sets.get(at).filter(|h| h.enabled || at == 0) else {
            rows.push(text(tr("An object can have up to four fills, for example two or three at different angles for deep engraving.")).size(12).color(MUTED).into());
            return rows;
        };
        let modes = [(HatchMode::Bidirectional, "There and back"), (HatchMode::Unidirectional, "One direction"), (HatchMode::Connected, "Connected")].map(|(m, n)| Item(tr(n).into(), Pick::Mode(m)));
        let shown = |i: usize| i < 16 || h.pen == Some(i) || self.editor.doc.entities.iter().any(|o| o.pen == i);
        let pens = std::iter::once(Item(tr("Same as the object").into(), Pick::FillPen(None)))
            .chain(self.editor.doc.pens.iter().enumerate().filter(|(i, _)| shown(*i)).map(|(i, p)| Item(p.name.clone(), Pick::FillPen(Some(i))))).collect();
        rows.extend([
            self.num("Line distance", Num::HatchGap, "mm"),
            self.num("Angle", Num::HatchAngle, "°"),
            self.list("Lines", modes.into(), &Pick::Mode(h.mode)),
            self.list("Pen", pens, &Pick::FillPen(h.pen)),
            self.check_box("Cross: fill a second time at 90°", Flag::Cross),
            self.num("Distance to edge", Num::HatchEdge, "mm"),
            self.num("Shorter at the start", Num::HatchStart, "mm"),
            self.num("Shorter at the end", Num::HatchEnds, "mm"),
            self.num("Turn each pass", Num::HatchTurn, "°"),
            self.num("Repeat", Num::HatchLoops, "times"),
            self.check_box("Mark the outline too", Flag::Outline),
        ]);
        if e.hatch.mark_outline {
            rows.push(self.check_box("Outline before the fill", Flag::OutlineFirst));
        }
        rows
    }

    // ------------------------------------------------------------ bottom

    fn bottom(&self) -> El<'_> {
        let (state, color) = match self.state {
            State::Disconnected => ("Not connected", MUTED),
            State::Connecting => ("Connecting", AMBER),
            State::Idle => ("Ready", GREEN),
            State::Light => ("Red light on", RED),
            State::Waiting => ("Waiting for the footswitch", AMBER),
            State::Marking if self.laser.is_pausing() => ("Pausing after these lines", AMBER),
            State::Marking => ("Marking", RED),
            State::Paused => ("Paused, laser off", AMBER),
            State::Turning => ("Rotary turns", RED),
        };
        let connected = self.state.is_connected();
        let what = if self.settings.simulate { tr("Simulator, no laser").to_owned() } else { format!("{}, {} mm", source_name(self.settings.source), fields::show(self.settings.field_size)) };
        let connect = button(text(tr(if connected { "Disconnect" } else { "Connect" })).size(13).font(BOLD)).padding([7, 14]);
        let connect = if connected { connect.style(outlined) } else { connect.style(filled(BLUE)) };
        let machine = container(column![
            row![container(space()).width(10).height(10).style(dot(color)), text(tr(state)).size(14).font(BOLD).color(color)].spacing(7).align_y(Alignment::Center),
            text(what).size(12).color(MUTED),
            connect.on_press_maybe((self.state != State::Connecting && !self.state.is_busy()).then_some(Message::Do(Do::Connect))),
        ].spacing(7)).padding(11).width(214).style(card(Color::WHITE));

        let big = |i: Icon, name, key, color: Color, d: Do, on: bool, active: bool| {
            let inside = column![icon(i, 30.0), text(tr(name)).size(14).font(BOLD), text(key).size(11)].align_x(Alignment::Center).spacing(3);
            button(center(inside)).width(108).height(98).style(tile(color, active)).on_press_maybe(on.then_some(Message::Do(d)))
        };
        let ready = matches!(self.state, State::Idle | State::Light);
        // while the laser marks, the same button lets it rest and go on
        let (sign, name, key, go) = match self.state {
            State::Marking if self.laser.is_pausing() => (Icon::mark, "Do not pause", "F7", Some(Do::Pause)),
            State::Marking => (Icon::pause, "Pause", "F7", Some(Do::Pause)),
            State::Paused => (Icon::mark, "Continue", "F7", Some(Do::Pause)),
            _ => (Icon::mark, "Mark", "F2", ready.then_some(Do::Mark)),
        };
        let mark = column![icon(sign, 30.0), text(tr(name)).size(14).font(BOLD).center(), text(key).size(11)].align_x(Alignment::Center).spacing(3);
        let mark_color = if key == "F7" { AMBER } else { BLUE };
        let tiles = row![
            big(Icon::red, "Red light", "F1", RED, Do::Light, ready, self.state == State::Light),
            button(center(mark)).width(108).height(98).style(filled(mark_color)).on_press_maybe(go.map(Message::Do)),
            big(Icon::stop, "Stop", "F4", RED, Do::Stop, true, self.state.is_busy()),
        ].spacing(8);

        let options = container(column![
            row![label("Marks"), self.number_box(Num::Copies), label("Pause, s"), self.number_box(Num::Pause)].spacing(8).align_y(Alignment::Center),
            row![self.check_box("Without end", Flag::Continuous), self.check_box("Selection only", Flag::SelectedOnly)].spacing(12),
            row![self.check_box("Start with the footswitch", Flag::Footswitch)],
        ].spacing(8)).padding(11).style(card(Color::WHITE));

        let mut log = Column::new().spacing(2);
        for (i, (bad, line)) in self.log.iter().take(30).enumerate() {
            log = log.push(text(line).size(12).color(if *bad { RED } else if i == 0 { INK } else { MUTED }));
        }
        let far = if matches!(self.state, State::Marking | State::Paused) {
            let left = format!("{} {}", tr("time left"), crate::preview::clock(self.left));
            match self.batch {
                (done, 0) => format!("{} {}   ·   {left}", tr("mark"), done + 1),
                (done, all) if all > 1 => format!("{} {} {} {all}   ·   {left}", tr("mark"), (done + 1).min(all), tr("of")),
                _ => left,
            }
        } else {
            self.estimate.clone()
        };
        let far_color = if self.state == State::Marking { INK } else { MUTED };
        let work = column![
            row![label("Finished marks"), self.number_box(Num::Count), space::horizontal(), text(far).size(12).color(far_color)].spacing(8).align_y(Alignment::Center),
            progress_bar(0.0..=1.0, self.progress).girth(7),
            scrollable(container(log).width(Length::Fill)).height(Length::Fill),
        ].spacing(7);
        let work = container(work).padding(11).width(Length::Fill).height(116).style(card(Color::WHITE));
        container(row![machine, tiles, options, work].spacing(10).align_y(Alignment::Center)).padding(10).width(Length::Fill).style(panel).into()
    }

    // ------------------------------------------------------------ windows on top

    fn modal_box<'a>(&'a self, m: &'a Modal) -> El<'a> {
        let press = |name, d, main| {
            let b = button(text(tr(name)).size(13).font(BOLD)).padding([8, 18]).on_press(Message::Do(d));
            if main { b.style(filled(BLUE)) } else { b.style(outlined) }
        };
        let simple = |title: &'a str, color: Color, words: &'a str, buttons: Row<'a, Message>| {
            let inside = column![
                text(tr(title)).size(18).font(BOLD).color(color),
                scrollable(text(words).size(14)).height(Length::Shrink),
                row![space::horizontal(), buttons.spacing(8)],
            ].spacing(16);
            container(inside).padding(22).width(480).max_height(520).style(dialog).into()
        };
        match m {
            Modal::Templates => self.templates_box(),
            Modal::Jig => self.jig_box(),
            Modal::Calibrate => self.calibration_box(),
            Modal::Inbox => self.inbox_box(),
            Modal::Grid => self.grid_box(),
            Modal::Commands => self.commands_box(),
            Modal::Help => self.help_box(),
            Modal::About => self.about_box(),
            Modal::Small(s) => self.small_box(*s),
            Modal::Camera => self.camera_box(),
            Modal::Parts => self.parts_box(),
            Modal::Unsaved => self.unsaved_box(),
            Modal::Preview => self.preview_box(),
            Modal::History => self.history_box(),
            Modal::Sure(what) => self.sure_box(what),
            Modal::Note(s) => simple("LaserDesk", INK, s, row![press("OK", Do::Close, true)]),
            Modal::Save(_) => simple("Save the changes?", INK, tr("The project has changes that are not saved yet. The number of finished marks is saved with it, so serial numbers do not repeat."),
                row![press("Cancel", Do::Close, false), press("Do not save", Do::Discard, false), press("Save", Do::SaveFirst, true)]),
            Modal::Danger(s) => {
                let inside = column![
                    text(tr("Switch the laser off now")).size(22).font(BOLD).color(RED),
                    text(tr("Press the emergency stop, or turn the key or the power of the laser off. LaserDesk cannot stop it any more.")).size(15),
                    text(s).size(13).color(MUTED),
                    row![space::horizontal(), button(text(tr("The laser is off")).size(13).font(BOLD)).padding([9, 18]).style(filled(RED)).on_press(Message::Do(Do::Close))],
                ].spacing(16);
                container(inside).padding(26).width(520).style(|t| container::Style { border: iced::Border { width: 3.0, ..edge(RED, 12.0) }, ..dialog(t) }).into()
            }
            Modal::Machine => self.machine_box(press("Cancel", Do::Close, false).into(), press("Save", Do::SaveMachine, true).into()),
        }
    }

    fn machine_box<'a>(&'a self, cancel: El<'a>, save: El<'a>) -> El<'a> {
        let s = &self.draft;
        let kinds = [Source::Fiber, Source::Co2, Source::Uv].map(|s| Item(source_name(s).into(), Pick::Source(s)));
        let ways = [("bbox", "Frame around everything"), ("outline", "Outline of the objects")].map(|(m, n)| Item(tr(n).into(), Pick::LightMode(m.into())));
        let mut laser = vec![
            self.check_box("Simulator: try LaserDesk without a laser", Flag::Simulate),
            self.list("Laser type", kinds.into(), &Pick::Source(s.source)),
        ];
        if s.source == Source::Fiber {
            laser.push(self.check_box("MOPA (adjustable pulse width)", Flag::Mopa));
            laser.push(self.num("Warm-up", Num::OpenMo, "ms"));
        }
        laser.push(self.num("Laser line width", Num::LineWidth, "mm, 0 = off"));
        laser.push(self.words_box("Only board no.", &s.serial_lock, Txt::SerialLock));
        let field = vec![
            self.num("Field size", Num::Field, "mm, as in EZCAD"),
            self.field_sizes(),
            self.num("Lens can mark", Num::Lens, "mm, 0 = all"),
            self.words_box("Lens file (.cor)", &s.correction_file, Txt::LensFile),
            self.num("Move X", Num::OffsetX, "mm"),
            self.num("Move Y", Num::OffsetY, "mm"),
            self.num("Turn", Num::Rotate, "°"),
            self.num("Scale X", Num::ScaleX, "%"),
            self.num("Scale Y", Num::ScaleY, "%"),
            row![self.check_box("Mirror X", Flag::FlipX), self.check_box("Mirror Y", Flag::FlipY), self.check_box("Swap X and Y", Flag::SwapXy)].spacing(12).into(),
        ];
        let light = vec![
            self.list("Shows", ways.into(), &Pick::LightMode(s.light_mode.clone())),
            self.num("Speed", Num::LightSpeed, "mm/s"),
            self.num("Move X", Num::LightX, "mm"),
            self.num("Move Y", Num::LightY, "mm"),
            self.num("Output pin", Num::LightPin, "0 to 15"),
        ];
        let other = vec![
            self.num("Travel speed", Num::Travel, "mm/s"),
            self.check_box("Shortest way between lines", Flag::Optimize),
            self.num("Footswitch pin", Num::FootPin, "0 to 15"),
            self.check_box("Footswitch closes to ground", Flag::FootLow),
        ];
        let mut rotary = vec![self.check_box("Use the rotary", Flag::Rotary)];
        if s.rotary_enabled {
            rotary.extend(self.rotary_rows());
        }
        let (pictures, advanced) = self.machine_more();
        let left = column![section("Laser", laser), section("Field", field), pictures].spacing(10).width(Length::Fill);
        let right = column![section("Rotary (rings, cups, pipes)", rotary), section("Red light", light), section("Other", other), advanced].spacing(10).width(Length::Fill);
        let problem = self.log.front().filter(|l| l.0).map_or("", |l| l.1.as_str());
        let inside = column![
            text(tr("Machine settings")).size(18).font(BOLD),
            scrollable(container(row![left, right].spacing(10)).padding(Padding::ZERO.right(12))).height(Length::Fill),
            row![text(problem).size(12).color(RED).width(Length::Fill), cancel, save].spacing(8).align_y(Alignment::Center),
        ].spacing(14);
        container(inside).padding(20).width(760).height(640).style(dialog).into()
    }
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Fiber => "Fiber",
        Source::Co2 => "CO2",
        Source::Uv => "UV",
    }
}

fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Text(_) => "Text",
        Kind::Barcode(_) => "Code",
        Kind::Image(_) => "Picture",
        Kind::Rect(_) => "Rectangle",
        Kind::Ellipse(_) => "Ellipse",
        Kind::Polygon(_) => "Polygon",
        Kind::Spiral(_) => "Spiral",
        Kind::Group(_) => "Group",
        Kind::Path(_) => "Line",
        Kind::Point(_) => "Dot",
    }
}

/// The small picture of an object in the list.
fn kind_icon(k: &Kind) -> Icon {
    match k {
        Kind::Text(t) if t.arc_radius > 0.0 => Icon::arctext,
        Kind::Text(_) => Icon::text,
        Kind::Barcode(b) if b.barcode_type == "QR" => Icon::qr,
        Kind::Barcode(b) if barcode::is_2d(&b.barcode_type) => Icon::dm,
        Kind::Barcode(_) => Icon::barcode,
        Kind::Image(_) => Icon::image,
        Kind::Rect(_) => Icon::rect,
        Kind::Ellipse(_) => Icon::ellipse,
        Kind::Polygon(p) if p.star_ratio > 0.0 => Icon::star,
        Kind::Polygon(_) => Icon::polygon,
        Kind::Spiral(_) => Icon::spiral,
        Kind::Group(_) => Icon::grp,
        Kind::Path(_) => Icon::line,
        Kind::Point(_) => Icon::point,
    }
}
