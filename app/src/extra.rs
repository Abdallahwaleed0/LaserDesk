//! The rest of what LaserDesk 0.23 could do: material presets and test grid, pen files, EZCAD files, export,
//! typed sizes while drawing, tools with a base point, smart guides, and the list of all commands.

use crate::canvas::{Act, View};
use crate::editor::Tool;
use crate::fields::{self, Flag, Num, Txt};
use crate::tools::{More, Sure};
use crate::tr::tr;
use crate::{App, Do, Message, Modal, Tab, field_bounds};
use iced::Task;
use laserdesk_core::drafting::{self, Typed};
use laserdesk_core::entity::Kind;
use laserdesk_core::geometry::{self as g, Bounds, Matrix, Pt};
use laserdesk_core::hatch::HatchSet;
use laserdesk_core::laser::compiler::Job;
use laserdesk_core::laser::export;
use laserdesk_core::laser::runner::State;
use laserdesk_core::pens::PenFile;
use laserdesk_core::presets::{self, Preset, TestGrid};
use laserdesk_core::{Error, ezd};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum Extra {
    // presets and test grid
    Preset(usize),
    ApplyPreset,
    PresetFill,
    SavePreset,
    Grid,
    BuildGrid,
    /// Which of the four fills the boxes show.
    Fill(usize),
    // files
    SavePen,
    LoadPen,
    PenFile(bool, Option<PathBuf>),
    /// All settings in one file: save (true) or restore.
    Backup(bool),
    BackupFile(bool, Option<PathBuf>),
    Export(bool),
    ExportTo(bool, Option<PathBuf>),
    Convert,
    ConvertFiles(Option<Vec<PathBuf>>),
    ConvertTo(Vec<PathBuf>, Option<PathBuf>),
    ReplacePicture,
    TraceSet(laserdesk_core::trace::TraceOptions),
    Trace,
    Picture(Option<PathBuf>),
    // windows
    Help,
    About,
    Commands,
    Run(usize),
    // small things
    Insert(String),
    Status(String),
    FieldSize(f64),
    AngleStep,
    Turn(f64),
    ShowInbox,
    FillTab,
    Ribbon(Ribbon),
    Small(Small),
    /// Type the selected text on the field.
    TypeOnField,
    InlineDone,
    InlineCancel,
    /// Close the window that is open, then do this.
    CloseAnd(Box<Message>),
    /// Select this object and show it.
    Find(String),
    /// One parameter for everything, on or off.
    Simple(bool),
    /// Open or close a section of the pens panel.
    Fold(usize),
    /// Every object uses the pen that is shown.
    PenToAll,
    /// The selection uses the pen that is shown.
    PenToSelection,
    /// A number goes up or down by this much.
    Step(Num, f64),
    /// Degrees a line snaps to.
    Angle(f64),
    /// The field size of the lens, straight from the status bar.
    Lens(f64),
    /// Slide the ribbon sideways by so many pixels.
    Slide(f32),
    /// Show this tag in the inbox.
    FindTag(String),
}

/// A choice of the list with variables.
#[derive(Debug, Clone, PartialEq)]
pub struct Token(pub &'static str, pub &'static str);

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(tr(self.0))
    }
}

pub struct Extras {
    pub parts: crate::parts::Parts,
    pub trace: laserdesk_core::trace::TraceOptions,
    pub camera: crate::camera::Camera,
    pub presets: Vec<Preset>,
    pub preset: usize,
    pub preset_name: String,
    pub preset_material: String,
    pub grid: TestGrid,
    pub show_grid: bool,
    pub show_fill: bool,
    pub guides: bool,
    /// Lines the pointer or the selection is lined up with now: (upright, where).
    pub guide_lines: Vec<(bool, f64)>,
    /// Degrees a line snaps to, 0 = free.
    pub angle_step: f64,
    pub typed: Typed,
    /// A shape is drawn with two clicks instead of dragging.
    pub placing: bool,
    pub zoom: f64,
    pub search: String,
    pub status: String,
    pub command: String,
    /// Put the keyboard into the text box after this message.
    pub focus_words: bool,
    /// A place on the field in mm and the same place in pixels, to know where things are on screen.
    pub anchor: Option<(Pt, iced::Point)>,
    /// The text that is being typed on the field.
    pub inline: Option<Inline>,
    pub ribbon: Ribbon,
    /// The ribbon tab to go back to when nothing is selected any more.
    pub ribbon_before: Ribbon,
    /// What was selected after the last message: how many, and the first.
    pub selection_was: (usize, Option<String>),
    /// The kind of thing the ribbon showed its own tab for.
    pub own_tab: Option<&'static str>,
    /// One parameter for everything: only the values of one pen are shown, and every object uses it.
    pub simple: bool,
    /// Which sections of the pens panel are open: material preset, pen, timing, wobble.
    pub open: [bool; 4],
    /// Play a sound when a mark is finished.
    pub sound: bool,
}

/// Where the look of the pens panel is remembered.
fn look_file() -> PathBuf {
    laserdesk_core::laser::settings::config_dir().join("panels.json")
}

/// The text that is being typed on the field.
#[derive(Debug, Clone, PartialEq)]
pub struct Inline {
    pub id: String,
    /// It was made by the click that started the typing.
    pub new: bool,
    pub before: String,
}

/// The tabs of the ribbon at the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ribbon {
    File,
    #[default]
    Home,
    Draw,
    Modify,
    Laser,
    View,
    /// The settings of what is selected.
    Object,
}

/// Small windows that the ribbon opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Small {
    /// Picture to outlines.
    Trace,
    Fill,
    Offset,
    Round,
    Array,
    Serial,
    GridSnap,
}

impl Default for Extras {
    fn default() -> Self {
        // as it was left the last time; the first time: one pen, with timing and wobble folded away
        let saved: Option<serde_json::Value> = std::fs::read(look_file()).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let flag = |name: &str, usual: bool| saved.as_ref().and_then(|v| v.get(name)).and_then(serde_json::Value::as_bool).unwrap_or(usual);
        let look = (flag("simple", true), [flag("preset", true), flag("pen", true), flag("timing", false), flag("wobble", false)]);
        crate::tr::set_arabic(flag("arabic", false));
        Self {
            sound: flag("sound", true),
            presets: presets::all(),
            preset: 0,
            preset_name: String::new(),
            preset_material: String::new(),
            grid: TestGrid::default(),
            show_grid: true,
            show_fill: true,
            camera: crate::camera::Camera::default(),
            parts: crate::parts::Parts::default(),
            trace: laserdesk_core::trace::TraceOptions::default(),
            guides: true,
            guide_lines: vec![],
            angle_step: 0.0,
            typed: Typed::default(),
            placing: false,
            zoom: 1.0,
            search: String::new(),
            status: String::new(),
            command: String::new(),
            focus_words: false,
            anchor: None,
            inline: None,
            ribbon: Ribbon::Home,
            ribbon_before: Ribbon::Home,
            selection_was: (0, None),
            own_tab: None,
            simple: look.0,
            open: look.1,
        }
    }
}

pub const WORDS: &str = "words";
/// The box for typing on the field.
pub const INLINE: &str = "inline";
/// The row of buttons of the ribbon.
pub const RIBBON: &str = "ribbon";

/// Every command with its keys, for the window that lists and finds them.
pub fn commands() -> Vec<(&'static str, &'static str, Message)> {
    let d = Message::Do;
    let m = Message::More;
    let x = Message::Extra;
    let t = Message::Tool;
    vec![
        ("New project", "Ctrl+N", d(Do::New)),
        ("Open a project or an EZCAD file", "Ctrl+O", d(Do::Open)),
        ("Save", "Ctrl+S", d(Do::Save)),
        ("Save under another name", "Ctrl+Shift+S", d(Do::SaveAs)),
        ("Import a drawing or picture", "Ctrl+I", d(Do::Import)),
        ("Convert EZCAD files (.ezd) to LaserDesk projects", "", x(Extra::Convert)),
        ("Export the laser lines as SVG", "", x(Extra::Export(false))),
        ("Export a picture of the job as PNG", "", x(Extra::Export(true))),
        ("Add a font file", "", d(Do::AddFont)),
        ("Templates", "", m(More::Templates)),
        ("Inbox settings (website or folder)", "", m(More::Inbox)),
        ("Show the inbox", "Ctrl+Shift+I", x(Extra::ShowInbox)),
        ("Undo", "Ctrl+Z", d(Do::Undo)),
        ("Redo", "Ctrl+Y", d(Do::Redo)),
        ("Cut", "Ctrl+X", d(Do::Cut)),
        ("Copy", "Ctrl+C", d(Do::Copy)),
        ("Paste", "Ctrl+V", d(Do::Paste)),
        ("Duplicate", "Ctrl+D", d(Do::Duplicate)),
        ("Delete", "Del", d(Do::Delete)),
        ("Select all", "Ctrl+A", d(Do::SelectAll)),
        ("Tool: select and move", "S", t(Tool::Select)),
        ("Tool: line", "L", t(Tool::Line)),
        ("Tool: arc through three points", "A", t(Tool::Arc)),
        ("Tool: rectangle", "R", t(Tool::Rect)),
        ("Tool: circle", "C", t(Tool::Circle)),
        ("Tool: ellipse", "E", t(Tool::Ellipse)),
        ("Tool: polygon", "P", t(Tool::Polygon)),
        ("Tool: star", "", t(Tool::Star)),
        ("Tool: spiral", "", t(Tool::Spiral)),
        ("Tool: dot", "", t(Tool::Point)),
        ("Tool: text", "T", t(Tool::Text)),
        ("Tool: text on a circle", "", t(Tool::ArcText)),
        ("Tool: QR code or barcode", "Ctrl+B", t(Tool::Code)),
        ("Tool: measure", "D", t(Tool::Measure)),
        ("Tool: move the view", "H", t(Tool::Pan)),
        ("Move the selection from a base point", "M", t(Tool::MoveBy)),
        ("Copy the selection from a base point", "O", t(Tool::CopyBy)),
        ("Turn the selection around a point", "Ctrl+R", t(Tool::RotateBy)),
        ("Parallel line: click the side", "F", t(Tool::OffsetSide)),
        ("Group", "Ctrl+G", d(Do::Group)),
        ("Ungroup", "Ctrl+U", d(Do::Ungroup)),
        ("Fill (hatch) of the selection", "Ctrl+H", x(Extra::FillTab)),
        ("Mirror left to right", "", d(Do::MirrorH)),
        ("Mirror top to bottom", "", d(Do::MirrorV)),
        ("Turn right 90°", "Ctrl+]", d(Do::TurnRight)),
        ("Turn left 90°", "Ctrl+[", d(Do::TurnLeft)),
        ("Put the selection in the middle of the field", "Ctrl+E", d(Do::Center)),
        ("Turn text and shapes into plain lines", "", m(More::Lines)),
        ("Show the whole field", "F5", d(Do::ZoomField)),
        ("Show the selection", "F6", d(Do::ZoomSelected)),
        ("Show all objects", "", d(Do::ZoomAll)),
        ("Show or hide the fill lines", "", Message::Flag(Flag::ShowFill, false)),
        ("Show or hide the grid", "", Message::Flag(Flag::ShowGrid, false)),
        ("Angle snap: free, 90°, 45°, 30°, 15°", "F8", x(Extra::AngleStep)),
        ("Snap to other objects on or off", "F9", Message::Flag(Flag::Snap, false)),
        ("Smart guides on or off", "", Message::Flag(Flag::Guides, false)),
        ("Connect or disconnect the laser", "", d(Do::Connect)),
        ("Red light", "F1", d(Do::Light)),
        ("Mark", "F2", d(Do::Mark)),
        ("Pause the mark, or go on", "F7", d(Do::Pause)),
        ("Stop", "F4", d(Do::Stop)),
        ("Preview of the job", "Ctrl+P", Message::Preview(crate::preview::Prev::Open)),
        ("Job history", "", Message::History(crate::history::Hist::Open)),
        ("Sound at the end on or off", "", Message::Flag(Flag::Sound, false)),
        ("Language: English or Arabic  /  اللغة: العربية أو الإنكليزية", "", Message::Flag(Flag::Arabic, false)),
        ("Machine settings", "F3", d(Do::Machine)),
        ("Material test grid", "", x(Extra::Grid)),
        ("Calibrate the field, step by step", "", m(More::Calibrate)),
        ("Jig layout", "", m(More::Jig)),
        ("Fill the jig with tags", "", m(More::FillJig)),
        ("Help: variables in text", "", x(Extra::Help)),
        ("About LaserDesk", "", x(Extra::About)),
    ]
}

fn file(name: &str, kinds: &[&str]) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new().add_filter(tr(name), kinds)
}

fn chosen(f: Option<rfd::FileHandle>) -> Option<PathBuf> {
    f.map(|f| f.path().into())
}

impl App {
    pub fn extra(&mut self, m: Extra) -> Task<Message> {
        let window = matches!(m, Extra::SavePen | Extra::LoadPen | Extra::Backup(_) | Extra::Export(_) | Extra::Convert | Extra::ReplacePicture | Extra::Grid | Extra::Commands | Extra::Help | Extra::About);
        // a file window takes the keyboard, and F4 has to stop the laser at any time
        if self.state.is_busy() && window {
            self.say(true, tr("Stop the laser first (F4)"));
            return Task::none();
        }
        let pen = self.edited_pen.min(self.editor.doc.pens.len() - 1);
        match m {
            Extra::Preset(i) => {
                self.extra.preset = i;
                self.extra.preset_name.clear();
            }
            Extra::ApplyPreset => {
                if let Some(p) = self.extra.presets.get(self.extra.preset).cloned() {
                    self.editor.edit("", |d| p.apply_to(&mut d.pens[pen]));
                    self.say(false, format!("\"{}\" {} {}", p.name, tr("is now on pen"), pen));
                }
            }
            Extra::PresetFill => {
                if let Some(set) = self.extra.presets.get(self.extra.preset).and_then(Preset::hatch_set) {
                    self.editor.each("", |e| if e.can_hatch() {
                        e.hatch.enabled = true;
                        e.hatch.sets = vec![set.clone()];
                    });
                    fields::FILL.store(0, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Extra::SavePreset => {
                let p = &self.editor.doc.pens[pen];
                let name = if self.extra.preset_name.trim().is_empty() { p.name.clone() } else { self.extra.preset_name.trim().to_owned() };
                let fill: Option<HatchSet> = self.shown().filter(|e| e.hatch.enabled && e.can_hatch()).and_then(|e| e.hatch.sets.first().cloned());
                let preset = Preset::from_pen(&name, self.extra.preset_material.trim(), p, fill.as_ref());
                let saved = presets::save(preset);
                if self.check(saved).is_some() {
                    self.extra.presets = presets::all();
                    self.extra.preset = self.extra.presets.iter().position(|p| p.name == name).unwrap_or(0);
                    self.extra.preset_name.clear();
                    self.say(false, format!("{} {name}", tr("Preset saved:")));
                }
            }
            Extra::Grid => self.modal = Some(Modal::Grid),
            Extra::BuildGrid => {
                let mut doc = self.editor.doc.clone();
                let made = self.extra.grid.build(&mut doc);
                if let Some(id) = self.check(made) {
                    let (entities, pens) = (doc.entities, doc.pens);
                    self.editor.edit("", |d| {
                        d.entities = entities;
                        d.pens = pens;
                    });
                    self.editor.select_only([id]);
                    self.modal = None;
                    let (p, s) = self.extra.grid.values();
                    let first = self.extra.grid.first_pen;
                    self.say(false, format!("{}: {} × {}, {} {first} {} {}", tr("Test grid added"), p.len(), s.len(), tr("pens"), tr("to"), first + p.len() * s.len() - 1));
                }
            }
            Extra::Fill(i) => {
                fields::FILL.store(i, std::sync::atomic::Ordering::Relaxed);
                self.typing = None;
            }

            Extra::SavePen => {
                self.dialog = true;
                let name = format!("{}.gfpen", self.editor.doc.pens[pen].name);
                return Task::perform(file("Pen settings", &["gfpen"]).set_file_name(name).save_file(), |f| Message::Extra(Extra::PenFile(true, chosen(f))));
            }
            Extra::Backup(save) => {
                if self.dialog {
                    return Task::none();
                }
                self.dialog = true;
                let d = file("LaserDesk backup", &[laserdesk_core::backup::EXTENSION]);
                let name = format!("LaserDesk settings {}.{}", laserdesk_core::backup::today(), laserdesk_core::backup::EXTENSION);
                return if save {
                    Task::perform(d.set_file_name(name).save_file(), |f| Message::Extra(Extra::BackupFile(true, chosen(f))))
                } else {
                    Task::perform(d.pick_file(), |f| Message::Extra(Extra::BackupFile(false, chosen(f))))
                };
            }
            Extra::BackupFile(save, path) => {
                self.dialog = false;
                let Some(mut path) = path else { return Task::none() };
                if save {
                    if path.extension().is_none() {
                        path.set_extension(laserdesk_core::backup::EXTENSION);
                    }
                    if let Some((n, left_out)) = self.check(laserdesk_core::backup::save(&path)) {
                        let mut words = format!("{} {n} {}\n{}\n\n{}", tr("The backup holds"), tr("files:"), path.display(), tr("The password of the website is not in it. Projects are files of their own and are not in it either."));
                        if !left_out.is_empty() {
                            words += &format!("\n\n{} {}", tr("Too large, left out:"), left_out.join(", "));
                        }
                        self.modal = Some(Modal::Note(words));
                    }
                } else if let Some((n, kept)) = self.check(laserdesk_core::backup::restore(&path)) {
                    self.modal = Some(Modal::Note(format!("{n} {}\n\n{}\n{}", tr("files were restored. Close LaserDesk and start it again now, so that all settings are used."), tr("The settings from before are kept here:"), kept.display())));
                }
            }
            Extra::LoadPen => {
                self.dialog = true;
                return Task::perform(file("Pen settings", &["gfpen"]).pick_file(), |f| Message::Extra(Extra::PenFile(false, chosen(f))));
            }
            Extra::PenFile(save, path) => {
                self.dialog = false;
                let Some(mut path) = path else { return Task::none() };
                if save {
                    if path.extension().is_none() {
                        path.set_extension("gfpen");
                    }
                    let r = PenFile::save(&self.editor.doc.pens[pen], &path);
                    if self.check(r).is_some() {
                        self.say(false, format!("{} {}", tr("Saved"), path.display()));
                    }
                } else {
                    let got = PenFile::load(&path, &self.editor.doc.pens[pen]);
                    if let Some(p) = self.check(got) {
                        self.editor.edit("", |d| d.pens[pen] = p);
                    }
                }
            }
            Extra::Export(png) => {
                self.dialog = true;
                let d = if png { file("Picture", &["png"]).set_file_name("job.png") } else { file("Drawing", &["svg"]).set_file_name("job.svg") };
                return Task::perform(d.save_file(), move |f| Message::Extra(Extra::ExportTo(png, chosen(f))));
            }
            Extra::ExportTo(png, path) => {
                self.dialog = false;
                let Some(mut path) = path else { return Task::none() };
                if path.extension().is_none() {
                    path.set_extension(if png { "png" } else { "svg" });
                }
                let job = Job::compile(&self.editor.doc, &self.settings, None);
                let written = job.and_then(|j| {
                    if j.is_empty() {
                        return Err(Error(tr("There is nothing to mark, so there is nothing to export").into()));
                    }
                    let data = if png { export::png(&j, 10.0)? } else { export::svg(&j).into_bytes() };
                    std::fs::write(&path, data).map_err(|e| Error(format!("{} {e}", tr("The file could not be written:"))))
                });
                if self.check(written).is_some() {
                    self.say(false, format!("{} {}", tr("Saved"), path.display()));
                }
            }
            Extra::Convert => {
                self.dialog = true;
                return Task::perform(file("EZCAD files", &["ezd", "EZD"]).set_title(tr("Choose the EZCAD files")).pick_files(), |f| {
                    Message::Extra(Extra::ConvertFiles(f.map(|f| f.iter().map(|f| f.path().into()).collect())))
                });
            }
            Extra::ConvertFiles(files) => {
                let Some(files) = files.filter(|f| !f.is_empty()) else {
                    self.dialog = false;
                    return Task::none();
                };
                let mut d = rfd::AsyncFileDialog::new().set_title(tr("Save the LaserDesk projects in"));
                if let Some(dir) = files[0].parent() {
                    d = d.set_directory(dir);
                }
                return Task::perform(d.pick_folder(), move |f| Message::Extra(Extra::ConvertTo(files.clone(), chosen(f))));
            }
            Extra::ConvertTo(files, to) => {
                self.dialog = false;
                let Some(to) = to else { return Task::none() };
                let done = ezd::convert_files(&files, &to, self.settings.image_dpi);
                let good = done.iter().filter(|d| d.1.is_ok()).count();
                let mut words = format!("{good} {}\n{}", tr("files converted into:"), to.display());
                let bad: Vec<String> = done.iter().filter_map(|(name, r)| r.as_ref().err().map(|e| format!("{name}: {e}"))).collect();
                if !bad.is_empty() {
                    words += &format!("\n\n{}\n{}", tr("Could not convert:"), bad.join("\n"));
                }
                for (name, r) in done.iter().filter(|d| d.1.is_ok()) {
                    self.say(false, format!("{name}: {}", r.as_deref().unwrap_or_default()));
                }
                self.modal = Some(Modal::Note(words));
            }
            Extra::TraceSet(o) => self.extra.trace = o,
            Extra::Trace => {
                let Some(e) = self.shown().cloned() else { return Task::none() };
                let Kind::Image(picture) = &e.kind else { return Task::none() };
                if let Some(shape) = self.check(picture.traced(&self.extra.trace)) {
                    let lines = shape.len();
                    let mut outline = laserdesk_core::entity::Entity::new(Kind::Path(laserdesk_core::entity::PathParams { polylines: std::sync::Arc::new(shape) }), format!("{} {}", e.name, tr("outline")), e.pen);
                    outline.transform = e.transform;
                    // the picture stays in the project, but only the outline is marked from now on
                    let id = e.id.clone();
                    self.editor.edit("", |d| if let Some(e) = d.find_mut(&id) { e.mark_enabled = false });
                    self.editor.add(vec![outline]);
                    self.modal = None;
                    self.say(false, format!("{lines} {}", tr("outlines made. The picture itself is not marked any more; delete it if you do not need it.")));
                }
            }
            Extra::ReplacePicture => {
                self.dialog = true;
                return Task::perform(file("Pictures", &laserdesk_core::import::PICTURES).pick_file(), |f| Message::Extra(Extra::Picture(chosen(f))));
            }
            Extra::Picture(path) => {
                self.dialog = false;
                let Some(path) = path else { return Task::none() };
                let Some(Kind::Image(old)) = self.shown().map(|e| e.kind.clone()) else { return Task::none() };
                let new = std::fs::read(&path).map_err(|e| Error(format!("{} {e}", tr("The picture could not be opened:")))).and_then(|d| old.replaced(&d));
                if let Some(new) = self.check(new) {
                    let id = self.shown().map(|e| e.id.clone()).unwrap_or_default();
                    self.editor.edit("", |d| if let Some(e) = d.find_mut(&id) { e.kind = Kind::Image(new) });
                }
            }

            Extra::Help => self.modal = Some(Modal::Help),
            Extra::About => self.modal = Some(Modal::About),
            Extra::Commands => {
                self.extra.command.clear();
                self.modal = Some(Modal::Commands);
                return iced::widget::operation::focus("command");
            }
            Extra::Run(i) => {
                self.modal = None;
                if let Some((_, _, m)) = commands().into_iter().nth(i) {
                    return match m {
                        // these three flip
                        Message::Flag(f, _) => {
                            let on = self.flag(f).unwrap_or(false);
                            self.update(Message::Flag(f, !on))
                        }
                        m => self.update(m),
                    };
                }
            }

            Extra::Insert(token) => {
                let token = if self.words.text().trim_end_matches('\n').is_empty() || self.words.text().trim_end_matches('\n') == "TEXT" {
                    // the first text of a new object is replaced
                    self.words = iced::widget::text_editor::Content::with_text(&token);
                    token
                } else {
                    let all = format!("{}{token}", self.words.text().trim_end_matches('\n'));
                    self.words = iced::widget::text_editor::Content::with_text(&all);
                    all
                };
                self.editor.each("", |e| if let Kind::Text(t) = &mut e.kind { t.text.clone_from(&token) });
            }
            Extra::Status(s) => self.extra.status = s,
            Extra::FieldSize(v) => self.draft.field_size = v,
            Extra::Turn(degrees) => {
                if self.state == State::Idle {
                    let r = self.laser.turn(&self.draft, degrees);
                    self.check(r);
                }
            }
            Extra::AngleStep => {
                let steps = drafting::ANGLE_STEPS;
                let at = steps.iter().position(|s| *s == self.extra.angle_step).unwrap_or(0);
                self.extra.angle_step = steps[(at + 1) % steps.len()];
                let words = if self.extra.angle_step > 0.0 { format!("{} {}°", tr("Lines snap to steps of"), self.extra.angle_step) } else { tr("Lines are free again").into() };
                self.say(false, words);
            }
            Extra::ShowInbox => self.tab = Tab::Inbox,
            Extra::FillTab => return self.extra(Extra::Small(Small::Fill)),
            Extra::Ribbon(r) => {
                self.extra.ribbon = r;
                if r != Ribbon::Object {
                    self.extra.ribbon_before = r;
                }
            }
            Extra::Small(s) => {
                let needs_selection = !matches!(s, Small::Serial | Small::GridSnap);
                if needs_selection && self.editor.selected.is_empty() {
                    self.say(true, tr("Select an object first, then use this tool"));
                } else {
                    self.modal = Some(Modal::Small(s));
                }
            }
            Extra::TypeOnField => self.start_inline(false),
            Extra::InlineDone => self.end_inline(true),
            Extra::InlineCancel => self.end_inline(false),
            Extra::CloseAnd(then) => {
                self.modal = None;
                return self.update(*then);
            }
            Extra::Simple(on) => {
                self.extra.simple = on;
                self.save_look();
                if on {
                    return self.extra(Extra::PenToAll);
                }
            }
            Extra::Fold(i) => {
                if let Some(o) = self.extra.open.get_mut(i) {
                    *o = !*o;
                }
                self.save_look();
            }
            Extra::PenToAll => {
                fn all(e: &mut laserdesk_core::entity::Entity, pen: usize) {
                    e.pen = pen;
                    if let Kind::Group(g) = &mut e.kind {
                        g.children.iter_mut().for_each(|c| all(c, pen));
                    }
                }
                self.editor.edit("", |d| d.entities.iter_mut().for_each(|e| all(e, pen)));
                self.editor.pen = pen;
                if !self.editor.doc.entities.is_empty() {
                    self.say(false, format!("{} {pen} ({})", tr("All objects now use pen"), tr("Ctrl+Z to undo")));
                }
            }
            Extra::PenToSelection => {
                if self.editor.selected.is_empty() {
                    self.say(true, tr("Select an object first, then use this tool"));
                } else {
                    self.editor.each("", |e| e.pen = pen);
                }
            }
            Extra::Step(n, by) => {
                if let Some((v, _)) = self.number(n) {
                    let (low, high) = fields::range(n);
                    let to = (((v + by) * 1e6).round() / 1e6).clamp(low, high);
                    if self.fits(n, to) {
                        self.typing = None;
                        self.set_number(n, to);
                    }
                }
            }
            Extra::Angle(step) => {
                self.extra.angle_step = step;
                let words = if step > 0.0 { format!("{} {}°", tr("Angle snap:"), fields::show(step)) } else { format!("{} {}", tr("Angle snap:"), tr("free")) };
                self.say(false, words);
            }
            Extra::Lens(size) => {
                if self.state.is_busy() {
                    self.say(true, tr("Stop the laser first (F4)"));
                } else {
                    let mut s = self.settings.clone();
                    s.field_size = size;
                    let r = self.use_settings(s);
                    self.check(r);
                }
            }
            Extra::Slide(by) => return iced::widget::operation::scroll_by(RIBBON, iced::widget::scrollable::AbsoluteOffset { x: by, y: 0.0 }),
            Extra::FindTag(id) => {
                self.tab = Tab::Inbox;
                self.extra.search.clear();
                self.extra.status.clear();
                return self.update(Message::More(More::Choose(id)));
            }
            Extra::Find(id) => {
                self.modal = None;
                self.editor.select_only([id]);
                return self.update(Message::Do(Do::ZoomSelected));
            }
        }
        Task::none()
    }

    /// Delete one of the user's presets, once they agreed.
    pub fn delete_preset(&mut self, name: &str) {
        let r = presets::delete(name);
        if self.check(r).is_some() {
            self.extra.presets = presets::all();
            self.extra.preset = 0;
        }
    }

    // ------------------------------------------------------------ boxes

    pub fn extra_number(&self, n: Num) -> Option<(f64, bool)> {
        let g = &self.extra.grid;
        Some(match n {
            Num::PenNo => (self.edited_pen as f64, true),
            Num::BoardNo => (self.draft.machine_index as f64, true),
            Num::GridPowerFrom => (g.power_from, false),
            Num::GridPowerTo => (g.power_to, false),
            Num::GridCols => (g.columns.into(), true),
            Num::GridSpeedFrom => (g.speed_from, false),
            Num::GridSpeedTo => (g.speed_to, false),
            Num::GridRows => (g.rows.into(), true),
            Num::GridFreq => (g.frequency, false),
            Num::GridPulse => (g.pulse_width, false),
            Num::GridCell => (g.cell, false),
            Num::PartWidth | Num::PartHeight => (self.part_number(n)?, false),
            Num::GridGap => (g.gap, false),
            Num::GridLine => (g.hatch_spacing, false),
            Num::GridAngle => (g.hatch_angle, false),
            Num::GridFirst => (g.first_pen as f64, true),
            Num::GridLabelPen => (g.label_pen as f64, true),
            Num::GridLabelHeight => (g.label_height, false),
            _ => return None,
        })
    }

    /// `false` when the box belongs to something else.
    pub fn set_extra_number(&mut self, n: Num, v: f64) -> bool {
        if self.set_part_number(n, v) {
            return true;
        }
        let g = &mut self.extra.grid;
        match n {
            Num::PenNo => {
                self.edited_pen = v as usize;
                self.editor.pen = v as usize;
            }
            Num::BoardNo => self.draft.machine_index = v as usize,
            Num::GridPowerFrom => g.power_from = v,
            Num::GridPowerTo => g.power_to = v,
            Num::GridCols => g.columns = v as u32,
            Num::GridSpeedFrom => g.speed_from = v,
            Num::GridSpeedTo => g.speed_to = v,
            Num::GridRows => g.rows = v as u32,
            Num::GridFreq => g.frequency = v,
            Num::GridPulse => g.pulse_width = v,
            Num::GridCell => g.cell = v,
            Num::GridGap => g.gap = v,
            Num::GridLine => g.hatch_spacing = v,
            Num::GridAngle => g.hatch_angle = v,
            Num::GridFirst => g.first_pen = v as usize,
            Num::GridLabelPen => g.label_pen = v as usize,
            Num::GridLabelHeight => g.label_height = v,
            _ => return false,
        }
        true
    }

    pub fn extra_flag(&self, f: Flag) -> Option<bool> {
        Some(match f {
            Flag::GridLabels => self.extra.grid.labels,
            Flag::ShowGrid => self.extra.show_grid,
            Flag::ShowFill => self.extra.show_fill,
            Flag::Guides => self.extra.guides,
            Flag::Sound => self.extra.sound,
            Flag::Arabic => crate::tr::is_arabic(),
            Flag::Hidden => !self.shown()?.visible,
            Flag::SetOn => {
                let e = self.shown()?;
                e.hatch.sets.get(fields::fill()).is_some_and(|s| s.enabled)
            }
            _ => return None,
        })
    }

    /// `false` when the box belongs to something else.
    pub fn set_extra_flag(&mut self, f: Flag, on: bool) -> bool {
        match f {
            Flag::GridLabels => self.extra.grid.labels = on,
            Flag::ShowGrid => {
                self.extra.show_grid = on;
                self.caches.grid.clear();
            }
            Flag::ShowFill => self.extra.show_fill = on,
            Flag::Sound => {
                self.extra.sound = on;
                self.save_look();
            }
            Flag::Arabic => {
                crate::tr::set_arabic(on);
                self.save_look();
            }
            Flag::Guides => {
                self.extra.guides = on;
                self.extra.guide_lines.clear();
            }
            Flag::Hidden => self.editor.each("", |e| e.visible = !on),
            Flag::SetOn => {
                let i = fields::fill();
                self.editor.each("", |e| {
                    if !e.can_hatch() {
                        return;
                    }
                    // the fills before this one have to exist; they stay off
                    while e.hatch.sets.len() <= i {
                        let angle = 45.0 * e.hatch.sets.len() as f64;
                        e.hatch.sets.push(HatchSet { enabled: false, angle, ..Default::default() });
                    }
                    e.hatch.sets[i].enabled = on;
                    while e.hatch.sets.len() > 1 && e.hatch.sets.last().is_some_and(|s| !s.enabled) {
                        e.hatch.sets.pop();
                    }
                });
            }
            _ => return false,
        }
        true
    }

    pub fn extra_text(&mut self, t: Txt, s: String) -> bool {
        match t {
            Txt::PresetName => self.extra.preset_name = s,
            Txt::PresetMaterial => self.extra.preset_material = s,
            Txt::Search => self.extra.search = s,
            Txt::Command => self.extra.command = s,
            Txt::History => self.history.find = s,
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------ files

    /// Open an EZCAD file as a new project. Save then asks for a name, so the .ezd file stays as it is.
    pub fn open_ezd(&mut self, path: &std::path::Path) {
        let got = laserdesk_core::import::import_with(path, 0, &self.settings.pictures(), false);
        let Some(i) = self.check(got) else { return };
        let mut doc = laserdesk_core::document::Document::default();
        let pens = ezd::apply_pens(&i.ezd_pens, &i.entities, &mut doc.pens);
        let count = i.entities.len();
        doc.entities = i.entities;
        self.editor.open(doc);
        self.editor.changed = true;
        self.forget_tags();
        self.typing = None;
        self.view = View::Fit(self.editor.doc.bounds().map_or_else(|| field_bounds(self.settings.field_size), |b| Bounds::union(Some(b), Some(field_bounds(self.settings.field_size))).unwrap_or(b)));
        self.caches.grid.clear();
        self.say(false, format!("{}: {count} {}, {pens} {}", path.file_name().unwrap_or_default().to_string_lossy(), tr("objects"), tr("pens with speed, power and frequency")));
        if !i.warnings.is_empty() {
            self.modal = Some(Modal::Note(format!("{}\n\n{}", tr("The file was opened, but not everything in it could be used:"), i.warnings.join("\n"))));
        }
    }

    // ------------------------------------------------------------ drawing with typed sizes

    /// Does the tool make a shape from a start point and a second point?
    fn two_points(&self) -> bool {
        matches!(self.tool, Tool::Rect | Tool::Ellipse | Tool::Circle | Tool::Polygon | Tool::Star | Tool::Spiral)
    }

    /// The names of the two boxes next to the pointer, when the tool takes typed sizes now.
    pub fn typed_names(&self) -> Option<[&'static str; 2]> {
        let started = !matches!(self.act, Act::None);
        Some(match self.tool {
            Tool::Rect | Tool::Ellipse if started => ["W", "H"],
            Tool::Circle | Tool::Polygon | Tool::Star | Tool::Spiral if started => ["R", "Ø"],
            Tool::Line | Tool::MoveBy | Tool::CopyBy if started => ["Length", "Angle"],
            Tool::RotateBy if started => ["Angle", ""],
            Tool::Rect | Tool::Ellipse | Tool::Circle | Tool::Polygon | Tool::Star | Tool::Spiral | Tool::Line | Tool::Point | Tool::Text | Tool::ArcText | Tool::Code => ["X", "Y"],
            _ => return None,
        })
    }

    /// Where the second point goes for the pointer at `mouse` and the typed sizes.
    pub fn target(&self, from: Pt, mouse: Pt) -> Pt {
        let t = &self.extra.typed;
        let (a, b) = (t.value(0), t.value(1));
        match self.tool {
            Tool::Rect | Tool::Ellipse => drafting::corner_target(from, mouse, a, b),
            Tool::Circle | Tool::Polygon | Tool::Star | Tool::Spiral if a.is_some() || b.is_some() => {
                let r = drafting::circle_radius(from, mouse, a, b);
                let d = g::dist(from, mouse);
                if d < 1e-9 { [from[0] + r, from[1]] } else { [from[0] + (mouse[0] - from[0]) * r / d, from[1] + (mouse[1] - from[1]) * r / d] }
            }
            Tool::Line | Tool::MoveBy | Tool::CopyBy => {
                // a snap point wins over the angle steps, a typed value over both
                let step = if self.snapped.is_some() { 0.0 } else { self.extra.angle_step };
                drafting::line_target(from, mouse, step, a, b).0
            }
            _ => mouse,
        }
    }

    /// The angle the selection is turned by, around `base`.
    fn turn(&self, base: Pt, mouse: Pt) -> f64 {
        self.extra.typed.value(0).unwrap_or_else(|| {
            let raw = drafting::angle_of(mouse[0] - base[0], mouse[1] - base[1]);
            drafting::snap_angle(raw, if self.snapped.is_some() { 0.0 } else { self.extra.angle_step })
        })
    }

    /// Keep what is being drawn in step with the pointer and the typed sizes.
    pub fn follow(&mut self, mouse: Pt) {
        match self.act.clone() {
            Act::Draw { from, .. } => self.act = Act::Draw { from, to: self.target(from, mouse) },
            Act::Points { done, .. } if self.tool == Tool::Line => {
                let next = done.last().map_or(mouse, |&last| self.target(last, mouse));
                self.act = Act::Points { done, next };
            }
            Act::Base { base, .. } => {
                let (to, by) = if self.tool == Tool::RotateBy {
                    (mouse, Matrix::rotate(self.turn(base, mouse)).about(base[0], base[1]))
                } else {
                    let to = self.target(base, mouse);
                    (to, Matrix::translate(to[0] - base[0], to[1] - base[1]))
                };
                self.act = Act::Base { base, to, by };
            }
            _ => {}
        }
    }

    /// A click with one of the tools that work on the selection. `true` when the click was used.
    pub fn base_click(&mut self, at: Pt, zoom: f64) -> bool {
        if !matches!(self.tool, Tool::MoveBy | Tool::CopyBy | Tool::RotateBy | Tool::OffsetSide) {
            return false;
        }
        if self.editor.selected.is_empty() {
            // nothing chosen yet: the first click chooses
            match self.editor.hit(at, 5.0 / zoom).map(|e| e.id.clone()) {
                Some(id) => self.editor.select_only([id]),
                None => self.say(true, tr("Select an object first, then use this tool")),
            }
            return true;
        }
        if self.tool == Tool::OffsetSide {
            let ctx = self.editor.doc.context();
            let inside = self.editor.doc.entities.iter().filter(|e| self.editor.is_selected(e)).any(|e| e.shape(&ctx).is_ok_and(|s| g::point_in_shape(at, &s)));
            let d = self.desk.cad.offset;
            let r = self.editor.offset(if inside { -d } else { d });
            self.check(r);
            self.tool = Tool::Select;
            return true;
        }
        match self.act.clone() {
            Act::Base { .. } => {
                self.follow(at);
                self.finish_base();
            }
            _ => {
                self.extra.typed.clear();
                self.act = Act::Base { base: at, to: at, by: Matrix::default() };
            }
        }
        true
    }

    fn finish_base(&mut self) {
        let Act::Base { by, .. } = std::mem::take(&mut self.act) else { return };
        self.extra.typed.clear();
        self.extra.guide_lines.clear();
        if by == Matrix::default() {
            return;
        }
        if self.tool == Tool::CopyBy {
            self.editor.copy_moved(by);
        } else {
            self.editor.transform("", by);
        }
        self.tool = Tool::Select;
    }

    /// Enter: use the typed sizes. `true` when there was something to finish.
    pub fn commit_typed(&mut self) -> bool {
        let t = self.extra.typed.clone();
        let mouse = self.pointer.unwrap_or_default();
        match self.act.clone() {
            Act::Draw { from, .. } if self.two_points() && (t.has_input() || self.extra.placing) => {
                self.act = Act::Draw { from, to: self.target(from, mouse) };
                self.finish_shape();
                true
            }
            Act::Points { mut done, .. } if self.tool == Tool::Line && t.has_input() => {
                if let Some(&last) = done.last() {
                    done.push(self.target(last, mouse));
                }
                self.act = Act::Points { done, next: mouse };
                self.extra.typed.clear();
                true
            }
            Act::Base { .. } if t.has_input() => {
                self.follow(mouse);
                self.finish_base();
                true
            }
            Act::None if t.has_input() && self.typed_names() == Some(["X", "Y"]) => {
                let at = [t.value(0).unwrap_or(mouse[0]), t.value(1).unwrap_or(mouse[1])];
                self.extra.typed.clear();
                let zoom = self.extra.zoom;
                self.press(at, zoom, false);
                if self.two_points() {
                    self.extra.placing = true;
                }
                true
            }
            _ => false,
        }
    }

    /// Make the shape that is being drawn.
    pub fn finish_shape(&mut self) {
        self.extra.placing = false;
        self.extra.typed.clear();
        self.extra.guide_lines.clear();
        if let Act::Draw { from, to } = std::mem::take(&mut self.act)
            && let Some(e) = crate::editor::shape(self.tool, from, to, self.keys.shift(), self.editor.pen)
        {
            self.editor.add(vec![e]);
            self.tool = Tool::Select;
        }
    }

    /// A key while a drawing tool is in use. `true` when the key was for the typed sizes.
    pub fn typed_key(&mut self, key: &iced::keyboard::Key, text: Option<&str>) -> bool {
        use iced::keyboard::{Key, key::Named};
        if self.typed_names().is_none() {
            return false;
        }
        let used = match key.as_ref() {
            Key::Named(Named::Tab) => {
                self.extra.typed.next();
                true
            }
            Key::Named(Named::Backspace) => self.extra.typed.backspace() || self.line_back(),
            Key::Named(Named::Enter) => return self.commit_typed(),
            _ if text.is_some_and(|s| s.eq_ignore_ascii_case("c")) && self.line_close() => true,
            _ => text.is_some_and(|s| self.extra.typed.type_text(s)),
        };
        if used && let Some(p) = self.pointer {
            self.follow(p);
        }
        used
    }

    /// Backspace while drawing a line takes the last piece away again.
    fn line_back(&mut self) -> bool {
        if self.tool != Tool::Line {
            return false;
        }
        match &mut self.act {
            Act::Points { done, .. } if done.len() > 1 => {
                done.pop();
                true
            }
            Act::Points { .. } => {
                self.act = Act::None;
                true
            }
            _ => false,
        }
    }

    /// C while drawing a line joins it to its start and finishes it.
    fn line_close(&mut self) -> bool {
        if self.tool != Tool::Line {
            return false;
        }
        match &mut self.act {
            Act::Points { done, .. } if done.len() >= 3 => {
                done.push(done[0]);
                self.extra.typed.clear();
                self.end_line();
                true
            }
            _ => false,
        }
    }

    /// Remember how the pens panel looks.
    fn save_look(&mut self) {
        let x = &self.extra;
        let v = serde_json::json!({ "simple": x.simple, "preset": x.open[0], "pen": x.open[1], "timing": x.open[2], "wobble": x.open[3], "sound": x.sound, "arabic": crate::tr::is_arabic() });
        let file = look_file();
        let r = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, v.to_string()));
        if let Err(e) = r {
            self.say(true, format!("{}: {e}", file.display()));
        }
    }

    // ------------------------------------------------------------ typing on the field

    /// Start typing the selected text on the field. `new`: the text was just made by a click.
    pub fn start_inline(&mut self, new: bool) {
        let Some((id, before)) = self.shown().and_then(|e| match &e.kind {
            Kind::Text(t) => Some((e.id.clone(), t.text.clone())),
            _ => None,
        }) else {
            self.say(true, tr("Select a text first"));
            return;
        };
        self.editor.select_only([id.clone()]);
        self.sync_words();
        // typing replaces the word a new text starts with, and goes on behind the words of an old one
        use iced::widget::text_editor::{Action, Motion};
        self.words.perform(if new { Action::SelectAll } else { Action::Move(Motion::DocumentEnd) });
        self.extra.inline = Some(Inline { id, new, before });
        self.extra.focus_words = true;
        self.tool = Tool::Select;
    }

    /// Finish typing on the field. `keep` = Enter or a click beside it, otherwise Esc.
    pub fn end_inline(&mut self, keep: bool) {
        let Some(Inline { id, new, before }) = self.extra.inline.take() else { return };
        let now = self.editor.doc.entities.iter().find(|e| e.id == id).and_then(|e| match &e.kind {
            Kind::Text(t) => Some(t.text.clone()),
            _ => None,
        });
        let Some(now) = now else { return };
        let empty = now.trim().is_empty();
        if new && (!keep || empty) {
            self.editor.select_only([id]);
            self.editor.delete();
        } else if !keep || empty {
            self.editor.select_only([id]);
            self.editor.each("words", |e| if let Kind::Text(t) = &mut e.kind { t.text.clone_from(&before) });
        }
        self.sync_words();
    }

    /// Where a place on the field is on screen, counted from the top left corner of the field view.
    pub fn spot(&self, at: Pt) -> Option<iced::Point> {
        let (world, spot) = self.extra.anchor?;
        let z = self.extra.zoom;
        Some(iced::Point::new(spot.x + ((at[0] - world[0]) * z) as f32, spot.y - ((at[1] - world[1]) * z) as f32))
    }

    /// The ribbon shows the settings of what was just selected, and goes back when nothing is.
    pub fn follow_selection(&mut self) {
        let now = (self.editor.selected.len(), self.shown().map(|e| e.id.clone()));
        if now == self.extra.selection_was {
            return;
        }
        if now.0 == 0 {
            if self.extra.ribbon == Ribbon::Object {
                self.extra.ribbon = self.extra.ribbon_before;
            }
            if self.extra.inline.is_some() {
                self.end_inline(true);
            }
        } else {
            // as in 0.23: the tab opens when another kind of thing is selected, not on every click
            let key = if now.0 > 1 { Some("Selection") } else { self.shown().map(|e| own_tab(&e.kind)) };
            if key != self.extra.own_tab {
                self.extra.ribbon = Ribbon::Object;
            }
            if self.extra.inline.as_ref().is_some_and(|i| Some(&i.id) != now.1.as_ref()) {
                self.end_inline(true);
            }
        }
        if self.editor.selected.is_empty() {
            self.extra.own_tab = None;
        } else {
            self.extra.own_tab = if self.editor.selected.len() > 1 { Some("Selection") } else { self.shown().map(|e| own_tab(&e.kind)) };
        }
        self.extra.selection_was = (self.editor.selected.len(), self.shown().map(|e| e.id.clone()));
    }

    // ------------------------------------------------------------ smart guides

    /// Line `b` up with the edges and middles of the other objects and of the field.
    /// Gives how far to move it; the lines found are kept for drawing.
    pub fn guide(&mut self, b: Bounds, zoom: f64, moving: bool) -> (f64, f64) {
        self.extra.guide_lines.clear();
        if !self.extra.guides {
            return (0.0, 0.0);
        }
        let near = 6.0 / zoom;
        let mut best: [Option<(f64, f64)>; 2] = [None, None];
        let others = self.editor.doc.entities.iter().zip(&self.editor.drawn).filter(|(e, _)| e.visible && !(moving && self.editor.is_selected(e)));
        let field = Bounds { x0: 0.0, y0: 0.0, x1: 0.0, y1: 0.0 };
        for o in others.filter_map(|(_, d)| d.bounds).chain([field]).take(400) {
            let pairs = [
                ([b.x0, b.center()[0], b.x1], [o.x0, o.center()[0], o.x1]),
                ([b.y0, b.center()[1], b.y1], [o.y0, o.center()[1], o.y1]),
            ];
            for (axis, (mine, theirs)) in pairs.into_iter().enumerate() {
                for m in mine {
                    for t in theirs {
                        let d = t - m;
                        if d.abs() < near && best[axis].is_none_or(|(old, _)| d.abs() < old.abs()) {
                            best[axis] = Some((d, t));
                        }
                    }
                }
            }
        }
        if let Some((_, x)) = best[0] {
            self.extra.guide_lines.push((true, x));
        }
        if let Some((_, y)) = best[1] {
            self.extra.guide_lines.push((false, y));
        }
        (best[0].map_or(0.0, |b| b.0), best[1].map_or(0.0, |b| b.0))
    }

    /// The frame the red light draws now, for the field.
    pub fn light_frame(&self) -> Option<Bounds> {
        if !matches!(self.state, State::Light | State::Marking | State::Paused | State::Waiting) {
            return None;
        }
        let only = self.selected_only && !self.editor.selected.is_empty();
        self.editor.doc.entities.iter().zip(&self.editor.drawn)
            .filter(|(e, _)| e.mark_enabled && (!only || self.editor.is_selected(e)))
            .map(|(_, d)| d.bounds)
            .fold(None, Bounds::union)
    }

    /// Delete of the user's own preset, asked first.
    pub fn ask_delete_preset(&self) -> Option<More> {
        let p = self.extra.presets.get(self.extra.preset)?;
        (!p.builtin).then(|| More::Ask(Sure::Preset(p.name.clone())))
    }
}

/// Name of the ribbon tab for one selected object, as in LaserDesk 0.23.
pub fn own_tab(k: &Kind) -> &'static str {
    match k {
        Kind::Text(_) => "Text",
        Kind::Barcode(_) => "Barcode",
        Kind::Image(_) => "Photo",
        Kind::Group(_) => "Group",
        _ => "Shape",
    }
}
