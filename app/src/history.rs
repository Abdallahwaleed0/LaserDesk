//! The window with everything that was marked, to look up a number or to use good values again.

use crate::fields::Txt;
use crate::theme::*;
use crate::tr::tr;
use crate::view::{BOLD, El};
use crate::{App, Do, Message, Modal};
use iced::widget::{Column, button, column, container, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Length, Padding, Task};
use laserdesk_core::history::{self, Record};
use std::path::PathBuf;

/// Rows shown at once; the search finds the older ones.
const ROWS: usize = 200;

#[derive(Debug, Clone)]
pub enum Hist {
    Open,
    Choose(usize),
    /// Bring the pens of the chosen mark into the open project.
    UsePens,
    OpenProject,
    Export,
    ExportTo(Option<PathBuf>),
}

#[derive(Default)]
pub struct History {
    pub all: Vec<Record>,
    pub chosen: Option<usize>,
    pub find: String,
}

impl App {
    pub fn history(&mut self, m: Hist) -> Task<Message> {
        match m {
            Hist::Open => {
                self.history.all = history::load();
                self.history.chosen = (!self.history.all.is_empty()).then_some(0);
                self.history.find.clear();
                self.modal = Some(Modal::History);
            }
            Hist::Choose(i) => self.history.chosen = Some(i),
            Hist::UsePens => {
                let Some(r) = self.history.chosen.and_then(|i| self.history.all.get(i)).cloned() else { return Task::none() };
                self.editor.edit("", |d| for (i, pen) in &r.pens {
                    if let Some(p) = d.pens.get_mut(*i) {
                        p.clone_from(pen);
                    }
                });
                self.modal = None;
                let pens: Vec<String> = r.pens.keys().map(ToString::to_string).collect();
                self.say(false, format!("{} {} ({})", tr("These pens have the values of that mark again:"), pens.join(", "), tr("Ctrl+Z to undo")));
            }
            Hist::OpenProject => {
                let path = self.history.chosen.and_then(|i| self.history.all.get(i)).and_then(|r| r.path.clone());
                if let Some(p) = path {
                    return self.act_open(p);
                }
            }
            Hist::Export => {
                // a file window takes the keyboard, and F4 has to stop the laser at any time
                if self.state.is_busy() {
                    self.say(true, tr("Stop the laser first (F4)"));
                    return Task::none();
                }
                self.dialog = true;
                let d = rfd::AsyncFileDialog::new().add_filter(tr("Table for Excel"), &["csv"]).set_file_name(format!("LaserDesk {}.csv", laserdesk_core::backup::today())).save_file();
                return Task::perform(d, |f| Message::History(Hist::ExportTo(f.map(|f| f.path().into()))));
            }
            Hist::ExportTo(path) => {
                self.dialog = false;
                if let Some(mut p) = path {
                    if p.extension().is_none() {
                        p.set_extension("csv");
                    }
                    let shown: Vec<Record> = self.history.all.iter().filter(|r| r.fits(&self.history.find)).cloned().collect();
                    let r = std::fs::write(&p, history::csv(&shown)).map_err(|e| laserdesk_core::Error(format!("{} could not be saved: {e}", p.display())));
                    if self.check(r).is_some() {
                        self.say(false, format!("{} {}", tr("Saved"), p.display()));
                    }
                }
            }
        }
        Task::none()
    }

    pub fn history_box(&self) -> El<'_> {
        let h = &self.history;
        let press = |name: &'static str, m: Option<Hist>| button(text(tr(name)).size(13).font(BOLD)).padding([8, 14]).style(outlined).on_press_maybe(m.map(Message::History));
        let mut list = Column::new().spacing(1);
        let mut fitting = 0;
        for (i, r) in h.all.iter().enumerate().filter(|(_, r)| r.fits(&h.find)) {
            fitting += 1;
            if fitting > ROWS {
                continue;
            }
            let project = if r.project.is_empty() { tr("New project").to_owned() } else { r.project.clone() };
            let words = if r.words.is_empty() { project.clone() } else { r.words.join("  ") };
            let below = format!("{}   {} {}", project, tr("mark"), r.number);
            let line = row![
                text(r.when.get(..16).unwrap_or(&r.when).to_owned()).size(12).color(MUTED).width(108),
                column![text(words).size(13).wrapping(text::Wrapping::None), text(below).size(11).color(MUTED).wrapping(text::Wrapping::None)].spacing(1).width(Length::Fill),
            ].spacing(8).align_y(Alignment::Center);
            list = list.push(button(line).padding([5, 8]).width(Length::Fill).clip(true).style(flat(h.chosen == Some(i))).on_press(Message::History(Hist::Choose(i))));
        }
        if fitting == 0 {
            list = list.push(container(text(tr("No marks found. Every finished mark is written down here.")).size(12).color(MUTED)).padding(8));
        } else if fitting > ROWS {
            list = list.push(container(text(format!("{} {}", tr("Older marks that are not shown. Search to find them:"), fitting - ROWS)).size(12).color(MUTED)).padding(8));
        }
        let mut side = Column::new().spacing(8);
        let chosen = h.chosen.and_then(|i| h.all.get(i)).filter(|r| r.fits(&h.find));
        if let Some(r) = chosen {
            side = side.push(text(if r.project.is_empty() { tr("New project") } else { &r.project }).size(15).font(BOLD));
            side = side.push(text(format!("{}   {} {}   {:.1} s", r.when, tr("mark"), r.number, r.seconds)).size(12).color(MUTED));
            if r.simulated {
                side = side.push(text(tr("Made with the simulator, without a laser.")).size(12).color(AMBER));
            }
            for w in &r.words {
                side = side.push(text(w).size(13));
            }
            for (i, p) in &r.pens {
                let [red, green, blue] = p.rgb();
                let show = crate::fields::show;
                let mut values = format!("{} mm/s   {} %   {} kHz   ×{}", show(p.speed), show(p.power), show(p.frequency), p.loop_count);
                if p.pulse_width > 0.0 {
                    values += &format!("   {} ns", show(p.pulse_width));
                }
                side = side.push(container(row![
                    container(space()).width(12).height(12).style(dot(Color::from_rgb8(red, green, blue))),
                    column![text(format!("{i}: {}", p.name)).size(12).font(BOLD), text(values).size(12)].spacing(2),
                ].spacing(8).align_y(Alignment::Center)).padding(8).width(Length::Fill).style(card(Color::WHITE)));
            }
        }
        let find = text_input(tr("Search a serial number, a project or a date"), &h.find).size(13).padding([7, 10]).style(input(false)).on_input(|s| Message::Text(Txt::History, s));
        let some = chosen.is_some();
        let inside = column![
            text(tr("Job history")).size(18).font(BOLD),
            find,
            row![
                scrollable(container(list).padding(Padding::ZERO.right(12))).width(Length::FillPortion(5)).height(Length::Fill),
                scrollable(container(side).padding(Padding::ZERO.right(12))).width(Length::FillPortion(4)).height(Length::Fill),
            ].spacing(14).height(Length::Fill),
            row![
                press("Use these pen values", some.then_some(Hist::UsePens)),
                press("Open the project", chosen.and_then(|r| r.path.as_ref()).map(|_| Hist::OpenProject)),
                press("Table for Excel", (fitting > 0).then_some(Hist::Export)),
                space::horizontal(),
                button(text(tr("Close")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close)),
            ].spacing(8),
        ].spacing(12);
        container(inside).padding(20).width(840).height(600).style(dialog).into()
    }
}
