//! Automatic saving, unsaved work from before, and the projects used last.

use crate::theme::*;
use crate::tools::{More, Sure};
use crate::tr::tr;
use crate::view::{BOLD, El, icon};
use crate::{App, Message, Modal, Then};
use iced::widget::{Column, button, column, container, row, scrollable, space, text};
use iced::{Alignment, Length, Padding, Task};
use laserdesk_core::session::{self, SafetyCopy, Unsaved};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How often changes are written to the safety copy.
pub const EVERY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub enum Sess {
    /// Time to look for changes.
    Tick,
    /// A safety copy of this state was written, or why not.
    Written(u64, Option<String>),
    Recover(usize),
    Later,
    Recent(PathBuf),
}

pub struct Session {
    copy: Option<Arc<SafetyCopy>>,
    /// The state of the project that is in the safety copy.
    written: u64,
    writing: bool,
    on_disk: bool,
    told: bool,
    /// Work that was not saved before LaserDesk ended the last time.
    pub found: Vec<Unsaved>,
    pub later: bool,
    pub recent: Vec<PathBuf>,
}

impl Session {
    pub fn new() -> (Self, Option<String>) {
        let found = session::unsaved();
        let (copy, problem) = match SafetyCopy::new() {
            Ok(c) => (Some(Arc::new(c)), None),
            Err(e) => (None, Some(e.0)),
        };
        (Self { copy, written: 0, writing: false, on_disk: false, told: false, found, later: false, recent: session::recent() }, problem)
    }

    /// The project was saved or thrown away: its safety copy is not needed any more.
    pub fn clear(&mut self, state: u64) {
        if std::mem::take(&mut self.on_disk) && let Some(c) = &self.copy {
            c.clear(state);
        }
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

impl App {
    pub fn session(&mut self, m: Sess) -> Task<Message> {
        match m {
            Sess::Tick => {
                let (state, s) = (self.editor.revision, &mut self.session);
                if s.writing || s.written == state || self.editor.changed && self.editor.doc.entities.is_empty() && self.editor.doc.path.is_none() {
                    return Task::none();
                }
                let Some(copy) = s.copy.clone().filter(|_| self.editor.changed) else { return Task::none() };
                s.writing = true;
                s.on_disk = true;
                let doc = self.editor.doc.clone();
                return Task::perform(async move { copy.save(&doc, state).err().map(|e| e.0) }, move |problem| Message::Session(Sess::Written(state, problem)));
            }
            Sess::Written(state, problem) => {
                self.session.writing = false;
                match problem {
                    None => self.session.written = state,
                    Some(p) => if !std::mem::replace(&mut self.session.told, true) {
                        self.say(true, crate::tr::sentence(&p));
                    },
                }
            }
            Sess::Later => {
                self.session.later = true;
                self.modal = None;
            }
            Sess::Recover(i) => return self.first_save(Then::Recover(i)),
            Sess::Recent(p) => return self.act_open(p),
        }
        Task::none()
    }

    /// Open a project from the list or the history, after asking about changes.
    pub fn act_open(&mut self, path: PathBuf) -> Task<Message> {
        if self.state.is_busy() {
            self.say(true, tr("Stop the laser first (F4)"));
            return Task::none();
        }
        if !path.exists() {
            self.session.recent = session::note_recent(&path, false);
            self.modal = Some(Modal::Note(format!("{}\n\n{}", tr("This project is not there any more. It was moved, renamed or deleted:"), path.display())));
            return Task::none();
        }
        self.modal = None;
        self.first_save(Then::Path(path))
    }

    pub fn note_recent(&mut self, path: &Path) {
        self.session.recent = session::note_recent(path, true);
    }

    /// Offer the work that was not saved, if there is some and nothing else is asked now.
    pub fn offer_unsaved(&mut self) {
        if self.modal.is_none() && !self.session.later && !self.session.found.is_empty() {
            self.modal = Some(Modal::Unsaved);
        }
    }

    pub fn recover(&mut self, i: usize) {
        let Some(u) = self.session.found.get(i).cloned() else { return };
        let doc = u.open();
        let Some(doc) = self.check(doc) else { return };
        self.show_project(doc);
        self.editor.changed = true;
        let state = self.editor.revision;
        // the old copy goes only when the new one is safe
        if let Some(c) = &self.session.copy && c.save(&self.editor.doc, state).is_ok() {
            self.session.on_disk = true;
            self.session.written = state;
            u.delete();
        }
        self.session.found.remove(i);
        self.session.later = true;
        self.modal = None;
        self.say(false, tr("Your work is back. Save it now (Ctrl+S)."));
    }

    pub fn delete_unsaved(&mut self, i: usize) {
        if i < self.session.found.len() {
            self.session.found.remove(i).delete();
        }
        self.offer_unsaved();
    }

    pub fn unsaved_box(&self) -> El<'_> {
        let mut list = Column::new().spacing(6);
        for (i, u) in self.session.found.iter().enumerate() {
            let name = u.path.as_deref().map_or_else(|| tr("New project").to_owned(), file_name);
            let about = format!("{}   ·   {} {}", u.saved, u.objects, tr("objects"));
            let line = row![
                icon(Icon::new, 22.0),
                column![text(name).size(14).font(BOLD), text(about).size(12).color(MUTED)].spacing(2).width(Length::Fill),
                button(text(tr("Delete")).size(12)).padding([6, 11]).style(outlined).on_press(Message::More(More::Ask(Sure::Unsaved(i)))),
                button(text(tr("Open")).size(12).font(BOLD)).padding([6, 14]).style(filled(BLUE)).on_press(Message::Session(Sess::Recover(i))),
            ].spacing(10).align_y(Alignment::Center);
            list = list.push(container(line).padding(10).style(card(iced::Color::WHITE)));
        }
        let inside = column![
            text(tr("Work that was not saved")).size(18).font(BOLD),
            text(tr("LaserDesk ended before this was saved. Open it to go on where you were. Your saved file is not changed until you save.")).size(13),
            scrollable(container(list).padding(Padding::ZERO.right(12))).height(Length::Shrink),
            row![space::horizontal(), button(text(tr("Later")).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Session(Sess::Later))],
        ].spacing(14);
        container(inside).padding(22).width(560).max_height(520).style(dialog).into()
    }

    /// The projects used last, for the File tab.
    pub fn recent_list(&self) -> Vec<El<'_>> {
        if self.session.recent.is_empty() {
            return vec![container(text(tr("Projects you open or save appear here.")).size(12).color(MUTED)).width(150).into()];
        }
        self.session.recent.chunks(3).map(|some| {
            Column::with_children(some.iter().map(|p| {
                let name = file_name(p);
                let short = if name.chars().count() > 24 { format!("{}…", name.chars().take(23).collect::<String>()) } else { name };
                let inside = row![icon(Icon::new, 16.0), text(short).size(12)].spacing(6).align_y(Alignment::Center);
                let b = button(inside).padding([4, 7]).style(flat(false)).on_press(Message::Session(Sess::Recent(p.clone())));
                let tip = container(text(p.display().to_string()).size(12).color(iced::Color::WHITE)).padding([4, 8]).style(|_| container::Style { background: Some(INK.into()), border: edge(INK, 6.0), ..Default::default() });
                iced::widget::tooltip(b, tip, iced::widget::tooltip::Position::Bottom).gap(4).into()
            })).spacing(1).into()
        }).collect()
    }
}

