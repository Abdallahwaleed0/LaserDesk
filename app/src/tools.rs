//! What the CAD tools, templates, jig, inbox and lens calibration do. Their windows are in `panels`.

use crate::canvas::View;
use crate::editor::Tool;
use crate::fields::{Flag, Num, Txt};
use crate::tr::tr;
use crate::{App, Message, Modal, Then, field_bounds};
use iced::{Task, window};
use iced::futures::channel::mpsc::UnboundedSender;
use laserdesk_core::cad::Snap;
use laserdesk_core::calibration::{self, Correction};
use laserdesk_core::document::Document;
use laserdesk_core::entity::Entity;
use laserdesk_core::geometry::Pt;
use laserdesk_core::inbox::{self, Event, InboxSettings, Item, Online, Store, Worker};
use laserdesk_core::jig::Jig;
use laserdesk_core::laser::runner::{MarkOptions, State};
use laserdesk_core::laser::settings::{DeviceSettings, config_dir};
use laserdesk_core::pens::Pen;
use laserdesk_core::{Error, templates};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub enum More {
    // CAD tools
    Outside,
    Inside,
    Round,
    Lines,
    Array,
    // templates
    Templates,
    SaveTemplate,
    PickTemplate(String),
    Field(String, String),
    EditTemplate,
    FillTemplate,
    UsualTemplate,
    // jig
    Jig,
    SaveJig,
    KeepJig,
    LoadJig(String),
    MoveToJig,
    FillJig,
    // inbox
    Arrived(u32, Event),
    Choose(String),
    OpenTag,
    AddTag,
    Check,
    Inbox,
    Mode(String),
    AskFolder(Txt),
    Folder(Txt, Option<PathBuf>),
    Test,
    Tested(Result<String, String>),
    SaveInbox,
    InboxPen(usize),
    // calibration
    Calibrate,
    Back,
    Next,
    TestLight,
    TestMark,
    // deleting
    Ask(Sure),
    Yes,
}

/// What is deleted once the user agrees.
#[derive(Debug, Clone, PartialEq)]
pub enum Sure {
    Tags,
    Template(String),
    /// Save over an existing template.
    Replace(String),
    Jig(String),
    /// One of the user's own material presets.
    Preset(String),
    /// A safety copy of work that was not saved.
    Unsaved(usize),
}

/// Values of the CAD tools.
#[derive(Debug, Clone)]
pub struct Cad {
    pub offset: f64,
    pub radius: f64,
    pub columns: f64,
    pub rows: f64,
    pub dx: f64,
    pub dy: f64,
    pub count_on: bool,
    pub snap: bool,
    pub grid_snap: bool,
    pub grid: f64,
}

impl Default for Cad {
    fn default() -> Self {
        Self { offset: 1.0, radius: 1.0, columns: 2.0, rows: 1.0, dx: 30.0, dy: 20.0, count_on: true, snap: true, grid_snap: false, grid: 1.0 }
    }
}

/// Lens calibration, step by step.
#[derive(Debug, Default)]
pub struct Wizard {
    pub step: usize,
    pub lens: f64,
    pub size: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// Settings and size the square was marked with.
    marked: Option<(DeviceSettings, f64)>,
    pub result: Option<Correction>,
    pub saved: bool,
    pub problem: String,
}

pub const STEPS: usize = 6;

/// A tag on the field and the objects it brought.
#[derive(Debug, Clone)]
pub struct OnField {
    pub id: String,
    objects: BTreeSet<String>,
    marked: bool,
}

/// Name and design of a template, and the values typed for it.
type Chosen = (String, Document, Vec<(String, String)>);

/// Templates, jig and inbox.
pub struct Desk {
    pub cad: Cad,
    pub wizard: Wizard,

    pub jig: Jig,
    pub jig_draft: Jig,
    pub jig_name: String,

    pub template_name: String,
    /// The chosen template with its values.
    pub template: Option<Chosen>,

    pub inbox: InboxSettings,
    pub inbox_draft: InboxSettings,
    /// The settings file could not be read. It is not written over without asking.
    pub inbox_problem: Option<String>,
    pub secret: String,
    pub test: Option<Result<String, String>>,
    pub testing: bool,
    pub online: (Online, String),
    pub tags: Vec<Item>,
    pub chosen: BTreeSet<String>,
    store: Arc<Mutex<Store>>,
    worker: Option<Worker>,
    round: u32,
    send: UnboundedSender<Message>,

    pub on_field: Vec<OnField>,
    /// Tags in the job that runs now.
    marking: Vec<String>,
    /// The project as the tags made it, to see if the user changed something.
    made: Option<(Vec<Entity>, Vec<Pen>)>,
}

impl Desk {
    pub fn new(send: UnboundedSender<Message>) -> (Self, Vec<String>) {
        let mut problems = vec![];
        let (store, p) = Store::open(None);
        problems.extend(p);
        let jig = Jig::load().unwrap_or_else(|e| {
            problems.push(e.0);
            Jig::default()
        });
        let (inbox, inbox_problem) = match InboxSettings::load() {
            Ok(s) => (s, None),
            Err(e) => (InboxSettings::default(), Some(e.0)),
        };
        problems.extend(inbox_problem.clone());
        let mut d = Self {
            cad: Cad::default(),
            wizard: Wizard::default(),
            jig_draft: jig.clone(),
            jig,
            jig_name: String::new(),
            template_name: String::new(),
            template: None,
            inbox_draft: inbox.clone(),
            inbox,
            inbox_problem,
            secret: String::new(),
            test: None,
            testing: false,
            online: (Online::Off, String::new()),
            tags: store.items(),
            chosen: BTreeSet::new(),
            store: Arc::new(Mutex::new(store)),
            worker: None,
            round: 0,
            send,
            on_field: vec![],
            marking: vec![],
            made: None,
        };
        d.start();
        (d, problems)
    }

    pub fn templates(&self) -> PathBuf {
        templates::folder(&self.inbox.templates_dir)
    }

    fn start(&mut self) {
        self.worker = None;
        self.round += 1;
        self.online = (Online::Off, String::new());
        if self.inbox.enabled {
            let (round, send) = (self.round, self.send.clone());
            let secret = self.inbox.secret_name().map(|n| inbox::read_secret(&n)).unwrap_or_default();
            self.worker = Some(Worker::start(self.inbox.clone(), secret, self.store.clone(), move |e| {
                let _ = send.unbounded_send(Message::More(More::Arrived(round, e)));
            }));
        }
    }

    fn read_tags(&mut self) {
        self.tags = inbox::lock(&self.store).items();
        self.chosen.retain(|c| self.tags.iter().any(|t| t.id == *c));
    }

    pub fn new_tags(&self) -> usize {
        self.tags.iter().filter(|t| t.status == "new").count()
    }

    pub fn is_on_field(&self, id: &str) -> bool {
        self.on_field.iter().any(|t| t.id == id)
    }
}

impl App {
    pub fn more(&mut self, m: More) -> Task<Message> {
        let busy = self.state.is_busy();
        let dialog = matches!(m, More::Templates | More::Jig | More::Inbox | More::Calibrate | More::AskFolder(_));
        let changes = matches!(m, More::OpenTag | More::AddTag | More::FillJig | More::EditTemplate | More::FillTemplate);
        // F4 has to stop the laser at any time, and a tag never changes under a running job
        if busy && (dialog || changes) {
            self.say(true, tr("Stop the laser first (F4)"));
            return Task::none();
        }
        match m {
            More::Outside | More::Inside => {
                let d = self.desk.cad.offset;
                let r = self.editor.offset(if matches!(m, More::Outside) { d } else { -d });
                self.check(r);
            }
            More::Round => {
                let r = self.editor.round_corners(self.desk.cad.radius);
                if self.check(r).is_some_and(|left| left > 0) {
                    self.say(true, tr("Text, codes, pictures and round shapes have no corners to round. They stay as they are."));
                }
            }
            More::Lines => {
                let r = self.editor.make_lines();
                if self.check(r).is_some_and(|left| left > 0) {
                    self.say(true, tr("Pictures and lines stay as they are."));
                }
            }
            More::Array => {
                let c = &self.desk.cad;
                let r = self.editor.array(c.columns as u32, c.rows as u32, c.dx, c.dy, c.count_on);
                self.check(r);
            }

            More::Templates => {
                self.desk.template = None;
                self.modal = Some(Modal::Templates);
            }
            More::SaveTemplate => {
                let dir = self.desk.templates();
                let name = self.desk.template_name.clone();
                let known = templates::path(&dir, &name).is_ok_and(|p| p.exists());
                if known {
                    self.modal = Some(Modal::Sure(Sure::Replace(name)));
                } else {
                    self.save_template(name);
                }
            }
            More::PickTemplate(name) => {
                let doc = templates::path(&self.desk.templates(), &name).and_then(|p| Document::load(&p));
                if let Some(d) = self.check(doc) {
                    let fields = d.field_names().into_iter().map(|n| (n, String::new())).collect();
                    self.desk.template = Some((name, d, fields));
                }
            }
            More::Field(name, value) => {
                if let Some(f) = self.desk.template.as_mut().and_then(|t| t.2.iter_mut().find(|f| f.0 == name)) {
                    f.1 = value;
                }
            }
            More::EditTemplate => return self.first_save(Then::Template(false)),
            More::FillTemplate => return self.first_save(Then::Template(true)),
            More::UsualTemplate => {
                if let Some(t) = &self.desk.template {
                    let was = self.desk.inbox.default_template == t.0;
                    self.desk.inbox.default_template = if was { String::new() } else { t.0.clone() };
                    if self.desk.inbox_problem.is_none() {
                        let r = self.desk.inbox.save();
                        self.check(r);
                    }
                }
            }

            More::Jig => {
                self.desk.jig_draft = self.desk.jig.clone();
                self.desk.jig_name = self.desk.jig.name.clone();
                self.modal = Some(Modal::Jig);
            }
            More::SaveJig => {
                self.use_jig();
                self.modal = None;
            }
            More::KeepJig => {
                let r = self.desk.jig_draft.save_as(&self.desk.jig_name);
                if self.check(r).is_some() {
                    self.use_jig();
                }
            }
            More::LoadJig(name) => {
                let j = Jig::load_named(&name);
                if let Some(j) = self.check(j) {
                    self.desk.jig_draft = Jig { show: self.desk.jig_draft.show, ..j };
                    self.desk.jig_name = name;
                }
            }
            More::MoveToJig => {
                self.use_jig();
                let r = self.editor.move_to(&self.desk.jig.slots());
                if self.check(r).is_some() {
                    self.modal = None;
                }
            }
            More::FillJig => return self.first_save(Then::Fill),

            More::Arrived(round, e) => {
                let new = matches!(e, Event::New(_)) && round == self.desk.round;
                self.arrived(round, e);
                if new {
                    // the button in the task bar flashes when another window is in front
                    return window::latest().and_then(|id| window::request_user_attention(id, Some(window::UserAttention::Informational)));
                }
            }
            More::Choose(id) => {
                if self.keys.command() || self.keys.shift() {
                    if !self.desk.chosen.remove(&id) {
                        self.desk.chosen.insert(id);
                    }
                } else {
                    self.desk.chosen = [id].into();
                }
            }
            More::OpenTag => {
                if let Some(id) = self.desk.chosen.first().filter(|_| self.desk.chosen.len() == 1).cloned() {
                    return self.first_save(Then::Tag(id));
                }
            }
            More::AddTag => {
                let mut problems = vec![];
                for t in self.chosen_tags() {
                    if let Err(e) = self.read_tag(&t).and_then(|d| self.put_on_field(&t, d)) {
                        problems.push(format!("\"{}\": {e}", t.title));
                    }
                }
                self.tell(&problems);
            }
            More::Check => if let Some(w) = &self.desk.worker { w.wake() },
            More::Inbox => {
                self.desk.inbox_draft = self.desk.inbox.clone();
                self.read_secret();
                self.desk.test = None;
                self.modal = Some(Modal::Inbox);
            }
            More::Mode(m) => {
                self.desk.inbox_draft.mode = m;
                self.desk.test = None;
                self.read_secret();
            }
            More::InboxPen(p) => self.desk.inbox_draft.pen = p,
            More::AskFolder(t) => {
                self.dialog = true;
                let d = rfd::AsyncFileDialog::new();
                return if t == Txt::Frame {
                    Task::perform(d.add_filter(tr("LaserDesk project"), &["gfm"]).pick_file(), move |f| Message::More(More::Folder(t, f.map(|f| f.path().into()))))
                } else {
                    Task::perform(d.pick_folder(), move |f| Message::More(More::Folder(t, f.map(|f| f.path().into()))))
                };
            }
            More::Folder(t, p) => {
                self.dialog = false;
                if let (Some(p), Some(v)) = (p, crate::fields::inbox_text(&mut self.desk.inbox_draft, t)) {
                    *v = p.to_string_lossy().into_owned();
                }
            }
            More::Test => {
                self.desk.testing = true;
                self.desk.test = None;
                let (s, secret) = (self.desk.inbox_draft.clone(), self.desk.secret.clone());
                return Task::perform(async move { inbox::test(&s, &secret) }, |r| {
                    Message::More(More::Tested(r.map(|(site, n)| format!("{} {site}. {} {n}", tr("It works:"), tr("Tags waiting there:"))).map_err(|e| e.0)))
                });
            }
            More::Tested(r) => {
                self.desk.testing = false;
                self.desk.test = Some(r);
            }
            More::SaveInbox => self.save_inbox(),

            More::Calibrate => {
                let lens = if self.settings.lens_area > 0.0 { self.settings.lens_area } else { self.settings.field_size };
                self.desk.wizard = Wizard { lens, size: calibration::suggested_size(lens), ..Default::default() };
                self.modal = Some(Modal::Calibrate);
            }
            More::Back => {
                self.desk.wizard.step = self.desk.wizard.step.saturating_sub(1);
                self.desk.wizard.problem.clear();
            }
            More::Next => return self.calibrate(),
            More::TestLight | More::TestMark => self.test_square(matches!(m, More::TestMark)),

            More::Ask(what) => self.modal = Some(Modal::Sure(what)),
            More::Yes => {
                let Some(Modal::Sure(what)) = self.modal.take() else { return Task::none() };
                match what {
                    Sure::Tags => {
                        for id in std::mem::take(&mut self.desk.chosen) {
                            let r = inbox::lock(&self.desk.store).remove(&id);
                            self.check(r);
                        }
                        self.desk.read_tags();
                    }
                    Sure::Template(name) => {
                        let r = templates::path(&self.desk.templates(), &name)
                            .and_then(|p| std::fs::remove_file(p).map_err(|e| Error(format!("The template could not be deleted: {e}"))));
                        self.desk.template = None;
                        if self.check(r).is_some() {
                            self.modal = Some(Modal::Templates);
                        }
                    }
                    Sure::Replace(name) => self.save_template(name),
                    Sure::Preset(name) => self.delete_preset(&name),
                    Sure::Unsaved(i) => self.delete_unsaved(i),
                    Sure::Jig(name) => {
                        let r = Jig::delete_named(&name);
                        if self.check(r).is_some() {
                            self.modal = Some(Modal::Jig);
                        }
                    }
                }
            }
        }
        Task::none()
    }

    fn tell(&mut self, problems: &[String]) {
        if !problems.is_empty() {
            self.modal = Some(Modal::Note(problems.join("\n\n")));
        }
    }

    /// Close the window on top. Leaving the calibration ends its red light or mark.
    pub fn close(&mut self) {
        if self.modal == Some(Modal::Calibrate) {
            self.laser.stop();
        }
        self.modal = match self.modal.take() {
            Some(Modal::Sure(Sure::Template(_) | Sure::Replace(_))) => Some(Modal::Templates),
            Some(Modal::Sure(Sure::Jig(_))) => Some(Modal::Jig),
            Some(Modal::Unsaved) => {
                self.session.later = true;
                None
            }
            _ => None,
        };
        self.preview = Default::default();
        self.offer_unsaved();
    }

    fn save_template(&mut self, name: String) {
        let r = templates::save(&self.desk.templates(), &name, &self.editor.doc);
        if self.check(r).is_some() {
            self.say(false, format!("{} {name}", tr("Template saved:")));
            self.desk.template_name.clear();
            self.modal = Some(Modal::Templates);
            let _ = self.more(More::PickTemplate(name));
        }
    }

    fn use_jig(&mut self) {
        self.desk.jig = self.desk.jig_draft.clone();
        self.caches.grid.clear();
        let r = self.desk.jig.save();
        self.check(r);
    }

    // ------------------------------------------------------------ snapping

    /// The place meant by the pointer at `p`: a snap point close by, else the grid.
    pub fn snap(&mut self, p: Pt, zoom: f64, selected: Option<bool>) -> Pt {
        let c = &self.desk.cad;
        self.snapped = if c.snap { self.editor.snap(p, 10.0 / zoom, selected) } else { None };
        match self.snapped {
            Some((q, _)) => q,
            None if c.grid_snap => [(p[0] / c.grid).round() * c.grid, (p[1] / c.grid).round() * c.grid],
            None => p,
        }
    }

    /// The point of the selection that is lined up while it is moved.
    pub fn grip(&self, p: Pt, zoom: f64) -> Pt {
        let own: Option<(Pt, Snap)> = if self.desk.cad.snap || self.desk.cad.grid_snap { self.editor.snap(p, 12.0 / zoom, Some(true)) } else { None };
        own.map_or(p, |s| s.0)
    }

    // ------------------------------------------------------------ tags

    /// Nothing would be lost when another project is opened: a tag as it came in, or changes that are saved.
    pub fn nothing_to_save(&self) -> bool {
        !self.editor.changed || self.as_made()
    }

    fn as_made(&self) -> bool {
        self.editor.doc.path.is_none() && self.desk.made.as_ref().is_some_and(|(e, p)| *e == self.editor.doc.entities && *p == self.editor.doc.pens)
    }

    /// Another project is on the field now.
    pub fn forget_tags(&mut self) {
        self.desk.on_field.clear();
        self.desk.made = None;
    }

    fn chosen_tags(&self) -> Vec<Item> {
        // the tag that came first goes first
        self.desk.tags.iter().rev().filter(|t| self.desk.chosen.contains(&t.id)).cloned().collect()
    }

    fn read_tag(&mut self, t: &Item) -> laserdesk_core::Result<Document> {
        let r = inbox::open(t, &self.desk.inbox, &self.settings, &self.editor.doc.pens);
        if r.is_err() && t.is_open() {
            let _ = inbox::lock(&self.desk.store).set_status(&t.id, "failed", false);
            self.desk.read_tags();
        }
        let o = r?;
        o.notes.iter().for_each(|n| self.say(true, format!("\"{}\": {}", t.title, crate::tr::sentence(n))));
        if o.doc.entities.is_empty() {
            return Err(Error(tr("there is nothing to mark in it").into()));
        }
        Ok(o.doc)
    }

    fn put_on_field(&mut self, t: &Item, tag: Document) -> laserdesk_core::Result<()> {
        let mut with = self.editor.doc.clone();
        inbox::bring_pens(&mut with, &tag)?;
        let made = self.as_made() || self.editor.doc.entities.is_empty() && !self.editor.changed;
        self.remember(t, &tag.entities);
        let ids: Vec<_> = tag.entities.iter().map(|e| e.id.clone()).collect();
        self.editor.edit("", |d| {
            d.pens = with.pens;
            d.serial_defaults = with.serial_defaults;
            d.entities.extend(tag.entities);
        });
        self.editor.select_only(ids);
        self.tool = Tool::Select;
        self.desk.made = made.then(|| (self.editor.doc.entities.clone(), self.editor.doc.pens.clone()));
        Ok(())
    }

    fn remember(&mut self, t: &Item, entities: &[Entity]) {
        let objects = entities.iter().flat_map(Entity::ids).map(String::from).collect();
        self.desk.on_field.push(OnField { id: t.id.clone(), objects, marked: false });
        if t.is_open() {
            self.set_status(&t.id, "opened");
        }
    }

    fn set_status(&mut self, id: &str, status: &str) {
        let s = &self.desk.inbox;
        let mut store = inbox::lock(&self.desk.store);
        let tell = store.get(id).is_some_and(|t| match t.source.as_str() {
            "api" => status != "marked" || s.report_marked,
            "folder" => status == "marked" && s.watch_after_mark == "move",
            _ => false,
        });
        let r = store.set_status(id, status, tell);
        drop(store);
        if let Err(e) = r {
            self.say(true, crate::tr::sentence(&e.0));
        }
        if let Some(w) = self.desk.worker.as_ref().filter(|_| tell) {
            w.wake();
        }
        self.desk.read_tags();
    }

    /// Replace the project by a tag.
    pub fn open_tag(&mut self, id: &str) {
        let Some(t) = self.desk.tags.iter().find(|t| t.id == id).cloned() else { return };
        match self.read_tag(&t) {
            Ok(d) => {
                self.show_made(d);
                self.desk.on_field.clear();
                self.remember(&t, &self.editor.doc.entities.clone());
                self.say(false, format!("{} {}", tr("Opened tag"), t.title));
            }
            Err(e) => self.modal = Some(Modal::Note(format!("\"{}\": {e}", t.title))),
        }
    }

    fn show_made(&mut self, d: Document) {
        self.desk.made = Some((d.entities.clone(), d.pens.clone()));
        self.editor.open(d);
        self.typing = None;
        self.tool = Tool::Select;
        self.view = View::Fit(field_bounds(self.settings.field_size));
        self.caches.grid.clear();
    }

    /// Put the chosen tags, or the ones that wait longest, in the jig.
    pub fn fill_jig(&mut self) {
        let slots = self.desk.jig.slots();
        let mut tags = self.chosen_tags();
        if tags.len() < 2 {
            tags = self.desk.tags.iter().rev().filter(|t| t.status == "new").cloned().collect();
        }
        if tags.is_empty() {
            self.say(true, tr("There are no new tags to put in the jig"));
            return;
        }
        let waiting = tags.len().saturating_sub(slots.len());
        let mut all = Document { pens: self.editor.doc.pens.clone(), ..Default::default() };
        let (mut placed, mut problems) = (vec![], vec![]);
        for t in tags {
            if placed.len() == slots.len() {
                break;
            }
            match self.read_tag(&t).and_then(|d| inbox::bring_pens(&mut all, &d).map(|()| d)) {
                Ok(d) => {
                    // so that the next tag is compared with the pens of this one
                    all.entities.extend(d.entities.iter().cloned());
                    placed.push((t, d.entities));
                }
                Err(e) => problems.push(format!("\"{}\": {e}", t.title)),
            }
        }
        let jobs = placed.iter().map(|(t, e)| (t.title.clone(), e.clone())).collect();
        match self.desk.jig.place(jobs, &all.context()) {
            Ok(groups) if !groups.is_empty() => {
                all.entities = groups;
                self.show_made(all);
                self.desk.on_field.clear();
                for (t, e) in &placed {
                    self.remember(t, e);
                }
                self.say(false, format!("{} {}", tr("Tags in the jig:"), placed.len()));
                if waiting > 0 {
                    self.say(false, format!("{} {waiting}", tr("Tags that wait for the next jig:")));
                }
            }
            Ok(_) => {}
            Err(e) => problems.push(e.0),
        }
        self.tell(&problems);
    }

    /// Remember which tags the job that starts now contains.
    pub fn note_tags(&mut self, only: Option<&BTreeSet<String>>) {
        let doc = &self.editor.doc;
        let on: BTreeSet<&str> = doc.entities.iter()
            .filter(|e| e.visible && e.mark_enabled && only.is_none_or(|o| o.contains(&e.id)))
            .filter(|e| {
                let mut pens = BTreeSet::new();
                e.pens(&mut pens);
                pens.iter().any(|&p| doc.pens.get(p).is_none_or(|p| p.enabled))
            })
            .flat_map(Entity::ids).collect();
        self.desk.marking = self.desk.on_field.iter().filter(|t| t.objects.iter().any(|o| on.contains(o.as_str()))).map(|t| t.id.clone()).collect();
    }

    pub fn tags_marked(&mut self) {
        for id in self.desk.marking.clone() {
            self.set_status(&id, "marked");
            self.desk.on_field.iter_mut().filter(|t| t.id == id).for_each(|t| t.marked = true);
        }
    }

    fn arrived(&mut self, round: u32, e: Event) {
        if let Event::New(_) = e {
            self.desk.read_tags();
        }
        // word from a connection that was changed meanwhile
        if round != self.desk.round {
            return;
        }
        match e {
            Event::State(s, why) => {
                // "checking" every few seconds would only flicker
                if s != Online::Checking || matches!(self.desk.online.0, Online::Off) {
                    self.desk.online = (s, why);
                }
            }
            Event::Trouble(why) => self.say(true, format!("{} {why}", tr("Inbox:"))),
            Event::New(t) => {
                self.say(false, format!("{} {}", tr("New tag:"), t.title));
                // never take away a design that is not marked yet, and never while something else is going on
                let free = if self.desk.on_field.is_empty() {
                    self.editor.doc.entities.is_empty() && !self.editor.changed
                } else {
                    self.nothing_to_save() && self.desk.on_field.iter().all(|t| t.marked)
                };
                if self.desk.inbox.auto_open && free && !self.state.is_busy() && self.modal.is_none() && !self.dialog && self.act == crate::canvas::Act::None {
                    self.open_tag(&t.id);
                }
            }
        }
    }

    fn read_secret(&mut self) {
        self.desk.secret = self.desk.inbox_draft.secret_name().map(|n| inbox::read_secret(&n)).unwrap_or_default();
    }

    fn save_inbox(&mut self) {
        let s = &mut self.desk.inbox_draft;
        let old = &self.desk.inbox;
        let started = s.enabled && s.mode == "folder" && (!old.enabled || old.mode != "folder" || old.watch_folder != s.watch_folder);
        if started && !s.watch_existing {
            s.watch_since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        }
        // keep a damaged file for repair
        if self.desk.inbox_problem.is_some() {
            let f = config_dir().join("website.json");
            let _ = std::fs::rename(&f, f.with_extension("damaged"));
        }
        let secret = s.secret_name().map_or(Ok(()), |n| inbox::write_secret(&n, self.desk.secret.trim()));
        match secret.and_then(|()| s.save()) {
            Ok(()) => {
                self.desk.inbox = s.clone();
                self.desk.inbox_problem = None;
                self.desk.start();
                self.modal = None;
            }
            Err(e) => self.desk.test = Some(Err(e.0)),
        }
    }

    // ------------------------------------------------------------ calibration

    fn test_square(&mut self, mark: bool) {
        let size = self.desk.wizard.size;
        let doc = calibration::test_square(size, &self.editor.doc.pens, self.edited_pen);
        if !matches!(self.state, State::Idle | State::Light) || self.dialog {
            return;
        }
        if size > self.settings.field_size {
            self.desk.wizard.problem = tr("The square is larger than the field").into();
            return;
        }
        self.desk.wizard.problem.clear();
        self.progress = 0.0;
        if mark {
            self.desk.wizard.marked = Some((self.settings.clone(), size));
            let r = self.laser.mark(&doc, MarkOptions { test: true, ..Default::default() });
            self.check(r);
        } else {
            let r = self.laser.light(&doc, None);
            self.check(r);
        }
    }

    fn calibrate(&mut self) -> Task<Message> {
        let w = &mut self.desk.wizard;
        w.problem.clear();
        if w.step == 4 {
            let (s, size) = w.marked.clone().unwrap_or_else(|| (self.settings.clone(), w.size));
            match calibration::correct(&s, size, w.x.unwrap_or_default(), w.y.unwrap_or_default()) {
                Ok(c) => {
                    w.saved = false;
                    w.result = Some(c);
                }
                Err(e) => {
                    w.problem = e.0;
                    return Task::none();
                }
            }
        }
        if w.step + 1 < STEPS {
            w.step += 1;
            return Task::none();
        }
        let Some(c) = w.result.clone() else { return Task::none() };
        if self.state.is_busy() {
            w.problem = tr("Stop the laser first (F4)").into();
            return Task::none();
        }
        let new = DeviceSettings { field_size: c.field_size, scale_x: c.scale_x, scale_y: c.scale_y, lens_area: w.lens, ..self.settings.clone() };
        match self.use_settings(new) {
            Ok(()) => {
                self.desk.wizard.saved = true;
                self.say(false, format!("{} {} mm, X {} %, Y {} %", tr("Calibrated: field"), c.field_size, c.scale_x, c.scale_y));
            }
            Err(e) => self.desk.wizard.problem = e.0,
        }
        self.estimate()
    }

    // ------------------------------------------------------------ boxes

    pub fn desk_number(&self, n: Num) -> Option<(f64, bool)> {
        let (c, w) = (&self.desk.cad, &self.desk.wizard);
        Some(match n {
            Num::OffsetBy => (c.offset, false),
            Num::RoundBy => (c.radius, false),
            Num::Columns => (c.columns, true),
            Num::Rows => (c.rows, true),
            Num::StepX => (c.dx, false),
            Num::StepY => (c.dy, false),
            Num::Grid => (c.grid, false),
            Num::CalLens => (w.lens, false),
            Num::CalSize => (w.size, false),
            Num::CalX => (w.x?, false),
            Num::CalY => (w.y?, false),
            _ => return None,
        })
    }

    /// `false` when the box belongs to something else.
    pub fn set_desk_number(&mut self, n: Num, v: f64) -> bool {
        let (c, w) = (&mut self.desk.cad, &mut self.desk.wizard);
        match n {
            Num::OffsetBy => c.offset = v,
            Num::RoundBy => c.radius = v,
            Num::Columns => c.columns = v,
            Num::Rows => c.rows = v,
            Num::StepX => c.dx = v,
            Num::StepY => c.dy = v,
            Num::Grid => c.grid = v,
            Num::CalLens => {
                w.lens = v;
                w.size = calibration::suggested_size(v);
            }
            Num::CalSize => w.size = v,
            Num::CalX => w.x = Some(v),
            Num::CalY => w.y = Some(v),
            _ => return false,
        }
        true
    }
}

impl Desk {
    pub fn flag(&self, f: Flag) -> Option<bool> {
        flag(&mut self.cad.clone(), &mut self.jig_draft.clone(), &mut self.inbox_draft.clone(), f, None)
    }

    pub fn set_flag(&mut self, f: Flag, on: bool) -> bool {
        flag(&mut self.cad, &mut self.jig_draft, &mut self.inbox_draft, f, Some(on)).is_some()
    }
}

fn flag(cad: &mut Cad, jig: &mut Jig, inbox: &mut InboxSettings, f: Flag, set: Option<bool>) -> Option<bool> {
    let word = |v: &mut String, on: &str, off: &str| {
        if let Some(b) = set {
            *v = if b { on } else { off }.into();
        }
        v == on
    };
    let v = match f {
        Flag::CountOn => &mut cad.count_on,
        Flag::Snap => &mut cad.snap,
        Flag::GridSnap => &mut cad.grid_snap,
        Flag::JigShow => &mut jig.show,
        Flag::JigByColumns => return Some(word(&mut jig.order, "cols", "rows")),
        Flag::MoveMarked => return Some(word(&mut inbox.watch_after_mark, "move", "keep")),
        Flag::KeepPlace => return Some(word(&mut inbox.placement, "keep", "center")),
        _ => crate::fields::inbox_flag(inbox, f)?,
    };
    if let Some(b) = set {
        *v = b;
    }
    Some(*v)
}
