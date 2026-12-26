//! The ribbon at the top: tabs with the commands, and the settings of what is selected.

use super::*;
use iced::widget::column;
use crate::extra::{Extra, INLINE, Ribbon, Small, WORDS, own_tab};
use iced::widget::scrollable::{Direction, Scrollbar};

/// Height of the buttons and boxes of one tab.
const TALL: f32 = 92.0;

fn x(e: Extra) -> Option<Message> {
    Some(Message::Extra(e))
}

fn d(v: Do) -> Option<Message> {
    Some(Message::Do(v))
}

fn m(v: More) -> Option<Message> {
    Some(Message::More(v))
}

fn t(v: Tool) -> Option<Message> {
    Some(Message::Tool(v))
}

/// Closes a small window, then does `then`.
fn after(then: Message) -> Option<Message> {
    x(Extra::CloseAnd(Box::new(then)))
}

/// Large button: picture above the name.
fn big<'a>(i: Icon, name: &'a str, tip: &'a str, on: Option<Message>, chosen: bool) -> El<'a> {
    let inside = column![icon(i, 28.0), text(tr(name)).size(12).center()].align_x(Alignment::Center).spacing(5);
    hint(button(inside).padding([7, 9]).style(flat(chosen)).on_press_maybe(on), tip)
}

/// Small button: picture before the name.
fn line<'a>(i: Icon, name: impl text::IntoFragment<'a>, tip: &'a str, on: Option<Message>, chosen: bool) -> El<'a> {
    let inside = row![icon(i, 16.0), text(name).size(12)].spacing(6).align_y(Alignment::Center);
    hint(button(inside).padding([4, 7]).style(flat(chosen)).on_press_maybe(on), tip)
}

fn lines<'a>(items: Vec<El<'a>>) -> El<'a> {
    Column::with_children(items).spacing(1).into()
}

fn group<'a>(title: &'a str, inside: Vec<El<'a>>) -> El<'a> {
    let body = container(Row::with_children(inside).spacing(4).align_y(Alignment::Center)).height(TALL).align_y(Alignment::Center);
    let edge = container(rule::vertical(1).style(|_| rule::Style { color: LINE, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true })).height(TALL + 14.0);
    row![column![body, text(tr(title)).size(11).color(MUTED)].align_x(Alignment::Center).spacing(2), edge].spacing(10).into()
}

/// A name and its box, with a small picture that explains the box.
fn pictured<'a>(i: Icon, name: &'a str, wide: f32, inside: impl Into<El<'a>>) -> El<'a> {
    row![icon(i, 15.0), container(label(name)).width(wide), inside.into()].spacing(5).align_y(Alignment::Center).into()
}

fn tab_look(on: bool, own: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut s = flat(on)(theme, status);
        if own && !on {
            s.text_color = BLUE;
        }
        s
    }
}

impl App {
    pub(super) fn ribbon(&self) -> El<'_> {
        let now = self.ribbon_tab();
        let tab = |r: Ribbon, name: &'static str| -> El<'_> {
            let on = now == r;
            button(text(tr(name)).size(14).font(if on { BOLD } else { Font::with_name("Inter") })).padding([5, 11]).style(tab_look(on, r == Ribbon::Object))
                .on_press(Message::Extra(Extra::Ribbon(r))).into()
        };
        let file = button(text(tr("File")).size(14).font(BOLD)).padding([6, 18]).style(filled(BLUE)).on_press(Message::Extra(Extra::Ribbon(Ribbon::File)));
        let mut tabs = row![
            file,
            small(Icon::save, "Save (Ctrl+S)", Some(Do::Save)),
            small(Icon::undo, "Undo (Ctrl+Z)", self.editor.can_undo().then_some(Do::Undo)),
            small(Icon::redo, "Redo (Ctrl+Y)", self.editor.can_redo().then_some(Do::Redo)),
            tab(Ribbon::Home, "Home"), tab(Ribbon::Draw, "Draw"), tab(Ribbon::Modify, "Modify"), tab(Ribbon::Laser, "Laser"), tab(Ribbon::View, "View"),
        ].spacing(3).align_y(Alignment::Center);
        if let Some(e) = self.shown() {
            let name = if self.editor.selected.len() > 1 { "Selection" } else { own_tab(&e.kind) };
            tabs = tabs.push(tab(Ribbon::Object, name));
        }
        let find = row![icon(Icon::search, 16.0), text(tr("Search commands, objects and tags   (Alt+Q)")).size(13).color(MUTED)].spacing(10).align_y(Alignment::Center);
        let find = button(find).padding([7, 14]).width(430).style(|_, _| button::Style { background: Some(SOFT.into()), border: edge(LINE, 9.0), text_color: MUTED, ..Default::default() })
            .on_press(Message::Extra(Extra::Commands));
        let menu = hint(button(icon(Icon::menu, 18.0)).padding(5).style(flat(false)).on_press(Message::Extra(Extra::Commands)), "Every command in one list");
        let head = row![tabs, space::horizontal(), find, space::horizontal(), menu].spacing(8).align_y(Alignment::Center);
        let groups = match now {
            Ribbon::File => self.file_tab(),
            Ribbon::Home => self.home_tab(),
            Ribbon::Draw => self.draw_tab(),
            Ribbon::Modify => self.modify_tab(),
            Ribbon::Laser => self.laser_tab(),
            Ribbon::View => self.view_tab(),
            Ribbon::Object => self.object_tab(),
        };
        let page = scrollable(container(Row::with_children(groups).spacing(8)).padding(Padding::ZERO.bottom(4)))
            .direction(Direction::Horizontal(Scrollbar::new().width(4).scroller_width(4)))
            .id(crate::extra::RIBBON)
            .width(Length::Fill);
        // on a narrow window the arrows bring the rest of a long tab into view
        let arrow = |name: &'static str, by: f32| button(text(name).size(16)).padding([30, 5]).style(flat(false)).on_press(Message::Extra(Extra::Slide(by)));
        let page = row![page, arrow("‹", -320.0), arrow("›", 320.0)].align_y(Alignment::Center);
        container(column![head, page].spacing(6)).padding(Padding { top: 6.0, right: 10.0, bottom: 2.0, left: 10.0 }).width(Length::Fill).style(panel).into()
    }

    /// The tab that is shown: the one of the selection only while something is selected.
    fn ribbon_tab(&self) -> Ribbon {
        if self.extra.ribbon == Ribbon::Object && self.editor.selected.is_empty() { self.extra.ribbon_before } else { self.extra.ribbon }
    }

    fn file_tab(&self) -> Vec<El<'_>> {
        vec![
            group("Project", vec![
                big(Icon::new, "New", "New project (Ctrl+N)", d(Do::New), false),
                big(Icon::open, "Open", "Open a project or an EZCAD file (Ctrl+O)", d(Do::Open), false),
                big(Icon::save, "Save", "Save (Ctrl+S)", d(Do::Save), false),
                big(Icon::save, "Save as", "Save under another name (Ctrl+Shift+S)", d(Do::SaveAs), false),
            ]),
            group("Recent projects", self.recent_list()),
            group("Bring in", vec![
                big(Icon::imp, "Import", "Add a drawing or picture: SVG, DXF, PLT, AI, EZCAD (.ezd), PNG, JPG, BMP (Ctrl+I)", d(Do::Import), false),
                big(Icon::dxf, "Convert\nEZCAD files", "Turn many .ezd files into LaserDesk projects", x(Extra::Convert), false),
                big(Icon::f_font, "Add font", "Use a font file that is not installed on this PC", d(Do::AddFont), false),
            ]),
            group("Send out", vec![
                big(Icon::export, "Export\nSVG", "The laser lines as an SVG drawing", x(Extra::Export(false)), false),
                big(Icon::image, "Export\nPNG", "A picture of the job", x(Extra::Export(true)), false),
            ]),
            group("Templates", vec![big(Icon::template, "Templates", "Designs that are filled with values, by hand or by your website", m(More::Templates), false)]),
            group("Settings", vec![
                big(Icon::export, "Backup", "Save all settings, presets, jigs and templates in one file", x(Extra::Backup(true)), false),
                big(Icon::imp, "Restore", "Bring the settings back from a backup file, also on another PC", x(Extra::Backup(false)), false),
            ]),
            group("Help", vec![
                big(Icon::info, "Variables\nin text", "Serial numbers, dates and the other things a text can hold", x(Extra::Help), false),
                big(Icon::info, "About", "", x(Extra::About), false),
            ]),
        ]
    }

    fn home_tab(&self) -> Vec<El<'_>> {
        let sel = !self.editor.selected.is_empty();
        let many = self.editor.selected.len() > 1;
        let grouped = self.shown().is_some_and(|e| matches!(e.kind, Kind::Group(_)));
        let some = |v: Do, on: bool| on.then_some(Message::Do(v));
        let align = |i: Icon, name: &'static str, v: Do| line(i, tr(name), if many { "Line up with each other" } else { "Line up with the field" }, some(v, sel), false);
        vec![
            group("Clipboard", vec![
                big(Icon::paste, "Paste", "Paste (Ctrl+V)", d(Do::Paste), false),
                lines(vec![
                    line(Icon::cut, tr("Cut"), "Cut (Ctrl+X)", some(Do::Cut, sel), false),
                    line(Icon::copy, tr("Copy"), "Copy (Ctrl+C)", some(Do::Copy, sel), false),
                    line(Icon::copy, tr("Duplicate"), "Duplicate (Ctrl+D)", some(Do::Duplicate, sel), false),
                ]),
            ]),
            group("Edit", vec![
                lines(vec![
                    line(Icon::undo, tr("Undo"), "Undo (Ctrl+Z)", some(Do::Undo, self.editor.can_undo()), false),
                    line(Icon::redo, tr("Redo"), "Redo (Ctrl+Y)", some(Do::Redo, self.editor.can_redo()), false),
                    line(Icon::trash, tr("Delete"), "Delete (Del)", some(Do::Delete, sel), false),
                ]),
                lines(vec![line(Icon::selall, tr("Select all"), "Select all (Ctrl+A)", d(Do::SelectAll), false)]),
            ]),
            group("Arrange", vec![
                big(Icon::grp, "Group", "Group (Ctrl+G)", some(Do::Group, many), false),
                big(Icon::ungrp, "Ungroup", "Ungroup (Ctrl+U)", some(Do::Ungroup, grouped), false),
                lines(vec![align(Icon::al_left, "Left", Do::Left), align(Icon::al_center, "Middle", Do::Middle), align(Icon::al_right, "Right", Do::Right)]),
                lines(vec![align(Icon::up, "Top", Do::Top), align(Icon::align, "Centre", Do::Level), align(Icon::down, "Bottom", Do::Bottom)]),
                big(Icon::ctr, "Center", "Put the selection in the middle of the field (Ctrl+E)", some(Do::Center, sel), false),
            ]),
            group("Insert", vec![
                big(Icon::imp, "Import", "Add a drawing: SVG, DXF or EZCAD (Ctrl+I)", d(Do::Import), false),
                big(Icon::image, "Image", "Add a picture: PNG, JPG, BMP, TIFF", d(Do::Import), false),
                big(Icon::barcode, "Barcode", "QR code, Data Matrix or barcode (Ctrl+B): click where it goes", t(Tool::Code), self.tool == Tool::Code),
            ]),
            group("Website", vec![
                big(Icon::inbox, "Inbox", "Tags that came from your website or folder (Ctrl+Shift+I)", x(Extra::ShowInbox), false),
                lines(vec![
                    line(Icon::globe, tr("Connection…"), "Where the tags come from: website or folder", m(More::Inbox), false),
                    line(Icon::jig, tr("Fill jig"), "Put the chosen tags into the jig", m(More::FillJig), false),
                    line(Icon::tag, tr("Save template…"), "Designs that are filled with values", m(More::Templates), false),
                ]),
            ]),
        ]
    }

    fn draw_tab(&self) -> Vec<El<'_>> {
        let tool = |v: Tool, i: Icon, name: &'static str, tip: &'static str| big(i, name, tip, t(v), self.tool == v);
        let small_tool = |v: Tool, i: Icon, name: &'static str| line(i, tr(name), "", t(v), self.tool == v);
        let snap = self.desk.cad.snap;
        let guides = self.extra.guides;
        let step = self.extra.angle_step;
        let angle = if step > 0.0 { format!("{} {}°", tr("Angle:"), fields::show(step)) } else { format!("{} {}", tr("Angle:"), tr("free")) };
        vec![
            group("Select", vec![
                tool(Tool::Select, Icon::select, "Select", "Select and move (S)"),
                tool(Tool::Pan, Icon::pan, "Pan", "Move the view (H). The right mouse button does the same"),
            ]),
            group("Lines", vec![
                tool(Tool::Line, Icon::line, "Line", "Line (L): click the corners, type a length, Enter or right-click to end"),
                tool(Tool::Arc, Icon::arc, "Arc", "Arc (A): click its start, a point on it, then its end"),
                tool(Tool::Point, Icon::point, "Point", "Dot"),
            ]),
            group("Shapes", vec![
                tool(Tool::Rect, Icon::rect, "Rectangle", "Rectangle (R). Drag, or click and type width, Tab, height"),
                tool(Tool::Circle, Icon::circle, "Circle", "Circle (C): click the middle, then the edge, or type the radius"),
                tool(Tool::Ellipse, Icon::ellipse, "Ellipse", "Ellipse (E)"),
                lines(vec![small_tool(Tool::Polygon, Icon::polygon, "Polygon"), small_tool(Tool::Star, Icon::star, "Star"), small_tool(Tool::Spiral, Icon::spiral, "Spiral")]),
            ]),
            group("Text & codes", vec![
                tool(Tool::Text, Icon::text, "Text", "Text (T): click on the field and type. Enter = done, Shift+Enter = new line, Esc = cancel"),
                tool(Tool::ArcText, Icon::arctext, "Arc text", "Text on a circle: click and type"),
                tool(Tool::Code, Icon::barcode, "Barcode", "QR code, Data Matrix or barcode (Ctrl+B)"),
            ]),
            group("Snap", vec![
                big(Icon::snap, "Object\nsnap", "Lock onto corners, middles and centres of other objects (F9)", Some(Message::Flag(Flag::Snap, !snap)), snap),
                big(Icon::align, "Smart\nguides", "Line up with the other objects while you drag", Some(Message::Flag(Flag::Guides, !guides)), guides),
                lines(vec![
                    line(Icon::angle, angle, "Angle steps for lines: free, 90°, 45°, 30°, 15° (F8)", x(Extra::AngleStep), step > 0.0),
                    line(Icon::grid, tr("Grid snap…"), "Snap to a grid", x(Extra::Small(Small::GridSnap)), self.desk.cad.grid_snap),
                ]),
            ]),
            group("Measure", vec![tool(Tool::Measure, Icon::measure, "Measure", "Measure (D): click two points")]),
        ]
    }

    fn modify_tab(&self) -> Vec<El<'_>> {
        let sel = !self.editor.selected.is_empty();
        let some = |v: Do| sel.then_some(Message::Do(v));
        let tool = |v: Tool, i: Icon, name: &'static str, tip: &'static str| big(i, name, tip, t(v), self.tool == v);
        vec![
            group("Exact", vec![
                tool(Tool::MoveBy, Icon::moveby, "Move", "Move from a base point (M): click the base point, then click or type the distance"),
                tool(Tool::CopyBy, Icon::copyby, "Copy", "Copy from a base point (O)"),
                tool(Tool::RotateBy, Icon::rotateby, "Rotate", "Turn around a point: click the point, then click or type the angle"),
            ]),
            self.shape_tools(),
            group("Mirror & turn", vec![
                lines(vec![
                    line(Icon::mirror_h, tr("Mirror ↔"), "Mirror left to right", some(Do::MirrorH), false),
                    line(Icon::mirror_v, tr("Mirror ↕"), "Mirror top to bottom", some(Do::MirrorV), false),
                ]),
                lines(vec![
                    line(Icon::rot_l, tr("Turn 90° left"), "Ctrl+[", some(Do::TurnLeft), false),
                    line(Icon::rot_r, tr("Turn 90° right"), "Ctrl+]", some(Do::TurnRight), false),
                ]),
                pictured(Icon::rotateby, "Turn by", 46.0, row![self.number_box(Num::Turn), label("°, then Enter")].spacing(5).align_y(Alignment::Center)),
            ]),
            group("Copies & fill", vec![
                big(Icon::array, "Array", "Copies in columns and rows, with the next serial number on each", x(Extra::Small(Small::Array)), false),
                big(Icon::hatch, "Hatch", "Fill the selection with lines (Ctrl+H)", x(Extra::Small(Small::Fill)), false),
            ]),
        ]
    }

    /// Offset, round corners, to path.
    fn shape_tools(&self) -> El<'_> {
        group("Shape", vec![
            big(Icon::offset, "Offset", "Parallel line outside or inside (F)", x(Extra::Small(Small::Offset)), self.tool == Tool::OffsetSide),
            big(Icon::fillet, "Round\ncorners", "Give the corners a radius", x(Extra::Small(Small::Round)), false),
            big(Icon::line, "To path", "Turn text and shapes into plain lines", m(More::Lines), false),
        ])
    }

    fn laser_tab(&self) -> Vec<El<'_>> {
        let connected = self.state.is_connected();
        let ready = matches!(self.state, State::Idle | State::Light);
        let free = self.state != State::Connecting && !self.state.is_busy();
        vec![
            group("Machine", vec![
                big(Icon::usb, if connected { "Disconnect" } else { "Connect" }, "Connect or disconnect the laser", free.then_some(Message::Do(Do::Connect)), false),
                big(Icon::gear, "Device", "Machine settings: field size, laser type, red light, rotary (F3)", d(Do::Machine), false),
                big(Icon::rot_r, "Rotary", "Rings, cups and pipes: switch the rotary on and set the part (in the machine settings)", d(Do::Machine), self.settings.rotary_enabled),
                big(Icon::calib, "Calibrate", "Get the right size: mark a square, measure it, done", m(More::Calibrate), false),
            ]),
            group("Run", vec![
                big(Icon::red, "Red light", "Show the place of the job with the red light (F1)", ready.then_some(Message::Do(Do::Light)), self.state == State::Light),
                big(Icon::start, "Mark", "Mark the job (F2)", ready.then_some(Message::Do(Do::Mark)), false),
                big(Icon::play, "Preview", "Watch the laser lines on the screen before you mark (Ctrl+P)", (!self.state.is_busy()).then_some(Message::Preview(crate::preview::Prev::Open)), false),
                big(Icon::stop, "Stop", "Stop at once (F4)", d(Do::Stop), false),
                big(Icon::array, "In parts", "A design bigger than the field: mark it part by part and move the workpiece in between", (!self.state.is_busy()).then_some(Message::Part(crate::parts::Part::Open)), false),
            ]),
            group("Batch", vec![
                big(Icon::jig, "Jig", "Several tags in one run", m(More::Jig), false),
                big(Icon::inbox, "Fill jig", "Put the chosen tags into the jig", m(More::FillJig), false),
            ]),
            group("Tools", vec![big(Icon::history, "History", "Every finished mark with its number and pen values", Some(Message::History(crate::history::Hist::Open)), false), lines(vec![
                line(Icon::serial, tr("Serial numbers…"), "First number, step and digits of {serial}", x(Extra::Small(Small::Serial)), false),
                line(Icon::material, tr("Test grid…"), "Squares with rising power and speed, to find the best values for a material", x(Extra::Grid), false),
            ])]),
        ]
    }

    fn view_tab(&self) -> Vec<El<'_>> {
        let sel = !self.editor.selected.is_empty();
        vec![
            group("Zoom", vec![
                big(Icon::field, "Field", "Show the whole field (F5)", d(Do::ZoomField), false),
                big(Icon::eye, "Selection", "Show the selection (F6)", sel.then_some(Message::Do(Do::ZoomSelected)), false),
                big(Icon::zoomsel, "All objects", "Show all objects", d(Do::ZoomAll), false),
            ]),
            group("Show", vec![Column::with_children([
                self.check_box("Hatch", Flag::ShowFill),
                self.check_box("Grid", Flag::ShowGrid),
                self.check_box("Smart guides", Flag::Guides),
            ]).spacing(8).into()]),
            group("Program", vec![Column::with_children([
                self.check_box("Sound when a mark is finished", Flag::Sound),
                self.check_box("Arabic menus  /  القوائم بالعربية", Flag::Arabic),
            ]).spacing(8).into()]),
            group("Camera", vec![
                big(Icon::eye, "Camera", "Camera positioning: see the real part behind the design", Some(Message::Camera(crate::camera::Cam::Open)), self.extra.camera.on),
            ]),
            group("Panels", vec![lines(vec![
                line(Icon::pen, tr("Pens"), "Speed and power of each pen", Some(Message::Tab(Tab::Pens)), self.tab == Tab::Pens),
                line(Icon::inbox, tr("Inbox"), "Tags from your website or folder", Some(Message::Tab(Tab::Inbox)), self.tab == Tab::Inbox),
            ])]),
        ]
    }

    // ------------------------------------------------------------ what is selected

    fn object_tab(&self) -> Vec<El<'_>> {
        let Some(e) = self.shown() else { return vec![] };
        let n = self.editor.selected.len();
        let used = |i: usize| i < 16 || i == e.pen || i == self.edited_pen || self.editor.doc.entities.iter().any(|o| o.pen == i);
        let pens: Vec<_> = self.editor.doc.pens.iter().enumerate().filter(|(i, _)| used(*i)).map(|(i, p)| Item(p.name.clone(), Pick::Pen(i))).collect();
        let name: El<'_> = if n == 1 {
            text_input("", &e.name).size(13).padding([5, 8]).width(112).style(input(false)).on_input(|s| Message::Text(Txt::Name, s)).into()
        } else {
            text(format!("{n} {}", tr("objects"))).size(13).width(112).into()
        };
        let mut all = vec![
            group("Object", vec![
                Column::with_children([pictured(Icon::f_name, "Name", 36.0, name), pictured(Icon::pen, "Pen", 36.0, self.choose(pens, &Pick::Pen(e.pen), 112.0))]).spacing(6).into(),
                big(Icon::hatch, "Hatch", "Fill this object with lines (Ctrl+H)", e.can_hatch().then_some(Message::Extra(Extra::Small(Small::Fill))), e.hatch.enabled),
                big(Icon::ctr, "Center", "Put it in the middle of the field (Ctrl+E)", d(Do::Center), false),
            ]),
            group("Position", vec![
                Column::with_children([pictured(Icon::f_x, "X", 10.0, self.number_wide(Num::X, 70.0)), pictured(Icon::f_y, "Y", 10.0, self.number_wide(Num::Y, 70.0))]).spacing(6).into(),
                Column::with_children([pictured(Icon::f_w, "W", 12.0, self.number_wide(Num::W, 70.0)), pictured(Icon::f_h, "H", 12.0, self.number_wide(Num::H, 70.0))]).spacing(6).into(),
                Column::with_children([self.check_box("Keep proportions", Flag::KeepShape), self.check_box("Locked", Flag::Locked), self.check_box("Hidden", Flag::Hidden)]).spacing(6).into(),
            ]),
        ];
        let problem = self.editor.doc.entities.iter().zip(&self.editor.drawn).find(|(o, _)| o.id == e.id).and_then(|(_, d)| d.error.as_ref());
        if let Some(p) = problem {
            all.push(group("Problem", vec![container(text(p).size(12).color(RED)).width(200).into()]));
        }
        match &e.kind {
            Kind::Text(t) => all.extend(self.text_groups(t)),
            Kind::Path(_) | Kind::Point(_) => {}
            _ => {
                let rows = self.kind_rows(e);
                let mut columns = vec![];
                let mut rows = rows.into_iter().peekable();
                while rows.peek().is_some() {
                    columns.push(container(Column::with_children(rows.by_ref().take(3)).spacing(4)).width(262).into());
                }
                all.push(group(kind_name(&e.kind), columns));
            }
        }
        if !matches!(e.kind, Kind::Text(_) | Kind::Barcode(_) | Kind::Image(_)) {
            all.push(self.shape_tools());
        }
        all
    }

    fn choose<'a>(&self, items: Vec<Item>, now: &Pick, wide: f32) -> El<'a> {
        let chosen = items.iter().find(|i| i.1 == *now).cloned();
        pick_list(items, chosen, |i| Message::Pick(i.1)).text_size(13).padding([5, 8]).width(wide).style(theme::list).into()
    }

    fn text_groups<'a>(&'a self, t: &'a laserdesk_core::text::TextParams) -> Vec<El<'a>> {
        let words = text_editor(&self.words).on_action(Message::Typed).size(14).padding(7).height(TALL - 6.0).id(WORDS);
        let mut fonts_here: Vec<_> = std::iter::once(laserdesk_core::strokefont::NAME.to_owned())
            .chain(fonts().iter().map(laserdesk_core::text::FontInfo::label))
            .map(|f| Item(f.clone(), Pick::Font(f)))
            .collect();
        fonts_here.dedup();
        let side = |i: Icon, a: Align, tip: &'static str| hint(button(icon(i, 18.0)).padding(5).style(flat(t.align == a)).on_press(Message::Pick(Pick::Align(a))), tip);
        let mut font = vec![
            Column::with_children([
                pictured(Icon::f_font, "Font", 40.0, self.choose(fonts_here, &Pick::Font(t.font.clone()), 140.0)),
                pictured(Icon::f_height, "Height", 40.0, row![self.number_wide(Num::TextHeight, 62.0), label("mm")].spacing(5).align_y(Alignment::Center)),
                pictured(Icon::f_widthr, "Width", 40.0, row![self.number_wide(Num::TextWidth, 62.0), label("%")].spacing(5).align_y(Alignment::Center)),
            ]).spacing(4).into(),
            Column::with_children([
                pictured(Icon::f_italic, "Slant", 48.0, row![self.number_wide(Num::Slant, 62.0), label("°")].spacing(5).align_y(Alignment::Center)),
                pictured(Icon::f_spacing, "Spacing", 48.0, row![self.number_wide(Num::LetterGap, 62.0), label("mm")].spacing(5).align_y(Alignment::Center)),
            ]).spacing(4).into(),
        ];
        let missing = missing_letters(&t.text, &t.font);
        if !missing.is_empty() {
            font.push(container(text(format!("{} {missing}", tr("No font on this PC has these letters:"))).size(12).color(RED)).width(150).into());
        }
        let mut arc = vec![pictured(Icon::f_arcr, "Radius", 42.0, row![self.number_wide(Num::RingRadius, 62.0), label("mm")].spacing(5).align_y(Alignment::Center))];
        if t.arc_radius > 0.0 {
            arc.push(pictured(Icon::angle, "Angle", 42.0, row![self.number_wide(Num::RingAngle, 62.0), label("°")].spacing(5).align_y(Alignment::Center)));
            arc.push(self.check_box("Read along the bottom", Flag::RingBottom));
        }
        let tokens: Vec<crate::extra::Token> = laserdesk_core::variable::COMMON.iter().map(|(n, t)| crate::extra::Token(n, t)).collect();
        let variable = pick_list(tokens, None::<crate::extra::Token>, |t| Message::Extra(Extra::Insert(t.1.into()))).placeholder(tr("Variable")).text_size(12).padding([5, 8]).width(118).style(theme::list);
        vec![
            group("Text", vec![if self.extra.inline.is_some() {
                container(label("You are typing on the field.")).width(200).into()
            } else {
                container(words).width(200).into()
            }]),
            group("Font", font),
            group("Paragraph", vec![Column::with_children([
                row![label("Align"), side(Icon::al_left, Align::Left, "Left"), side(Icon::al_center, Align::Center, "Center"), side(Icon::al_right, Align::Right, "Right")].spacing(4).align_y(Alignment::Center).into(),
                pictured(Icon::f_linesp, "Lines", 32.0, row![self.number_wide(Num::LineGap, 62.0), label("x height")].spacing(5).align_y(Alignment::Center)),
            ]).spacing(6).into()]),
            group("Arc", vec![Column::with_children(arc).spacing(4).into()]),
            group("Insert", vec![
                big(Icon::typehere, "Type on\ncanvas", "Type this text on the field. A double click on the text does the same", x(Extra::TypeOnField), self.extra.inline.is_some()),
                Column::with_children([variable.into(), line(Icon::info, tr("Help"), "What the variables mean", x(Extra::Help), false)]).spacing(4).into(),
                big(Icon::f_font, "Add\nfont", "Use a font file that is not installed on this PC", d(Do::AddFont), false),
            ]),
        ]
    }

    // ------------------------------------------------------------ typing on the field

    /// The box for typing a text on the field, just below that text.
    pub(super) fn inline_box(&self) -> Option<El<'_>> {
        let now = self.extra.inline.as_ref()?;
        let i = self.editor.doc.entities.iter().position(|e| e.id == now.id)?;
        let b = self.editor.drawn.get(i).and_then(|d| d.bounds);
        let at = match b {
            Some(b) => self.spot([b.x0, b.y0]),
            None => self.spot(self.editor.doc.entities[i].transform.apply([0.0, 0.0])),
        }
        .unwrap_or(iced::Point::new(60.0, 60.0));
        let rows = self.words.line_count().clamp(1, 6) as f32;
        let words = text_editor(&self.words).on_action(Message::Typed).size(15).padding(7).height(22.0 * rows + 16.0).id(INLINE)
            .key_binding(|press| {
                use iced::keyboard::{Key, key::Named};
                use text_editor::Binding;
                match press.key.as_ref() {
                    Key::Named(Named::Enter) if press.modifiers.shift() => Some(Binding::Enter),
                    Key::Named(Named::Enter) => Some(Binding::Custom(Message::Extra(Extra::InlineDone))),
                    Key::Named(Named::Escape) => Some(Binding::Custom(Message::Extra(Extra::InlineCancel))),
                    _ => Binding::from_key_press(press),
                }
            });
        let note = text(tr("Enter = done   Shift+Enter = new line   Esc = cancel")).size(11).color(MUTED);
        // wide enough for the longest line, so that it does not wrap
        let longest = self.words.text().lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
        let wide = (longest * 9.0 + 60.0).clamp(300.0, 640.0);
        let inside = container(column![words, note].spacing(3)).padding(6).width(wide).style(|_| container::Style {
            background: Some(Color::WHITE.into()),
            border: iced::Border { width: 1.5, ..edge(BLUE, 8.0) },
            ..Default::default()
        });
        let left = at.x.max(8.0);
        let top = (at.y + 10.0).max(8.0);
        Some(container(inside).padding(Padding { top, left, right: 0.0, bottom: 0.0 }).into())
    }

    // ------------------------------------------------------------ small windows

    pub(super) fn small_box(&self, s: Small) -> El<'_> {
        let close = || -> El<'_> { button(text(tr("Close")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close)).into() };
        let go = |name: &'static str, then: Option<Message>| -> El<'_> {
            button(text(tr(name)).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press_maybe(then).into()
        };
        let (title, rows, buttons, tall): (&str, Vec<El<'_>>, Vec<El<'_>>, f32) = match s {
            Small::Fill => {
                let rows = self.shown().map(|e| self.fill_rows(e)).unwrap_or_default();
                ("Fill (hatch)", rows, vec![space::horizontal().into(), go("Done", Some(Message::Do(Do::Close)))], 590.0)
            }
            Small::Trace => {
                let o = &self.extra.trace;
                let set = |change: fn(&mut laserdesk_core::trace::TraceOptions, bool)| {
                    let now = o.clone();
                    move |on: bool| {
                        let mut new = now.clone();
                        change(&mut new, on);
                        Message::Extra(Extra::TraceSet(new))
                    }
                };
                let tick = |name: &'static str, on: bool, change: fn(&mut laserdesk_core::trace::TraceOptions, bool)| -> El<'_> {
                    checkbox(on).label(tr(name)).size(16).text_size(13).style(check).on_toggle(set(change)).into()
                };
                let mut rows = vec![
                    label("The edges between dark and light become clean lines. Best for logos and drawings with clear colours."),
                    tick("Find dark and light by itself", o.threshold.is_none(), |o, on| o.threshold = if on { None } else { Some(128.0) }),
                ];
                if let Some(t) = o.threshold {
                    let now = o.clone();
                    rows.push(row![label("Dark below"), iced::widget::slider(1.0..=255.0, t, move |v| Message::Extra(Extra::TraceSet(laserdesk_core::trace::TraceOptions { threshold: Some(v), ..now.clone() }))), text(format!("{t:.0}")).size(13)].spacing(8).align_y(Alignment::Center).into());
                }
                rows.extend([
                    tick("Outline the light parts instead", o.invert, |o, on| o.invert = on),
                    tick("Smooth lines (corners stay sharp)", o.smooth, |o, on| o.smooth = on),
                    tick("Leave small spots out", o.specks > 0.0, |o, on| o.specks = if on { 12.0 } else { 0.0 }),
                    label("Use Hatch afterwards to fill the outlines."),
                ]);
                ("Picture to outlines", rows, vec![close(), space::horizontal().into(), go("Make outlines", Some(Message::Extra(Extra::Trace)))], 330.0)
            }
            Small::Offset => ("Parallel line (offset)", vec![
                self.num("Distance", Num::OffsetBy, "mm"),
                label("Outside or inside, or click the side of the shape yourself."),
            ], vec![
                close(), space::horizontal().into(),
                go("Click the side", after(Message::Tool(Tool::OffsetSide))),
                go("Inside", after(Message::More(More::Inside))),
                go("Outside", after(Message::More(More::Outside))),
            ], 230.0),
            Small::Round => ("Round corners", vec![self.num("Radius", Num::RoundBy, "mm")],
                vec![close(), space::horizontal().into(), go("Round", after(Message::More(More::Round)))], 200.0),
            Small::Array => {
                let copies = self.desk.cad.columns * self.desk.cad.rows > 1.0;
                let mut rows = vec![self.pair("Columns", Num::Columns, "Rows", Num::Rows), self.pair("Right by", Num::StepX, "Down", Num::StepY)];
                if self.editor.doc.entities.iter().any(|e| self.editor.is_selected(e) && e.uses_mark_count()) {
                    rows.push(self.check_box("Each copy gets the next serial number", Flag::CountOn));
                }
                ("Copies in columns and rows", rows, vec![close(), space::horizontal().into(), go("Make copies", copies.then(|| after(Message::More(More::Array))).flatten())], 270.0)
            }
            Small::Serial => ("Serial numbers", vec![
                label("Write {serial} in a text or a code."),
                self.num("First number", Num::SerialStart, ""),
                self.num("Step", Num::SerialStep, ""),
                self.num("Digits", Num::SerialWidth, "0 = as needed"),
                self.num("Finished marks", Num::Count, ""),
            ], vec![space::horizontal().into(), go("Done", Some(Message::Do(Do::Close)))], 330.0),
            Small::GridSnap => ("Grid snap", vec![
                self.check_box("Snap to the grid", Flag::GridSnap),
                self.num("Grid", Num::Grid, "mm"),
                self.check_box("Snap to other objects (F9)", Flag::Snap),
            ], vec![space::horizontal().into(), go("Done", Some(Message::Do(Do::Close)))], 270.0),
        };
        let page = column![
            text(tr(title)).size(18).font(BOLD),
            scrollable(container(Column::with_children(rows).spacing(8)).padding(Padding::ZERO.right(12)).width(Length::Fill)).height(Length::Fill),
            Row::with_children(buttons).spacing(8).align_y(Alignment::Center),
        ].spacing(14);
        container(page).padding(20).width(440).height(tall).style(dialog).into()
    }
}
