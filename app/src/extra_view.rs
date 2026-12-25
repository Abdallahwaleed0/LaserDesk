//! Screens for what is in `extra`: presets, test grid, the list of commands, help.

use crate::extra::{Extra, commands};
use crate::fields::{self, Flag, Num, Txt};
use crate::theme::*;
use crate::tr::tr;
use crate::view::{BOLD, El, Item, label, row_of, section};
use crate::{App, Do, Message, Pick};
use iced::widget::{Column, button, column, container, pick_list, row, scrollable, space, svg, text, text_input};

/// Who makes LaserDesk, shown in the About window.
pub const DEVELOPER: &str = "Abdallah Waleed";
pub const EMAIL: &str = "abdowaleed50@gmail.com";
pub const PHONE: &str = "+964 781 334 4666";
pub const SOURCE: &str = "github.com/Abdallahwaleed0/LaserDesk";
use iced::{Alignment, Font, Length, Padding};
use laserdesk_core::entity::Entity;
use laserdesk_core::variable;

/// A material preset in the list.
#[derive(Debug, Clone, PartialEq)]
struct Choice(usize, String);

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn press<'a>(name: &'a str, m: Option<Message>) -> El<'a> {
    button(text(tr(name)).size(12)).padding([5, 10]).style(outlined).on_press_maybe(m).into()
}

fn x(e: Extra) -> Option<Message> {
    Some(Message::Extra(e))
}

fn words<'a>(hint: &'a str, value: &'a str, t: Txt) -> iced::widget::TextInput<'a, Message> {
    text_input(tr(hint), value).size(13).padding([5, 8]).style(input(false)).on_input(move |s| Message::Text(t, s))
}

impl App {
    /// Material presets, in the tab with speed and power.
    pub fn preset_rows(&self) -> Vec<El<'_>> {
        let x = &self.extra;
        let items: Vec<Choice> = x.presets.iter().enumerate().map(|(i, p)| Choice(i, if p.builtin { p.name.clone() } else { format!("★ {}", p.name) })).collect();
        let now = items.get(x.preset).cloned();
        let mut rows: Vec<El<'_>> = vec![pick_list(items, now, |c| Message::Extra(Extra::Preset(c.0))).text_size(13).padding([5, 8]).width(Length::Fill).style(list).into()];
        if let Some(p) = x.presets.get(x.preset) {
            let material = if p.material.is_empty() { tr("Any material") } else { p.material.as_str() };
            rows.push(text(format!("{material}: {}", p.summary())).size(12).into());
            let note = if p.note.is_empty() { tr("Your own settings.") } else { p.note.as_str() };
            rows.push(row![crate::view::icon(crate::theme::Icon::bulb, 15.0), text(note).size(12).color(MUTED).width(Length::Fill)].spacing(6).into());
            let pen = self.edited_pen;
            let apply = button(text(format!("{} {pen}", tr("Use for pen"))).size(12).font(BOLD)).padding([6, 11]).style(filled(BLUE)).on_press(Message::Extra(Extra::ApplyPreset));
            let fill = !p.hatch.is_empty() && self.shown().is_some_and(Entity::can_hatch);
            let mut line = row![apply, press("Fill the selection like this", fill.then_some(Message::Extra(Extra::PresetFill)))].spacing(6);
            if !p.builtin {
                line = line.push(press("Delete", self.ask_delete_preset().map(Message::More)));
            }
            rows.push(line.into());
        }
        rows.push(label("Keep the values of this pen as your own preset"));
        rows.push(row![words("Name", &x.preset_name, Txt::PresetName).width(Length::FillPortion(3)), words("Material", &x.preset_material, Txt::PresetMaterial).width(Length::FillPortion(2))].spacing(6).into());
        rows.push(row![space::horizontal(), press("Save as preset", self::x(Extra::SavePreset))].into());
        rows.push(row![label("Find the best values on a scrap piece"), space::horizontal(), press("Test grid", self::x(Extra::Grid))].align_y(Alignment::Center).into());
        rows
    }

    /// The buttons that choose one of the four fills.
    pub fn fill_choice<'a>(&'a self, e: &'a Entity) -> El<'a> {
        let now = fields::fill();
        let mut line = row![container(label("Fill")).width(52)].spacing(4).align_y(Alignment::Center);
        for i in 0..4 {
            let on = e.hatch.sets.get(i).is_some_and(|s| s.enabled);
            let name = text(if on { format!("{} ✓", i + 1) } else { (i + 1).to_string() }).size(12);
            line = line.push(button(name).padding([4, 10]).style(flat(now == i)).on_press(Message::Extra(Extra::Fill(i))));
        }
        line.into()
    }

    pub fn grid_box(&self) -> El<'_> {
        let g = &self.extra.grid;
        let (p, s) = g.values();
        let last = g.first_pen + p.len() * s.len() - 1;
        let pair = |a, b, c, d| -> El<'_> { self.wide(a, b, c, d) };
        let mut rows = vec![
            text(tr("LaserDesk draws small filled squares. Each column has more power, each row more speed. Mark the grid on a scrap piece, pick the square that looks best, and its pen has the right values.")).size(13).into(),
            pair("Power from", Num::GridPowerFrom, "to, %", Num::GridPowerTo),
            pair("Speed from", Num::GridSpeedFrom, "to, mm/s", Num::GridSpeedTo),
            pair("Columns", Num::GridCols, "Rows", Num::GridRows),
            self.num("Frequency", Num::GridFreq, "kHz"),
        ];
        if self.settings.mopa {
            rows.push(self.num("Pulse width", Num::GridPulse, "ns"));
        }
        rows.extend([
            pair("Square", Num::GridCell, "Gap, mm", Num::GridGap),
            pair("Fill lines", Num::GridLine, "Angle, °", Num::GridAngle),
            self.num("First pen", Num::GridFirst, ""),
            self.check_box("Write power and speed next to the squares", Flag::GridLabels),
        ]);
        if g.labels {
            rows.push(pair("Label pen", Num::GridLabelPen, "Height", Num::GridLabelHeight));
        }
        let ok = last < 256;
        let sum = if ok { format!("{} {} × {} = {}. {} {} {} {last}.", tr("Squares:"), p.len(), s.len(), p.len() * s.len(), tr("They use pens"), g.first_pen, tr("to")) } else { tr("Too many squares: the pens end at 255. Use fewer columns or rows, or a lower first pen.").to_owned() };
        rows.push(text(sum).size(12).color(if ok { MUTED } else { RED }).into());
        let buttons = row![
            space::horizontal(),
            button(text(tr("Cancel")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close)),
            button(text(tr("Add the grid")).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press_maybe(ok.then_some(Message::Extra(Extra::BuildGrid))),
        ].spacing(8);
        let inside = column![text(tr("Material test grid")).size(18).font(BOLD), Column::with_children(rows).spacing(8), buttons].spacing(14);
        container(inside).padding(22).width(470).style(dialog).into()
    }

    pub fn commands_box(&self) -> El<'_> {
        let find = self.extra.command.to_lowercase();
        let mut list = Column::new().spacing(1);
        let mut first = None;
        for (i, (name, keys, _)) in commands().into_iter().enumerate() {
            if !find.split_whitespace().all(|w| tr(name).to_lowercase().contains(w)) {
                continue;
            }
            first.get_or_insert(i);
            let line = row![text(tr(name)).size(13).width(Length::Fill), text(keys).size(12).color(MUTED)].spacing(10).align_y(Alignment::Center);
            list = list.push(button(line).padding([6, 10]).width(Length::Fill).style(flat(false)).on_press(Message::Extra(Extra::Run(i))));
        }
        // objects of the project and tags of the inbox are found too
        let fits = |words: &str| !find.trim().is_empty() && find.split_whitespace().all(|w| words.to_lowercase().contains(w));
        let mut first = first.map(|i| Message::Extra(Extra::Run(i)));
        for e in &self.editor.doc.entities {
            let words = match &e.kind {
                laserdesk_core::entity::Kind::Text(t) if t.text.trim() != e.name => format!("{}: {} · {}", tr("Object"), e.name, t.text.replace('\n', " ").chars().take(40).collect::<String>()),
                _ => format!("{}: {}", tr("Object"), e.name),
            };
            if fits(&words) {
                let go = Message::Extra(Extra::Find(e.id.clone()));
                first.get_or_insert(go.clone());
                list = list.push(button(text(words).size(13)).padding([6, 10]).width(Length::Fill).style(flat(false)).on_press(go));
            }
        }
        for t in self.desk.tags.iter().take(500) {
            let words = format!("{}: {} {}", tr("Tag"), t.title, t.id);
            if fits(&words) {
                let go = Message::Extra(Extra::CloseAnd(Box::new(Message::Extra(Extra::FindTag(t.id.clone())))));
                first.get_or_insert(go.clone());
                list = list.push(button(text(words).size(13)).padding([6, 10]).width(Length::Fill).style(flat(false)).on_press(go));
            }
        }
        let mut input = text_input(tr("Type part of a command, an object or a tag, then press Enter"), &self.extra.command).id("command").size(14).padding([7, 10]).style(input(false))
            .on_input(|s| Message::Text(Txt::Command, s));
        if let Some(go) = first {
            input = input.on_submit(go);
        }
        let inside = column![
            row![text(tr("Search")).size(18).font(BOLD), space::horizontal(), text("Alt+Q").size(12).color(MUTED)].align_y(Alignment::Center),
            input,
            scrollable(container(list).padding(Padding::ZERO.right(12))).height(Length::Fill),
            row![space::horizontal(), button(text(tr("Close")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close))],
        ].spacing(12);
        container(inside).padding(20).width(540).height(600).style(dialog).into()
    }

    pub fn help_box(&self) -> El<'_> {
        let inside = column![
            text(tr("Variables in text and codes")).size(18).font(BOLD),
            scrollable(container(text(variable::HELP).size(12).font(Font::MONOSPACE)).padding(Padding::ZERO.right(12))).height(Length::Fill),
            row![space::horizontal(), button(text(tr("OK")).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press(Message::Do(Do::Close))],
        ].spacing(14);
        container(inside).padding(22).width(700).height(560).style(dialog).into()
    }

    pub fn about_box(&self) -> El<'_> {
        let flag = svg(svg::Handle::from_memory(include_bytes!("../assets/iraq.svg").as_slice())).width(44).height(33);
        let line = |name: &'static str, value: &'static str| row![text(tr(name)).size(13).color(MUTED).width(56), text(value).size(14)].spacing(8);
        let maker = column![
            row![flag, column![text(tr("Developed by")).size(12).color(MUTED), text(DEVELOPER).size(18).font(BOLD)].spacing(2)].spacing(12).align_y(Alignment::Center),
            line("Email", EMAIL),
            line("Phone", PHONE),
            line("Source", SOURCE),
        ].spacing(8);
        let inside = column![
            text(format!("LaserDesk {}", env!("CARGO_PKG_VERSION"))).size(20).font(BOLD),
            text(tr("Free, open source laser marking software for galvo lasers with JCZ LMC boards, the boards that EZCAD2 drives. Written in Rust.")).size(14),
            container(maker).padding(14).width(Length::Fill).style(card(iced::Color::WHITE)),
            text(tr("MIT licence. What is known about the LMC board comes from the Balor and MeerK40t projects.")).size(12).color(MUTED),
            row![space::horizontal(), button(text(tr("OK")).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press(Message::Do(Do::Close))],
        ].spacing(14);
        container(inside).padding(22).width(480).style(dialog).into()
    }

    /// Search box and state filter above the tags.
    pub fn tag_filter(&self) -> El<'_> {
        let states = ["All", "New", "Opened", "Marked", "Problem"];
        let now = match self.extra.status.as_str() {
            "new" => "New",
            "opened" => "Opened",
            "marked" => "Marked",
            "error" => "Problem",
            _ => "All",
        };
        let pick = pick_list(states.map(tr), Some(tr(now)), move |s: &str| {
            let at = states.iter().position(|n| tr(n) == s).unwrap_or(0);
            Message::Extra(Extra::Status(["", "new", "opened", "marked", "error"][at].into()))
        }).text_size(12).padding([5, 8]).width(96).style(list);
        row![words("Search the tags", &self.extra.search, Txt::Search).width(Length::Fill), pick].spacing(6).into()
    }

    /// Does the tag pass the search box and the state filter?
    pub fn tag_shown(&self, t: &laserdesk_core::inbox::Item) -> bool {
        let state = match t.status.as_str() {
            s @ ("new" | "opened" | "marked") => s,
            _ => "error",
        };
        let find = self.extra.search.to_lowercase();
        (self.extra.status.is_empty() || self.extra.status == state) && find.split_whitespace().all(|w| t.title.to_lowercase().contains(w) || t.id.to_lowercase().contains(w))
    }

    pub fn machine_more(&self) -> (El<'_>, El<'_>) {
        let pictures = vec![
            self.check_box("Use the real size stored in picture files", Flag::PicRealSize),
            self.num("Without a size: assume", Num::PicFallbackDpi, "DPI"),
            self.num("Mark pictures at", Num::PicDpi, "DPI"),
            self.check_box("Use the DPI of the file when it is higher (up to 4000)", Flag::PicKeepDpi),
        ];
        let w = |a, b, c, d| -> El<'_> { self.wide(a, b, c, d) };
        let advanced = vec![
            text(tr("Values the board gets at start. Change them only when the maker of your machine tells you to.")).size(12).color(MUTED).into(),
            self.num("Board number", Num::BoardNo, "0 = first"),
            w("First pulse", Num::Fpk, "Control", Num::ControlMode),
            w("PWM half", Num::PwmHalf, "PWM width", Num::PwmWidth),
            w("Standby 1", Num::Standby1, "Standby 2", Num::Standby2),
            w("Timing", Num::TimingMode, "Delay", Num::DelayMode),
            self.num("Laser mode", Num::LaserMode, ""),
            w("FPK2 1", Num::Fpk2a, "FPK2 2", Num::Fpk2b),
            w("FPK2 3", Num::Fpk2c, "FPK2 4", Num::Fpk2d),
            w("Fly 1", Num::Fly1, "Fly 2", Num::Fly2),
            w("Fly 3", Num::Fly3, "Fly 4", Num::Fly4),
        ];
        (section("Pictures", pictures), section("Advanced", advanced))
    }

    /// Usual lens sizes, one click each.
    pub fn field_sizes(&self) -> El<'_> {
        let mut line = row![].spacing(4);
        for v in [70.0, 110.0, 150.0, 175.0, 200.0, 300.0] {
            let on = (self.draft.field_size - v).abs() < 1e-9;
            line = line.push(button(text(fields::show(v)).size(11)).padding([3, 7]).style(flat(on)).on_press(Message::Extra(Extra::FieldSize(v))));
        }
        row_of("Usual sizes", line)
    }

    fn wide<'a>(&'a self, a: &'a str, n: Num, b: &'a str, m: Num) -> El<'a> {
        row![container(label(a)).width(84), self.number_box(n), container(label(b)).width(72), self.number_box(m)].spacing(6).align_y(Alignment::Center).into()
    }
}

impl App {
    /// The rotary in the machine window: what turns the part, its shape, and buttons to try a turn.
    pub fn rotary_rows(&self) -> Vec<El<'_>> {
        let s = &self.draft;
        let kinds = [("chuck", "Chuck that grips the part"), ("rollers", "Rollers the part lies on")].map(|(k, n)| Item(tr(n).into(), Pick::RotaryKind(k.into())));
        let shapes = [("cylinder", "Ring or pipe (one diameter)"), ("cone", "Cup (two diameters)")].map(|(k, n)| Item(tr(n).into(), Pick::RotaryShape(k.into())));
        let mut rows = vec![self.list("Rotary", kinds.into(), &Pick::RotaryKind(s.rotary_kind.clone()))];
        if s.rotary_kind == "rollers" {
            rows.push(self.num("Roller diameter", Num::RotaryRoller, "mm"));
        }
        rows.push(self.list("Part", shapes.into(), &Pick::RotaryShape(s.rotary_shape.clone())));
        if s.rotary_cone() {
            rows.extend([
                self.num("Diameter, left end", Num::RotaryDiameter, "mm"),
                self.num("Diameter, right end", Num::RotaryDiameter2, "mm"),
                self.num("Between them", Num::RotaryLength, "mm"),
                label(tr("Measure the cup at two places. Put the middle between them under the centre of the field, and tilt the rotary until the top of the cup is level.")),
            ]);
        } else {
            rows.push(self.num("Part diameter", Num::RotaryDiameter, "mm"));
        }
        rows.extend([
            self.num("One full turn", Num::RotaryPulses, "pulses"),
            self.num("Turn every", Num::RotaryStep, "mm"),
            self.check_box("Design goes once all the way round", Flag::RotaryFill),
            self.check_box("Turn the other way", Flag::RotaryInvert),
        ]);
        // what this means for the project that is open
        let around = std::f64::consts::PI * s.rotary_mean_diameter();
        let height = self.editor.doc.bounds().map_or(0.0, |b| b.height());
        let words = if s.rotary_fill {
            format!("{} {around:.1} mm. {}", tr("The part is this far around:"), tr("The design is stretched to fit it exactly."))
        } else {
            format!("{} {around:.1} mm. {} {height:.1} mm = {:.0}°.", tr("The part is this far around:"), tr("The design is this high:"), if around > 0.0 { height / around * 360.0 } else { 0.0 })
        };
        rows.push(text(words).size(12).color(MUTED).into());
        let idle = self.state == laserdesk_core::laser::runner::State::Idle;
        let turn = |name: &'static str, degrees: f64| button(text(tr(name)).size(13)).padding([5, 10]).style(flat(false)).on_press_maybe(idle.then_some(Message::Extra(Extra::Turn(degrees))));
        rows.push(row![turn("Turn a quarter", 90.0), turn("Turn once round", 360.0), turn("Back to the start", 0.0)].spacing(6).into());
        rows.push(label(tr("The buttons turn the part without the laser, to check the direction and the pulses of one full turn. Connect first.")));
        rows
    }
}
