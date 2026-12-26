#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ar;
mod camera;
mod parts;
mod canvas;
mod editor;
mod extra;
mod extra_view;
#[cfg(test)]
mod extra_tests;
#[cfg(test)]
mod session_tests;
mod fields;
mod history;
mod panels;
mod preview;
mod session;
mod sound;
mod theme;
mod tools;
mod tr;
mod view;
mod watch;

use canvas::{Act, Caches, Mouse, View, handles, stretch};
use editor::{Editor, Tool};
use extra::{Extra, Extras};
use fields::{Flag, Num, Txt};
use iced::futures::channel::mpsc;
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::text_editor;
use iced::{Event, Subscription, Task, event, window};
use laserdesk_core::document::Document;
use laserdesk_core::entity::{Entity, Kind};
use laserdesk_core::geometry::{Bounds, Matrix};
use laserdesk_core::hatch::HatchMode;
use laserdesk_core::laser::compiler::Job;
use laserdesk_core::laser::runner::{Event as LaserEvent, Laser, MarkOptions, State};
use laserdesk_core::laser::settings::{DeviceSettings, Source, config_dir};
use laserdesk_core::text::Align;
use laserdesk_core::{import, text};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;
use tools::{Desk, More, Sure};
use tr::tr;

/// Buttons, menus and shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    New, Open, Save, SaveAs, Import, Undo, Redo, Cut, Copy, Paste, Duplicate, Delete, SelectAll, Group, Ungroup,
    Center, Left, Middle, Right, Top, Level, Bottom, MirrorH, MirrorV, TurnLeft, TurnRight, Earlier, Later,
    ZoomAll, ZoomField, ZoomSelected, Machine, SaveMachine, AddFont,
    Connect, Light, Mark, Stop,
    /// Let the mark rest, or go on.
    Pause,
    SaveFirst, Discard, Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Font(String),
    Align(Align),
    Code(String),
    Correct(String),
    Dither(String),
    Mode(HatchMode),
    Pen(usize),
    FillPen(Option<usize>),
    PenColor(String),
    Source(Source),
    LightMode(String),
    RotaryKind(String),
    RotaryShape(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    Do(Do),
    More(More),
    Extra(Extra),
    Tool(Tool),
    Mouse(Mouse),
    Num(Num, String),
    NumDone(Num),
    Text(Txt, String),
    Typed(text_editor::Action),
    Flag(Flag, bool),
    Pick(Pick),
    Tab(Tab),
    Select(String),
    Marked(String, bool),
    EditPen(usize),
    Key(Key, Modifiers, bool),
    Modifiers(Modifiers),
    Laser(LaserEvent),
    Estimate(String),
    CloseWindow(window::Id),
    Opened(Option<PathBuf>),
    Imported(Option<PathBuf>),
    SaveTo(Option<PathBuf>),
    FontFile(Option<PathBuf>),
    Camera(camera::Cam),
    Part(parts::Part),
    Session(session::Sess),
    Preview(preview::Prev),
    History(history::Hist),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Pens,
    Inbox,
}

/// What to do once the project is saved or thrown away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    New,
    Open,
    /// Open this project.
    Path(PathBuf),
    /// Bring back work that was not saved.
    Recover(usize),
    Tag(String),
    /// Fill the jig with tags.
    Fill,
    /// Open the chosen template: with its values, or to change it.
    Template(bool),
    Quit(window::Id),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    Machine,
    /// Save the changes first?
    Save(Then),
    /// The stop command did not reach the laser.
    Danger(String),
    Note(String),
    Templates,
    Jig,
    Calibrate,
    Inbox,
    Sure(Sure),
    /// Material test grid.
    Grid,
    /// Every command, with a box to find one.
    Commands,
    /// Variables in text.
    Help,
    /// What LaserDesk is and who makes it.
    About,
    /// A small window of the ribbon.
    Small(extra::Small),
    /// Camera positioning.
    Camera,
    /// A large design, part by part.
    Parts,
    /// Work that was not saved before LaserDesk ended.
    Unsaved,
    Preview,
    History,
}

pub struct App {
    pub editor: Editor,
    pub caches: Caches,
    pub view: View,
    pub tool: Tool,
    pub act: Act,
    pub keys: Modifiers,
    pub pointer: Option<[f64; 2]>,
    pub tab: Tab,
    pub edited_pen: usize,
    pub modal: Option<Modal>,
    /// The number box in use, with what was typed: it may not be a number yet.
    pub typing: Option<(Num, String)>,
    pub keep_shape: bool,
    pub desk: Desk,
    pub extra: Extras,
    pub session: session::Session,
    pub preview: preview::Preview,
    pub history: history::History,
    /// Where the pointer has snapped to.
    pub snapped: Option<([f64; 2], laserdesk_core::cad::Snap)>,
    pub words: text_editor::Content,
    words_of: Option<String>,

    laser: Laser,
    pub state: State,
    pub settings: DeviceSettings,
    /// Set when the settings file could not be read; connecting waits until they are saved again.
    settings_problem: bool,
    /// The settings being changed in the machine window.
    pub draft: DeviceSettings,
    pub progress: f32,
    /// Seconds left of this mark, and the object that is marked now.
    pub left: f64,
    pub marking_now: String,
    /// Finished marks since Mark was pressed, and how many were asked for (0 = without end).
    pub batch: (u32, u32),
    pub log: VecDeque<(bool, String)>,
    pub copies: f64,
    pub pause: f64,
    pub continuous: bool,
    pub selected_only: bool,
    pub footswitch: bool,
    pub estimate: String,
    estimating: bool,
    estimate_again: bool,

    /// A file window of the operating system is open. It keeps the keyboard, so nothing may be marked.
    dialog: bool,
    after_save: Option<Then>,
}

fn field_bounds(side: f64) -> Bounds {
    Bounds { x0: -side / 2.0, y0: -side / 2.0, x1: side / 2.0, y1: side / 2.0 }
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let (tx, rx) = mpsc::unbounded();
        let (send, news) = mpsc::unbounded();
        let (desk, problems) = Desk::new(send);
        let (camera_send, camera_news) = mpsc::unbounded();
        let laser = Laser::start(move |e| drop(tx.unbounded_send(e)));
        let (settings, problem) = match DeviceSettings::load() {
            Ok(s) => (s, None),
            Err(e) => (DeviceSettings::default(), Some(e.to_string())),
        };
        let (session, no_copy) = session::Session::new();
        let mut app = Self {
            editor: Editor::default(),
            caches: Caches::default(),
            view: View::Fit(field_bounds(settings.field_size)),
            tool: Tool::Select,
            act: Act::None,
            keys: Modifiers::default(),
            pointer: None,
            tab: Tab::Pens,
            edited_pen: 0,
            modal: None,
            typing: None,
            keep_shape: true,
            desk,
            extra: Extras::default(),
            session,
            preview: preview::Preview::default(),
            history: history::History::default(),
            snapped: None,
            words: text_editor::Content::new(),
            words_of: None,
            laser,
            state: State::Disconnected,
            draft: settings.clone(),
            footswitch: settings.footswitch_enabled,
            settings,
            settings_problem: problem.is_some(),
            progress: 0.0,
            left: 0.0,
            marking_now: String::new(),
            batch: (0, 1),
            log: VecDeque::new(),
            copies: 1.0,
            pause: 0.0,
            continuous: false,
            selected_only: false,
            estimate: String::new(),
            estimating: false,
            estimate_again: false,
            dialog: false,
            after_save: None,
        };
        if let Some(p) = problem {
            app.modal = Some(Modal::Note(format!("{}\n\n{}", tr::sentence(&p), tr("Check every value in Machine settings and save them before you connect the laser."))));
        }
        problems.into_iter().chain(no_copy).for_each(|p| app.say(true, tr::sentence(&p)));
        app.extra.camera.send = Some(camera_send);
        if let Some(path) = std::env::args_os().nth(1) {
            // a drawing or picture is imported, a project is opened
            app.import(&PathBuf::from(path));
        }
        app.offer_unsaved();
        let (clock, ticks) = mpsc::unbounded();
        std::thread::spawn(move || {
            while clock.unbounded_send(Message::Session(session::Sess::Tick)).is_ok() {
                std::thread::sleep(session::EVERY);
            }
        });
        let estimate = app.estimate();
        (app, Task::batch([Task::stream(ticks), Task::stream(rx).map(Message::Laser), Task::stream(news), Task::stream(camera_news), estimate]))
    }

    pub fn title(&self) -> String {
        let name = self.editor.doc.path.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let star = if self.editor.changed { "*" } else { "" };
        format!("{}{star} - LaserDesk {}", name.as_deref().unwrap_or(tr("New project")), env!("CARGO_PKG_VERSION"))
    }

    fn subscription(&self) -> Subscription<Message> {
        let frames = if self.preview.playing && self.modal == Some(Modal::Preview) {
            window::frames().map(|at| Message::Preview(preview::Prev::Frame(at)))
        } else {
            Subscription::none()
        };
        Subscription::batch([
            frames,
            event::listen_with(|e, status, id| match e {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    Some(Message::Key(key, modifiers, status == event::Status::Captured))
                }
                Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
                Event::Window(window::Event::FileDropped(p)) => Some(Message::Imported(Some(p))),
                Event::Window(window::Event::CloseRequested) => Some(Message::CloseWindow(id)),
                _ => None,
            }),
        ])
    }

    pub fn say(&mut self, bad: bool, text: impl Into<String>) {
        self.log.push_front((bad, text.into()));
        self.log.truncate(100);
    }

    fn check<T>(&mut self, r: laserdesk_core::Result<T>) -> Option<T> {
        r.map_err(|e| self.modal = Some(Modal::Note(tr::sentence(&e.0)))).ok()
    }

    /// One step of the program. An internal error in it does not close LaserDesk: the details are kept
    /// in last-crash.txt and a note says so. F4 keeps working.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        // moving the mouse and news of the laser are too many to note
        let noted = !cfg!(test) && !matches!(message, Message::Mouse(_) | Message::Modifiers(_) | Message::Laser(_) | Message::Estimate(_) | Message::Camera(camera::Cam::Frame(_)) | Message::Preview(preview::Prev::Frame(_)) | Message::Session(session::Sess::Tick | session::Sess::Written(..)));
        if noted {
            watch::mark(&format!("> {message:?}"));
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.step(message))) {
            Ok(task) => {
                if noted {
                    watch::mark("  done");
                }
                task
            }
            Err(_) => {
                self.act = Act::None;
                self.extra.inline = None;
                let file = watch::crash_file();
                self.modal = Some(Modal::Note(format!("{}\n\n{}", tr("Something went wrong inside LaserDesk. Your project is still open: save it under another name, then start LaserDesk again. The details are in this file:"), file.display())));
                Task::none()
            }
        }
    }

    fn step(&mut self, message: Message) -> Task<Message> {
        // moving the pointer changes nothing but the numbers in the corner
        let still = matches!(message, Message::Laser(LaserEvent::Progress(_)) | Message::Modifiers(_) | Message::Estimate(_) | Message::Preview(_) | Message::Session(session::Sess::Tick | session::Sess::Written(..)))
            || matches!(message, Message::Mouse(Mouse::To { .. })) && self.act.matrix().is_none();
        let before = self.editor.drawn.clone();
        let task = self.handle(message);
        let task = if std::mem::take(&mut self.extra.focus_words) {
            let id = if self.extra.inline.is_some() { extra::INLINE } else { extra::WORDS };
            Task::batch([task, iced::widget::operation::focus(id)])
        } else {
            task
        };
        self.follow_selection();
        if !self.editor.changed {
            self.session.clear(self.editor.revision);
        }
        if still {
            return task;
        }
        self.caches.still.clear();
        self.sync_words();
        let same = before.len() == self.editor.drawn.len() && before.iter().zip(&self.editor.drawn).all(|(a, b)| std::sync::Arc::ptr_eq(a, b));
        if same {
            return task;
        }
        if self.state == State::Light {
            self.light(); // the red light follows the drawing
        }
        Task::batch([task, self.estimate()])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Do(d) => return self.act_on(d),
            Message::More(m) => {
                if !matches!(m, More::Arrived(..) | More::Tested(_)) {
                    self.typing = None;
                }
                return self.more(m);
            }
            Message::Extra(m) => {
                self.typing = None;
                return self.extra(m);
            }
            Message::Tool(t) => {
                self.end_line();
                self.act = Act::None;
                self.snapped = None;
                self.extra.typed.clear();
                self.extra.placing = false;
                self.extra.guide_lines.clear();
                self.tool = t;
                if matches!(t, Tool::MoveBy | Tool::CopyBy | Tool::RotateBy) {
                    self.say(false, tr("Click the base point, then where it goes. You can type a length and an angle, then press Enter."));
                } else if t == Tool::OffsetSide {
                    self.say(false, tr("Click inside the shape for a line inside, outside for a line outside."));
                }
            }
            Message::Mouse(m) => self.mouse(m),
            Message::Num(n, s) => {
                let value = fields::read(&s);
                self.typing = Some((n, s));
                if let Some(v) = value.filter(|v| self.fits(n, *v) && n != Num::Turn) {
                    self.set_number(n, v);
                }
            }
            Message::NumDone(n) => {
                if let Some((Num::Turn, s)) = &self.typing {
                    if let Some(v) = fields::read(s) {
                        self.editor.transform_centered(Matrix::rotate(v));
                    }
                } else if n == Num::Count {
                    self.say(false, format!("{} {}", tr("The number of marks is now"), self.editor.doc.mark_count));
                }
                self.typing = None;
            }
            Message::Text(t, s) => self.set_text(t, s),
            Message::Typed(action) => {
                let edit = action.is_edit();
                self.words.perform(action);
                if edit {
                    let new = self.words.text();
                    self.editor.each("words", |e| if let Kind::Text(t) = &mut e.kind { t.text.clone_from(&new) });
                }
            }
            Message::Flag(f, on) => self.set_flag(f, on),
            Message::Pick(p) => self.pick(p),
            Message::Tab(t) => self.tab = t,
            Message::Select(id) => {
                self.typing = None;
                fields::FILL.store(0, std::sync::atomic::Ordering::Relaxed);
                if self.keys.command() || self.keys.shift() {
                    self.editor.toggle(&id);
                } else {
                    self.editor.select_only([id]);
                }
            }
            Message::Marked(id, on) => self.editor.edit("", |d| if let Some(e) = d.find_mut(&id) { e.mark_enabled = on }),
            Message::EditPen(i) => {
                self.typing = None;
                self.edited_pen = i;
                self.editor.pen = i;
            }
            Message::Key(key, m, taken) => return self.key(&key, m, taken),
            Message::Camera(m) => return self.camera(m),
            Message::Modifiers(m) => self.keys = m,
            Message::Laser(e) => self.laser_event(e),
            Message::Part(m) => return self.part(m),
            Message::Session(m) => return self.session(m),
            Message::Preview(m) => return self.preview(m),
            Message::History(m) => return self.history(m),
            Message::Estimate(s) => {
                self.estimate = s;
                self.estimating = false;
                if std::mem::take(&mut self.estimate_again) {
                    return self.estimate();
                }
            }
            Message::CloseWindow(id) => {
                self.laser.stop();
                return self.first_save(Then::Quit(id));
            }
            Message::Opened(p) => {
                self.dialog = false;
                if let Some(p) = p {
                    self.open(&p);
                }
            }
            Message::Imported(p) => {
                self.dialog = false;
                if let Some(p) = p {
                    self.import(&p);
                }
            }
            Message::FontFile(p) => {
                self.dialog = false;
                if let Some(p) = p {
                    let added = text::add_font(&p);
                    if let Some(name) = self.check(added) {
                        self.pick(Pick::Font(name));
                    }
                }
            }
            Message::SaveTo(p) => {
                self.dialog = false;
                let then = self.after_save.take();
                if let Some(mut p) = p {
                    if p.extension().is_none() {
                        p.set_extension("gfm");
                    }
                    if self.save(p) && let Some(t) = then {
                        return self.go_on(t);
                    }
                }
            }
        }
        Task::none()
    }

    // ------------------------------------------------------------ files

    fn open(&mut self, path: &std::path::Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ezd")) {
            return self.open_ezd(path);
        }
        let doc = Document::load(path);
        if let Some(d) = self.check(doc) {
            self.show_project(d);
            self.note_recent(path);
        }
    }

    pub fn show_project(&mut self, d: Document) {
        self.editor.open(d);
        self.forget_tags();
        self.typing = None;
        self.view = View::Fit(field_bounds(self.settings.field_size));
        self.caches.grid.clear();
    }

    fn import(&mut self, path: &std::path::Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gfm")) && self.editor.doc.entities.is_empty() && !self.editor.changed {
            return self.open(path);
        }
        let got = import::import_with(path, self.editor.pen, &self.settings.pictures(), true);
        if let Some(i) = self.check(got) {
            let ids: Vec<_> = i.entities.iter().map(|e| e.id.clone()).collect();
            let (entities, pens) = (i.entities, i.ezd_pens);
            // the speed and power of an EZCAD file come with its drawing, in one step for undo
            self.editor.edit("", |d| {
                laserdesk_core::ezd::apply_pens(&pens, &entities, &mut d.pens);
                d.entities.extend(entities);
            });
            self.editor.select_only(ids);
            self.tool = Tool::Select;
            if !i.warnings.is_empty() {
                self.modal = Some(Modal::Note(format!("{}\n\n{}", tr("The file was imported, but not everything in it could be used:"), i.warnings.join("\n"))));
            }
        }
    }

    fn save(&mut self, path: PathBuf) -> bool {
        let saved = self.editor.doc.save(&path);
        let ok = self.check(saved).is_some();
        if ok {
            self.say(false, format!("{} {}", tr("Saved"), path.display()));
            self.note_recent(&path);
            self.editor.doc.path = Some(path);
            self.editor.changed = false;
        }
        ok
    }

    fn ask_name(&mut self) -> Task<Message> {
        let name = self.editor.doc.path.as_deref().and_then(|p| p.file_name()).map_or("project.gfm".into(), |n| n.to_string_lossy().into_owned());
        self.dialog = true;
        let d = rfd::AsyncFileDialog::new().add_filter(tr("LaserDesk project"), &["gfm"]).set_file_name(name).save_file();
        Task::perform(d, |f| Message::SaveTo(f.map(|f| f.path().into())))
    }

    /// Ask about unsaved changes, then go on.
    fn first_save(&mut self, then: Then) -> Task<Message> {
        if !self.nothing_to_save() {
            self.modal = Some(Modal::Save(then));
            return Task::none();
        }
        self.go_on(then)
    }

    fn go_on(&mut self, then: Then) -> Task<Message> {
        match then {
            Then::New => {
                self.editor.open(Document::default());
                self.forget_tags();
                self.typing = None;
                Task::none()
            }
            Then::Path(p) => {
                self.open(&p);
                Task::none()
            }
            Then::Recover(i) => {
                self.recover(i);
                Task::none()
            }
            Then::Tag(id) => {
                self.open_tag(&id);
                Task::none()
            }
            Then::Fill => {
                self.fill_jig();
                Task::none()
            }
            Then::Template(filled) => {
                if let Some((name, mut doc, fields)) = self.desk.template.take() {
                    self.modal = None;
                    doc.mark_count = 0;
                    if filled {
                        doc.path = None;
                        // a value left empty stays visible as {name}
                        doc.fill_fields(&fields.into_iter().filter(|f| !f.1.is_empty()).collect());
                    } else {
                        self.say(false, format!("{} {name}", tr("Save puts your changes in the template")));
                    }
                    self.editor.open(doc);
                    self.forget_tags();
                    self.typing = None;
                }
                Task::none()
            }
            Then::Open => {
                self.dialog = true;
                let d = rfd::AsyncFileDialog::new().add_filter(tr("LaserDesk projects and EZCAD files"), &["gfm", "ezd", "EZD"]).pick_file();
                Task::perform(d, |f| Message::Opened(f.map(|f| f.path().into())))
            }
            Then::Quit(id) => {
                // saved, or thrown away on purpose
                self.session.clear(u64::MAX);
                window::close(id)
            }
        }
    }

    // ------------------------------------------------------------ commands

    fn act_on(&mut self, d: Do) -> Task<Message> {
        if d == Do::Stop {
            self.laser.stop();
            return Task::none();
        }
        // a file window takes the keyboard, and F4 has to stop the laser at any time
        if self.state.is_busy() && matches!(d, Do::New | Do::Open | Do::SaveAs | Do::Import | Do::AddFont | Do::Machine | Do::SaveMachine) || (self.state.is_busy() && d == Do::Save && self.editor.doc.path.is_none()) {
            self.say(true, tr("Stop the laser first (F4)"));
            return Task::none();
        }
        if !matches!(d, Do::Undo | Do::Redo) {
            self.typing = None;
        }
        let bounds = self.editor.selection_bounds();
        let shift = |s: &mut Self, dx: f64, dy: f64| s.editor.transform("", Matrix::translate(dx, dy));
        match d {
            Do::New => return self.first_save(Then::New),
            Do::Open => return self.first_save(Then::Open),
            Do::Save => match self.editor.doc.path.clone() {
                Some(p) => drop(self.save(p)),
                None => return self.ask_name(),
            },
            Do::SaveAs => return self.ask_name(),
            Do::Import => {
                self.dialog = true;
                let all: Vec<&str> = import::DRAWINGS.iter().chain(&import::PICTURES).copied().chain(["gfm"]).collect();
                let d = rfd::AsyncFileDialog::new().add_filter(tr("Drawings and pictures"), &all).pick_file();
                return Task::perform(d, |f| Message::Imported(f.map(|f| f.path().into())));
            }
            Do::AddFont => {
                self.dialog = true;
                let d = rfd::AsyncFileDialog::new().add_filter(tr("Fonts"), &["ttf", "otf", "ttc"]).pick_file();
                return Task::perform(d, |f| Message::FontFile(f.map(|f| f.path().into())));
            }
            Do::Undo | Do::Redo => {
                self.typing = None;
                if d == Do::Undo { self.editor.undo() } else { self.editor.redo() }
            }
            Do::Copy => self.editor.copy(),
            Do::Cut => {
                self.editor.copy();
                self.editor.delete();
            }
            Do::Paste => self.editor.paste(),
            Do::Duplicate => {
                self.editor.copy();
                self.editor.paste();
            }
            Do::Delete => self.editor.delete(),
            Do::SelectAll => {
                let all: Vec<_> = self.editor.doc.entities.iter().map(|e| e.id.clone()).collect();
                self.editor.select_only(all);
            }
            Do::Group => self.editor.group(),
            Do::Ungroup => self.editor.ungroup(),
            Do::Center => if let Some(b) = bounds { shift(self, -b.center()[0], -b.center()[1]) },
            Do::Left | Do::Middle | Do::Right | Do::Top | Do::Level | Do::Bottom => self.align(d),
            Do::MirrorH => self.editor.transform_centered(Matrix::scale(-1.0, 1.0)),
            Do::MirrorV => self.editor.transform_centered(Matrix::scale(1.0, -1.0)),
            Do::TurnLeft => self.editor.transform_centered(Matrix::rotate(90.0)),
            Do::TurnRight => self.editor.transform_centered(Matrix::rotate(-90.0)),
            Do::Earlier => self.editor.reorder(false),
            Do::Later => self.editor.reorder(true),
            Do::ZoomAll | Do::ZoomField | Do::ZoomSelected => {
                let all = self.editor.drawn.iter().map(|d| d.bounds).fold(None, Bounds::union);
                let b = match d { Do::ZoomAll => all, Do::ZoomSelected => bounds, _ => None };
                self.view = View::Fit(b.unwrap_or_else(|| field_bounds(self.settings.field_size)));
                self.caches.grid.clear();
            }
            Do::Machine => {
                self.draft = self.settings.clone();
                self.modal = Some(Modal::Machine);
            }
            Do::SaveMachine => {
                match self.use_settings(self.draft.clone()) {
                    Ok(()) => self.modal = None,
                    Err(e) => self.say(true, tr::sentence(&e.to_string())),
                }
                return self.estimate();
            }
            Do::Connect => {
                if self.settings_problem {
                    self.modal = Some(Modal::Note(tr("The machine settings could not be read. Open Machine settings, check every value and press Save, then connect.").into()));
                } else {
                    let r = if self.state.is_connected() { self.laser.disconnect() } else { self.laser.connect(&self.settings) };
                    self.check(r);
                }
            }
            Do::Light => match self.state {
                State::Light => self.laser.stop(),
                #[allow(clippy::collapsible_match)] // a guard cannot change `self`
                State::Idle => if self.may_fire() { self.light() },
                _ => {}
            },
            Do::Mark => {
                if matches!(self.state, State::Light | State::Idle) && self.may_fire() {
                    self.mark();
                }
            }
            Do::Pause => match self.state {
                State::Marking => {
                    let on = !self.laser.is_pausing();
                    self.laser.pause(on);
                    if on {
                        self.say(false, tr("The mark rests after the lines that the laser has already. Stop (F4) ends it at once."));
                    }
                }
                // the laser fires again: not behind a file window that has the keyboard
                State::Paused if !self.dialog => self.laser.pause(false),
                _ => {}
            },
            Do::SaveFirst => {
                let Some(Modal::Save(then)) = self.modal.take() else { return Task::none() };
                match self.editor.doc.path.clone() {
                    Some(p) => if self.save(p) { return self.go_on(then) },
                    None => {
                        self.after_save = Some(then);
                        return self.ask_name();
                    }
                }
            }
            Do::Discard => {
                if let Some(Modal::Save(then)) = self.modal.take() {
                    return self.go_on(then);
                }
            }
            Do::Close => self.close(),
            Do::Stop => {}
        }
        Task::none()
    }

    /// Store machine settings and work with them from now on.
    fn use_settings(&mut self, s: DeviceSettings) -> laserdesk_core::Result<()> {
        s.save()?;
        self.settings = s;
        self.settings_problem = false;
        self.view = View::Fit(field_bounds(self.settings.field_size));
        self.caches.grid.clear();
        if self.state.is_connected() {
            self.laser.connect(&self.settings)?;
        }
        Ok(())
    }

    fn align(&mut self, how: Do) {
        let Some(all) = self.editor.selection_bounds() else { return };
        // one object alone is lined up with the field
        let to = if self.editor.selected.len() == 1 { field_bounds(self.settings.markable()) } else { all };
        let moves: Vec<_> = self.editor.doc.entities.iter().zip(&self.editor.drawn)
            .filter(|(e, _)| self.editor.is_selected(e) && !e.locked)
            .filter_map(|(e, d)| {
                let b = d.bounds?;
                let (dx, dy) = match how {
                    Do::Left => (to.x0 - b.x0, 0.0),
                    Do::Middle => (to.center()[0] - b.center()[0], 0.0),
                    Do::Right => (to.x1 - b.x1, 0.0),
                    Do::Top => (0.0, to.y1 - b.y1),
                    Do::Level => (0.0, to.center()[1] - b.center()[1]),
                    _ => (0.0, to.y0 - b.y0),
                };
                Some((e.id.clone(), Matrix::translate(dx, dy)))
            })
            .collect();
        self.editor.edit("", |d| for (id, m) in &moves {
            if let Some(e) = d.find_mut(id) { e.apply_transform(*m) }
        });
    }

    fn key(&mut self, key: &Key, m: Modifiers, taken: bool) -> Task<Message> {
        self.keys = m;
        // these three work everywhere, also while typing or with a window of LaserDesk open
        match key.as_ref() {
            Key::Named(Named::F4) if !m.alt() => return self.act_on(Do::Stop),
            Key::Named(Named::F1) if self.modal.is_none() => return self.act_on(Do::Light),
            Key::Named(Named::F2) if self.modal.is_none() => return self.act_on(Do::Mark),
            Key::Named(Named::F7) if self.modal.is_none() || self.modal == Some(Modal::Parts) || self.state == State::Marking => return self.act_on(Do::Pause),
            _ => {}
        }
        if self.modal.is_some() {
            if key.as_ref() == Key::Named(Named::Escape) && !matches!(self.modal, Some(Modal::Danger(_))) {
                self.close();
            }
            return Task::none();
        }
        if taken {
            return Task::none();
        }
        if m.alt() && matches!(key.as_ref(), Key::Character(c) if c.eq_ignore_ascii_case("q")) {
            return self.extra(Extra::Commands);
        }
        if m.command() && matches!(key.as_ref(), Key::Character(c) if c.eq_ignore_ascii_case("r")) {
            return self.update(Message::Tool(Tool::RotateBy));
        }
        let text = match key.as_ref() {
            Key::Character(c) if !m.command() && !m.alt() => Some(c),
            _ => None,
        };
        if self.typed_key(key, text) {
            return Task::none();
        }
        if let Some(c) = text {
            let tool = match c.to_lowercase().as_str() {
                "s" => Tool::Select,
                "l" => Tool::Line,
                "a" => Tool::Arc,
                "r" => Tool::Rect,
                "c" => Tool::Circle,
                "e" => Tool::Ellipse,
                "p" => Tool::Polygon,
                "t" => Tool::Text,
                "d" => Tool::Measure,
                "h" => Tool::Pan,
                "m" => Tool::MoveBy,
                "o" => Tool::CopyBy,
                "f" => Tool::OffsetSide,
                _ => return Task::none(),
            };
            return self.handle(Message::Tool(tool));
        }
        let step = if m.shift() { 1.0 } else { 0.1 };
        let mut push = |dx: f64, dy: f64| self.editor.transform("push", Matrix::translate(dx * step, dy * step));
        let d = match key.as_ref() {
            Key::Named(Named::ArrowLeft) => return { push(-1.0, 0.0); Task::none() },
            Key::Named(Named::ArrowRight) => return { push(1.0, 0.0); Task::none() },
            Key::Named(Named::ArrowUp) => return { push(0.0, 1.0); Task::none() },
            Key::Named(Named::ArrowDown) => return { push(0.0, -1.0); Task::none() },
            Key::Named(Named::Delete) => Do::Delete,
            Key::Named(Named::Backspace) if self.typed_names().is_none() => Do::Delete,
            Key::Named(Named::F3) => Do::Machine,
            Key::Named(Named::F5) => Do::ZoomField,
            Key::Named(Named::F6) => Do::ZoomSelected,
            Key::Named(Named::F8) => return self.extra(Extra::AngleStep),
            Key::Named(Named::F9) => {
                self.desk.cad.snap = !self.desk.cad.snap;
                self.snapped = None;
                return Task::none();
            }
            Key::Named(Named::Enter) => {
                self.end_line();
                return Task::none();
            }
            Key::Named(Named::Escape) => {
                // a line keeps what was drawn so far
                if self.tool == Tool::Line && matches!(&self.act, Act::Points { done, .. } if done.len() >= 2) {
                    self.extra.typed.clear();
                    self.end_line();
                    return Task::none();
                }
                self.extra.typed.clear();
                self.extra.placing = false;
                self.extra.guide_lines.clear();
                self.act = Act::None;
                self.snapped = None;
                if self.tool == Tool::Select {
                    self.editor.select_only([]);
                }
                self.tool = Tool::Select;
                return Task::none();
            }
            Key::Character(c) if m.command() => match (c.to_lowercase().as_str(), m.shift()) {
                ("n", _) => Do::New,
                ("o", _) => Do::Open,
                ("s", false) => Do::Save,
                ("s", true) => Do::SaveAs,
                ("i", true) => return self.extra(Extra::ShowInbox),
                ("i", false) => Do::Import,
                ("b", _) => return self.handle(Message::Tool(Tool::Code)),
                ("h", _) => return self.extra(Extra::FillTab),
                ("k", _) => return self.extra(Extra::Commands),
                ("p", _) => return self.preview(preview::Prev::Open),
                ("u", _) => Do::Ungroup,
                ("e", _) => Do::Center,
                ("[", _) => Do::TurnLeft,
                ("]", _) => Do::TurnRight,
                ("z", false) => Do::Undo,
                ("z", true) | ("y", _) => Do::Redo,
                ("x", _) => Do::Cut,
                ("c", _) => Do::Copy,
                ("v", _) => Do::Paste,
                ("d", _) => Do::Duplicate,
                ("a", _) => Do::SelectAll,
                ("g", false) => Do::Group,
                ("g", true) => Do::Ungroup,
                _ => return Task::none(),
            },
            _ => return Task::none(),
        };
        self.act_on(d)
    }

    // ------------------------------------------------------------ mouse

    fn mouse(&mut self, m: Mouse) {
        match m {
            Mouse::View(v) => {
                self.view = v;
                self.caches.grid.clear();
            }
            Mouse::Finish => self.end_line(),
            Mouse::Down { at, zoom, twice, spot } => {
                self.typing = None;
                self.extra.zoom = zoom;
                self.extra.anchor = Some((at, spot));
                // a click beside the text that is being typed ends the typing
                if self.extra.inline.is_some() {
                    self.end_inline(true);
                    return;
                }
                let at = if self.tool == Tool::Select { at } else { self.snap(at, zoom, None) };
                self.press(at, zoom, twice);
            }
            Mouse::To { at, zoom, spot } => {
                self.extra.anchor = Some((at, spot));
                self.pointer = Some(at);
                self.extra.zoom = zoom;
                let raw = at;
                self.snapped = None;
                let at = match self.act {
                    Act::Move { from, grip, .. } => self.snap([grip[0] + at[0] - from[0], grip[1] + at[1] - from[1]], zoom, Some(false)),
                    Act::Stretch { handle, .. } if handle < 8 => self.snap(at, zoom, Some(false)),
                    Act::Base { .. } => self.snap(at, zoom, Some(false)),
                    Act::Draw { .. } | Act::Points { .. } => self.snap(at, zoom, None),
                    Act::None if self.tool != Tool::Select => self.snap(at, zoom, None),
                    _ => at,
                };
                // without a snap point, line up with the edges and middles of other objects
                let drawing = !matches!(self.tool, Tool::Select | Tool::Measure | Tool::Pan | Tool::RotateBy | Tool::OffsetSide);
                let at = if drawing && self.snapped.is_none() {
                    let (gx, gy) = self.guide(Bounds { x0: at[0], y0: at[1], x1: at[0], y1: at[1] }, zoom, matches!(self.act, Act::Base { .. }));
                    [at[0] + gx, at[1] + gy]
                } else {
                    self.extra.guide_lines.clear();
                    at
                };
                let area = self.editor.selection_bounds();
                let lined_up = self.snapped.is_some();
                let mut guide = None;
                match &mut self.act {
                    Act::Move { from, grip, by } => {
                        let far = laserdesk_core::geometry::dist(raw, *from) * zoom;
                        let (mut dx, mut dy) = (at[0] - grip[0], at[1] - grip[1]);
                        if self.keys.shift() {
                            if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
                        }
                        // a click is not a move
                        if *by != Matrix::default() || far > 3.0 {
                            *by = Matrix::translate(dx, dy);
                            if let Some(b) = area.filter(|_| !lined_up) {
                                guide = Some((Bounds { x0: b.x0 + dx, y0: b.y0 + dy, x1: b.x1 + dx, y1: b.y1 + dy }, dx, dy));
                            }
                        }
                    }
                    Act::Stretch { handle, area, by } => *by = stretch(*handle, *area, at, self.keys.shift()),
                    Act::Band { to, .. } => *to = at,
                    Act::Points { next, .. } if self.tool != Tool::Line => *next = at,
                    _ => self.follow(at),
                }
                if let Some((b, dx, dy)) = guide {
                    let (gx, gy) = self.guide(b, zoom, true);
                    if let Act::Move { by, .. } = &mut self.act {
                        *by = Matrix::translate(dx + gx, dy + gy);
                    }
                }
            }
            Mouse::Up => {
                if matches!(self.act, Act::Points { .. } | Act::Base { .. }) {
                    return;
                }
                if let Act::Draw { from, to } = self.act {
                    // a click without dragging: the shape is finished with a second click or with typed sizes
                    if laserdesk_core::geometry::dist(from, to) * self.extra.zoom < 4.0 && !self.extra.typed.has_input() {
                        self.extra.placing = true;
                    } else {
                        self.snapped = None;
                        self.finish_shape();
                    }
                    return;
                }
                self.snapped = None;
                self.extra.guide_lines.clear();
                match std::mem::take(&mut self.act) {
                    Act::Move { by, .. } | Act::Stretch { by, .. } => self.editor.transform("", by),
                    Act::Band { from, to } => {
                        let found = Bounds::of(&[from, to]).map(|b| self.editor.inside(b)).unwrap_or_default();
                        if self.keys.shift() || self.keys.command() {
                            self.editor.selected.extend(found);
                        } else {
                            self.editor.select_only(found);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// A click on the field at `at`.
    pub fn press(&mut self, at: [f64; 2], zoom: f64, twice: bool) {
        if self.base_click(at, zoom) {
            return;
        }
        match self.tool {
            Tool::Select => {
                fields::FILL.store(0, std::sync::atomic::Ordering::Relaxed);
                self.grab(at, zoom);
                // a double click on a text goes straight to its words
                if twice && self.shown().is_some_and(|e| matches!(e.kind, Kind::Text(_))) {
                    self.act = Act::None;
                    self.start_inline(false);
                }
            }
            Tool::Pan => {}
            Tool::Measure => {
                match &mut self.act {
                    Act::Points { done, .. } if done.len() == 1 => {
                        done.push(at);
                        let words = canvas::measured(done[0], at);
                        self.say(false, words);
                    }
                    _ => self.act = Act::Points { done: vec![at], next: at },
                }
            }
            Tool::Arc => {
                match &mut self.act {
                    Act::Points { done, .. } => done.push(at),
                    _ => self.act = Act::Points { done: vec![at], next: at },
                }
                if let Act::Points { done, .. } = &self.act && let [a, b, c] = done[..] {
                    self.act = Act::None;
                    match editor::arc([a, b, c], self.editor.pen) {
                        Some(e) => {
                            self.editor.add(vec![e]);
                            self.tool = Tool::Select;
                        }
                        None => self.say(true, tr("The three points of an arc cannot lie on one line")),
                    }
                }
            }
            Tool::Line => {
                let near = 8.0 / zoom;
                // the angle steps and typed sizes decide where the corner goes
                let at = match &self.act {
                    Act::Points { done, .. } if !twice => done.last().map_or(at, |&last| self.target(last, at)),
                    _ => at,
                };
                self.extra.typed.clear();
                if let Act::Points { done, .. } = &mut self.act {
                    let closes = done.len() > 2 && laserdesk_core::geometry::dist(done[0], at) < near;
                    if closes {
                        done.push(done[0]);
                    } else if !twice {
                        done.push(at);
                    }
                    if closes || twice {
                        self.end_line();
                    }
                } else {
                    self.act = Act::Points { done: vec![at], next: at };
                }
            }
            Tool::Text | Tool::ArcText | Tool::Point | Tool::Code => {
                self.extra.typed.clear();
                let font = self.new_font();
                let words = matches!(self.tool, Tool::Text | Tool::ArcText);
                if let Some(e) = editor::placed(self.tool, at, self.editor.pen, &font) {
                    self.editor.add(vec![e]);
                    if words {
                        self.start_inline(true);
                    }
                }
                self.tool = Tool::Select;
            }
            _ => {
                // the second click of a shape drawn with two clicks
                if let Act::Draw { from, .. } = self.act && self.extra.placing {
                    self.act = Act::Draw { from, to: self.target(from, at) };
                    self.finish_shape();
                } else {
                    self.extra.typed.clear();
                    self.extra.placing = false;
                    self.act = Act::Draw { from: at, to: at };
                }
            }
        }
    }

    fn grab(&mut self, at: [f64; 2], zoom: f64) {
        if let Some(area) = self.editor.selection_bounds()
            && let Some(handle) = handles(area, zoom).iter().position(|&h| laserdesk_core::geometry::dist(h, at) * zoom < 9.0)
        {
            self.act = Act::Stretch { handle, area, by: Matrix::default() };
            return;
        }
        let add = self.keys.shift() || self.keys.command();
        match self.editor.hit(at, 5.0 / zoom).map(|e| e.id.clone()) {
            Some(id) if add => self.editor.toggle(&id),
            Some(id) => {
                if !self.editor.selected.contains(&id) {
                    self.editor.select_only([id]);
                }
                self.act = Act::Move { from: at, grip: self.grip(at, zoom), by: Matrix::default() };
            }
            None => {
                if !add {
                    self.editor.select_only([]);
                }
                self.act = Act::Band { from: at, to: at };
            }
        }
    }

    /// Finish the line that is being drawn.
    fn end_line(&mut self) {
        if let Act::Points { done, .. } = std::mem::take(&mut self.act) {
            // the other tools have nothing to finish
            if self.tool != Tool::Line {
                return;
            }
            if let Some(e) = editor::path(done, self.editor.pen) {
                self.editor.add(vec![e]);
            }
            self.tool = Tool::Select;
        }
    }

    /// New text starts with the font used last, or the first one that has Arabic letters too.
    fn new_font(&self) -> String {
        let fonts = text::fonts();
        // a font named in the project but missing on this PC is not taken over
        let here = |name: &str| laserdesk_core::strokefont::is_name(name) || fonts.iter().any(|f| f.label() == name);
        let used = self.editor.doc.entities.iter().rev().find_map(|e| match &e.kind {
            Kind::Text(t) if here(&t.font) => Some(t.font.clone()),
            _ => None,
        });
        used.or_else(|| {
            ["Arial", "Segoe UI", "Tahoma"].iter().find(|n| fonts.iter().any(|f| f.label() == **n)).map(|n| (*n).to_owned())
        }).unwrap_or_else(|| "Inter".into())
    }

    // ------------------------------------------------------------ values

    pub fn fits(&self, n: Num, v: f64) -> bool {
        let (lo, hi) = fields::range(n);
        let shown = self.number(n);
        (lo..=hi).contains(&v) && (v.fract() == 0.0 || !shown.is_some_and(|(_, whole)| whole))
    }

    /// The object whose values are shown: the first of the selection.
    pub fn shown(&self) -> Option<&Entity> {
        self.editor.doc.entities.iter().find(|e| self.editor.is_selected(e))
    }

    /// Value of a box, and if it takes whole numbers only.
    pub fn number(&self, n: Num) -> Option<(f64, bool)> {
        let own = |v: f64| Some((v, false));
        match n {
            Num::X | Num::Y | Num::W | Num::H => {
                let b = self.editor.selection_bounds()?;
                return own(match n { Num::X => b.center()[0], Num::Y => b.center()[1], Num::W => b.width(), _ => b.height() });
            }
            Num::Turn => return own(0.0),
            Num::CalX | Num::CalY => return self.desk_number(n),
            Num::Count => return Some((self.editor.doc.mark_count as f64, true)),
            Num::Copies => return Some((self.copies, true)),
            Num::Pause => return own(self.pause),
            _ => {}
        }
        let read = |r: fields::NumRef| (r.get(), r.whole());
        if let Some(v) = self.desk_number(n).or_else(|| self.extra_number(n)) {
            return Some(v);
        }
        if let Some(v) = fields::jig(&mut self.desk.jig_draft.clone(), n) {
            return Some(read(v));
        }
        if let Some(v) = fields::inbox(&mut self.desk.inbox_draft.clone(), n) {
            return Some(read(v));
        }
        if let Some(v) = fields::machine(&mut self.draft.clone(), n) {
            return Some(read(v));
        }
        if let Some(v) = fields::pen(&mut self.editor.doc.pens.get(self.edited_pen)?.clone(), n) {
            return Some(read(v));
        }
        match n {
            Num::SerialStart => return Some((self.editor.doc.serial_defaults.start as f64, true)),
            Num::SerialStep => return Some((self.editor.doc.serial_defaults.step as f64, true)),
            Num::SerialWidth => return Some((self.editor.doc.serial_defaults.width as f64, true)),
            _ => {}
        }
        fields::entity(&mut self.shown()?.clone(), n).map(read)
    }

    fn set_number(&mut self, n: Num, v: f64) {
        let key = format!("{n:?}");
        let bounds = self.editor.selection_bounds();
        match n {
            Num::X | Num::Y => {
                let Some([x, y]) = bounds.map(|b| b.center()) else { return };
                self.editor.transform(&key, if n == Num::X { Matrix::translate(v - x, 0.0) } else { Matrix::translate(0.0, v - y) });
            }
            Num::W | Num::H => {
                let Some(b) = bounds else { return };
                let now = if n == Num::W { b.width() } else { b.height() };
                if now < 1e-6 {
                    return;
                }
                let k = v / now;
                let m = if self.keep_shape { Matrix::scale(k, k) } else if n == Num::W { Matrix::scale(k, 1.0) } else { Matrix::scale(1.0, k) };
                self.editor.transform(&key, m.about(b.center()[0], b.center()[1]));
            }
            Num::Count => self.editor.set_count(v as i64),
            Num::Copies => self.copies = v,
            Num::Pause => self.pause = v,
            Num::SerialStart | Num::SerialStep | Num::SerialWidth => self.editor.edit(&key, |d| if let Some(r) = fields::project(d, n) { r.set(v) }),
            _ if self.set_desk_number(n, v) || self.set_extra_number(n, v) => {}
            _ => {
                if let Some(r) = fields::jig(&mut self.desk.jig_draft, n) {
                    r.set(v);
                } else if let Some(r) = fields::inbox(&mut self.desk.inbox_draft, n) {
                    r.set(v);
                } else if let Some(r) = fields::machine(&mut self.draft, n) {
                    r.set(v);
                } else if fields::pen(&mut Default::default(), n).is_some() {
                    let pen = self.edited_pen;
                    self.editor.edit(&format!("{key}{pen}"), |d| if let Some(r) = d.pens.get_mut(pen).and_then(|p| fields::pen(p, n)) { r.set(v) });
                } else {
                    self.editor.each(&key, |e| if let Some(r) = fields::entity(e, n) { r.set(v) });
                }
            }
        }
    }

    fn set_text(&mut self, t: Txt, s: String) {
        let pen = self.edited_pen;
        match t {
            Txt::PenName => self.editor.edit("pen name", |d| if let Some(p) = d.pens.get_mut(pen) { p.name = s }),
            Txt::SerialLock => self.draft.serial_lock = s,
            Txt::LensFile => self.draft.correction_file = s,
            Txt::TemplateName => self.desk.template_name = s,
            Txt::JigName => self.desk.jig_name = s,
            Txt::Secret => self.desk.secret = s,
            Txt::PresetName | Txt::PresetMaterial | Txt::Search | Txt::Command | Txt::History => drop(self.extra_text(t, s)),
            t if fields::inbox_text(&mut self.desk.inbox_draft, t).is_some() => if let Some(v) = fields::inbox_text(&mut self.desk.inbox_draft, t) { *v = s },
            _ => self.editor.each(&format!("{t:?}"), |e| if let Some(v) = fields::entity_text(e, t) { v.clone_from(&s) }),
        }
    }

    pub fn flag(&self, f: Flag) -> Option<bool> {
        Some(match f {
            Flag::Continuous => self.continuous,
            Flag::SelectedOnly => self.selected_only,
            Flag::Footswitch => self.footswitch,
            Flag::KeepShape => self.keep_shape,
            _ => {
                if let Some(v) = self.extra_flag(f) {
                    v
                } else if let Some(v) = self.desk.flag(f) {
                    v
                } else if let Some(v) = fields::machine_flag(&mut self.draft.clone(), f) {
                    *v
                } else if let Some(v) = fields::pen_flag(&mut self.editor.doc.pens.get(self.edited_pen)?.clone(), f) {
                    *v
                } else {
                    *fields::entity_flag(&mut self.shown()?.clone(), f)?
                }
            }
        })
    }

    fn set_flag(&mut self, f: Flag, on: bool) {
        let pen = self.edited_pen;
        match f {
            Flag::Continuous => self.continuous = on,
            Flag::SelectedOnly => self.selected_only = on,
            Flag::Footswitch => self.footswitch = on,
            Flag::KeepShape => self.keep_shape = on,
            _ if self.set_extra_flag(f, on) => {}
            _ if self.desk.set_flag(f, on) => self.snapped = None,
            _ => {
                if let Some(v) = fields::machine_flag(&mut self.draft, f) {
                    *v = on;
                } else if fields::pen_flag(&mut Default::default(), f).is_some() {
                    self.editor.edit("", |d| if let Some(v) = d.pens.get_mut(pen).and_then(|p| fields::pen_flag(p, f)) { *v = on });
                } else {
                    self.editor.each("", |e| if let Some(v) = fields::entity_flag(e, f) { *v = on });
                }
            }
        }
    }

    fn pick(&mut self, p: Pick) {
        let pen = self.edited_pen;
        match p {
            Pick::Source(s) => self.draft.source = s,
            Pick::LightMode(m) => self.draft.light_mode = m,
            Pick::RotaryKind(k) => self.draft.rotary_kind = k,
            Pick::RotaryShape(k) => self.draft.rotary_shape = k,
            Pick::PenColor(c) => self.editor.edit("", |d| if let Some(p) = d.pens.get_mut(pen) { p.color = c }),
            Pick::Pen(i) => {
                self.editor.pen = i;
                self.edited_pen = i;
                self.editor.each("", |e| set_pen(e, i));
            }
            p => self.editor.each("", |e| match (&p, &mut e.kind) {
                (Pick::Font(f), Kind::Text(t)) => t.font.clone_from(f),
                (Pick::Font(f), Kind::Barcode(b)) => b.font.clone_from(f),
                (Pick::Align(a), Kind::Text(t)) => t.align = *a,
                (Pick::Code(c), Kind::Barcode(b)) => b.barcode_type.clone_from(c),
                (Pick::Correct(c), Kind::Barcode(b)) => b.ecl.clone_from(c),
                (Pick::Dither(d), Kind::Image(i)) => {
                    i.dither.clone_from(d);
                    // the power changes at every dot: finer than this only makes the laser wait
                    if i.is_grey() && i.dpi > 600.0 {
                        i.dpi = 500.0;
                    }
                }
                (Pick::Mode(m), _) => if let Some(h) = e.hatch.sets.get_mut(fields::fill()) { h.mode = *m },
                (Pick::FillPen(n), _) => if let Some(h) = e.hatch.sets.get_mut(fields::fill()) { h.pen = *n },
                _ => {}
            }),
        }
    }

    /// Fill the text box again when another text is selected or an undo changed it.
    fn sync_words(&mut self) {
        let now = self.shown().and_then(|e| if let Kind::Text(t) = &e.kind { Some((e.id.clone(), t.text.clone())) } else { None });
        let Some((id, words)) = now else {
            self.words_of = None;
            return;
        };
        if self.words_of.as_ref() != Some(&id) || self.words.text() != words {
            self.words = text_editor::Content::with_text(&words);
            self.words_of = Some(id);
        }
    }

    // ------------------------------------------------------------ laser

    fn only(&self) -> Option<std::collections::BTreeSet<String>> {
        self.selected_only.then(|| self.editor.selected.clone())
    }

    fn may_fire(&mut self) -> bool {
        if self.dialog {
            self.say(true, tr("Close the file window first"));
        }
        !self.dialog && self.modal.is_none()
    }

    fn light(&mut self) {
        let only = self.only();
        let r = self.laser.light(&self.editor.doc, only);
        self.check(r);
    }

    fn mark(&mut self) {
        let o = MarkOptions {
            count: self.copies as u32,
            continuous: self.continuous,
            pause: Duration::from_secs_f64(self.pause),
            footswitch: self.footswitch,
            only: self.only(),
            test: false,
            part: None,
        };
        self.progress = 0.0;
        self.batch = (0, if o.continuous { 0 } else { o.count });
        self.note_tags(o.only.as_ref());
        let r = self.laser.mark(&self.editor.doc, o);
        self.check(r);
    }

    fn laser_event(&mut self, e: LaserEvent) {
        match e {
            LaserEvent::State(s) => {
                self.state = s;
                if !s.is_busy() {
                    self.progress = 0.0;
                    self.left = 0.0;
                    self.marking_now.clear();
                }
            }
            LaserEvent::Progress(p) => {
                self.progress = p.share;
                self.left = p.left;
                self.marking_now = p.id;
            }
            LaserEvent::PartMarked => {
                self.part_marked();
                self.ring();
            }
            LaserEvent::Message(m) => self.say(false, tr::sentence(&m)),
            LaserEvent::Recorded(r) => {
                if let Err(e) = laserdesk_core::history::add(&r) {
                    self.say(true, tr::sentence(&e.0));
                }
            }
            LaserEvent::Marked(n) => {
                self.editor.set_count(n);
                self.tags_marked();
                self.batch.0 += 1;
                // with the footswitch every piece is an end; the last part of a large design has rung already
                let last = self.batch.0 == self.batch.1 || self.footswitch;
                if last && self.modal != Some(Modal::Parts) {
                    self.ring();
                }
            }
            LaserEvent::Error(m) => self.say(true, tr::sentence(&m)),
            LaserEvent::Danger(m) => {
                let m = tr::sentence(&m);
                self.say(true, m.clone());
                self.modal = Some(Modal::Danger(m));
            }
        }
    }

    fn ring(&self) {
        if self.extra.sound {
            sound::play();
        }
    }

    /// Work out length and time in the background, so a large drawing does not hold up the window.
    fn estimate(&mut self) -> Task<Message> {
        if self.estimating {
            self.estimate_again = true;
            return Task::none();
        }
        self.estimating = true;
        let (doc, s) = (self.editor.doc.clone(), self.settings.clone());
        Task::perform(async move {
            match Job::compile(&doc, &s, None) {
                Ok(j) if j.is_empty() => String::new(),
                Ok(j) => {
                    let st = j.stats();
                    let t = st.seconds.round() as u64;
                    let time = if t < 60 { format!("{:.1} {}", st.seconds, tr("s")) } else { format!("{} {} {} {}", t / 60, tr("min"), t % 60, tr("s")) };
                    format!("{:.0} {}, {} {time}", st.mark_mm, tr("mm"), tr("about"))
                }
                Err(e) => tr::sentence(&e.0),
            }
        }, Message::Estimate)
    }
}

/// Also the objects inside a group change to the pen.
fn set_pen(e: &mut Entity, pen: usize) {
    e.pen = pen;
    if let Kind::Group(g) = &mut e.kind {
        g.children.iter_mut().for_each(|c| set_pen(c, pen));
    }
}

/// Keep the last internal error, so it can be sent in for repair.
fn log_crashes() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(config_dir());
        let text = format!("LaserDesk {}\n{info}\n{}\n", env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(config_dir().join("last-crash.txt"), text);
        old(info);
    }));
}

fn main() -> iced::Result {
    if camera::helper() {
        return Ok(());
    }
    if watch::watched() {
        return Ok(());
    }
    log_crashes();
    watch::mark("started");
    // for trying the watcher: LASERDESK_TEST_STOP=1 ends the program badly after three seconds
    if std::env::var_os("LASERDESK_TEST_STOP").is_some() {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(3));
            std::process::abort();
        });
    }
    let icon = image::load_from_memory(include_bytes!("../assets/laserdesk.png")).ok().and_then(|i| {
        let i = i.into_rgba8();
        let (w, h) = i.dimensions();
        window::icon::from_rgba(i.into_raw(), w, h).ok()
    });
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(|_: &App| theme::theme())
        .subscription(App::subscription)
        .font(include_bytes!("../../core/fonts/Inter-Regular.otf").as_slice())
        .font(include_bytes!("../../core/fonts/Inter-Medium.otf").as_slice())
        .font(include_bytes!("../../core/fonts/Inter-SemiBold.otf").as_slice())
        .default_font(iced::Font::with_name("Inter"))
        .antialiasing(true)
        .window(window::Settings {
            size: iced::Size::new(1360.0, 820.0),
            min_size: Some(iced::Size::new(1080.0, 680.0)),
            icon,
            exit_on_close_request: false,
            ..Default::default()
        })
        .run()
}
