//! The new commands, driven the way the window drives them: with messages. File windows are left out,
//! their answers are sent directly.

use crate::canvas::Mouse;
use crate::editor::Tool;
use crate::extra::{Extra, commands};
use crate::fields::{self, Flag, Num, Txt};
use crate::tools::More;
use crate::{App, Do, Message, Modal};
use iced::keyboard::{Key, Modifiers, key::Named};
use laserdesk_core::entity::{Context, Entity, Kind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// One at a time: the settings folder and the chosen fill are shared.
static LOCK: Mutex<()> = Mutex::new(());

pub fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laserdesk-app-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn app() -> (App, MutexGuard<'static, ()>) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    laserdesk_core::laser::settings::set_config_dir(folder().join("config"));
    fields::FILL.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut app = App::new().0;
    // the test runner's own arguments are not a project to open
    app.modal = None;
    crate::tr::set_arabic(false);
    (app, guard)
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::Key(Key::Character(c.to_string().into()), Modifiers::empty(), false));
    }
}

fn key(app: &mut App, k: Named) {
    let _ = app.update(Message::Key(Key::Named(k), Modifiers::empty(), false));
}

fn click(app: &mut App, at: [f64; 2]) {
    let _ = app.update(Message::Mouse(Mouse::To { at, zoom: 5.0, spot: iced::Point::ORIGIN }));
    let _ = app.update(Message::Mouse(Mouse::Down { at, zoom: 5.0, twice: false, spot: iced::Point::ORIGIN }));
    let _ = app.update(Message::Mouse(Mouse::Up));
}

pub fn go(app: &mut App, m: Extra) {
    let _ = app.update(Message::Extra(m));
}

fn bounds(app: &App, i: usize) -> [f64; 4] {
    let b = app.editor.doc.entities[i].bounds(&Context::default()).unwrap().unwrap();
    [b.x0, b.y0, b.x1, b.y1].map(|v| (v * 1000.0).round() / 1000.0)
}

/// A rectangle from (0, 0) to (30, 20), selected.
pub fn rectangle(app: &mut App) {
    let _ = app.update(Message::Tool(Tool::Rect));
    click(app, [0.0, 0.0]);
    typed(app, "30");
    key(app, Named::Tab);
    typed(app, "20");
    key(app, Named::Enter);
}

/// An object of every kind.
pub fn one_of_each() -> Vec<Entity> {
    let kinds = [
        Kind::Path(Default::default()), Kind::Rect(Default::default()), Kind::Ellipse(Default::default()), Kind::Polygon(Default::default()),
        Kind::Spiral(Default::default()), Kind::Point(Default::default()), Kind::Text(Default::default()), Kind::Barcode(Default::default()),
        Kind::Image(Default::default()), Kind::Group(Default::default()),
    ];
    kinds.into_iter().map(|k| Entity::new(k, "1", 0)).collect()
}

#[test]
fn shapes_from_typed_sizes() {
    let (mut app, _lock) = app();
    app.desk.cad.snap = false;
    app.extra.guides = false;
    rectangle(&mut app);
    assert_eq!(bounds(&app, 0), [0.0, 0.0, 30.0, 20.0]);
    assert_eq!(app.tool, Tool::Select);

    // a circle by its diameter, in the second box; the letter chooses the tool
    typed(&mut app, "c");
    assert_eq!(app.tool, Tool::Circle);
    click(&mut app, [50.0, 5.0]);
    key(&mut app, Named::Tab);
    typed(&mut app, "٢٠/2");
    key(&mut app, Named::Enter);
    let Kind::Ellipse(c) = &app.editor.doc.entities[1].kind else { panic!() };
    assert_eq!((c.cx, c.cy, c.rx, c.ry), (50.0, 5.0, 5.0, 5.0));

    // a line: a start typed as X and Y, then length and angle, Enter ends it
    typed(&mut app, "l");
    typed(&mut app, "-10");
    key(&mut app, Named::Tab);
    typed(&mut app, "-10");
    key(&mut app, Named::Enter);
    typed(&mut app, "25");
    key(&mut app, Named::Tab);
    typed(&mut app, "90");
    key(&mut app, Named::Enter);
    key(&mut app, Named::Enter);
    assert_eq!(bounds(&app, 2), [-10.0, -10.0, -10.0, 15.0]);

    // two clicks without typing make a shape too, and Escape gives up
    typed(&mut app, "r");
    click(&mut app, [-40.0, -40.0]);
    click(&mut app, [-30.0, -35.0]);
    assert_eq!(bounds(&app, 3), [-40.0, -40.0, -30.0, -35.0]);
    typed(&mut app, "r");
    click(&mut app, [0.0, 40.0]);
    key(&mut app, Named::Escape);
    click(&mut app, [0.0, 45.0]);
    assert_eq!(app.editor.doc.entities.len(), 4);
}

#[test]
fn lines_follow_the_angle_steps() {
    let (mut app, _lock) = app();
    app.desk.cad.snap = false;
    app.extra.guides = false;
    key(&mut app, Named::F8);
    assert_eq!(app.extra.angle_step, 90.0);
    let _ = app.update(Message::Tool(Tool::Line));
    click(&mut app, [0.0, 0.0]);
    click(&mut app, [10.0, 1.5]);
    click(&mut app, [11.0, 8.0]);
    key(&mut app, Named::Enter);
    let Kind::Path(p) = &app.editor.doc.entities[0].kind else { panic!() };
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    assert!(near(p.polylines[0][1], [10.0, 0.0]) && near(p.polylines[0][2], [10.0, 8.0]), "{:?}", p.polylines);
}

#[test]
fn line_keys() {
    let (mut app, _lock) = app();
    app.desk.cad.snap = false;
    app.extra.guides = false;
    let _ = app.update(Message::Tool(Tool::Line));
    for at in [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [30.0, 30.0]] {
        click(&mut app, at);
    }
    // Backspace takes the last piece away, C joins the line to its start
    key(&mut app, Named::Backspace);
    typed(&mut app, "c");
    let Kind::Path(p) = &app.editor.doc.entities[0].kind else { panic!() };
    assert_eq!(p.polylines[0], [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]]);
    assert_eq!(app.tool, Tool::Select);

    // Esc keeps what was drawn
    let _ = app.update(Message::Tool(Tool::Line));
    click(&mut app, [0.0, 20.0]);
    click(&mut app, [5.0, 20.0]);
    key(&mut app, Named::Escape);
    assert_eq!(app.editor.doc.entities.len(), 2);
    // and C with only two points is the circle tool, not a closed line
    let _ = app.update(Message::Tool(Tool::Line));
    click(&mut app, [0.0, 40.0]);
    key(&mut app, Named::Backspace);
    assert_eq!(app.editor.doc.entities.len(), 2);
}

#[test]
fn move_copy_and_turn_from_a_base_point() {
    let (mut app, _lock) = app();
    app.desk.cad.snap = false;
    app.extra.guides = false;
    rectangle(&mut app);
    typed(&mut app, "m");
    click(&mut app, [0.0, 0.0]);
    typed(&mut app, "10");
    key(&mut app, Named::Tab);
    typed(&mut app, "90");
    key(&mut app, Named::Enter);
    assert_eq!(bounds(&app, 0), [0.0, 10.0, 30.0, 30.0]);

    // a copy, placed with a second click
    typed(&mut app, "o");
    click(&mut app, [0.0, 10.0]);
    click(&mut app, [40.0, 10.0]);
    assert_eq!(app.editor.doc.entities.len(), 2);
    assert_eq!((bounds(&app, 0), bounds(&app, 1)), ([0.0, 10.0, 30.0, 30.0], [40.0, 10.0, 70.0, 30.0]));

    // the copy is selected now; turn it a quarter around its corner
    let _ = app.update(Message::Tool(Tool::RotateBy));
    click(&mut app, [40.0, 10.0]);
    typed(&mut app, "90");
    key(&mut app, Named::Enter);
    assert_eq!(bounds(&app, 1), [20.0, 10.0, 40.0, 40.0]);
    // each of them is one step for undo
    let _ = app.update(Message::Do(Do::Undo));
    let _ = app.update(Message::Do(Do::Undo));
    assert_eq!(app.editor.doc.entities.len(), 1);

    // a parallel line on the side that is clicked
    let _ = app.update(Message::Do(Do::SelectAll));
    typed(&mut app, "f");
    click(&mut app, [15.0, 20.0]);
    assert_eq!(bounds(&app, 1), [1.0, 11.0, 29.0, 29.0]);
    let _ = app.update(Message::Select(app.editor.doc.entities[0].id.clone()));
    typed(&mut app, "f");
    click(&mut app, [-20.0, 0.0]);
    assert_eq!(bounds(&app, 2), [-1.0, 9.0, 31.0, 31.0]);
}

#[test]
fn smart_guides_line_things_up() {
    let (mut app, _lock) = app();
    app.desk.cad.snap = false;
    rectangle(&mut app);
    let b = laserdesk_core::geometry::Bounds { x0: 30.4, y0: 50.0, x1: 40.4, y1: 60.0 };
    // the left edge is 0.4 mm from the right edge of the rectangle: it jumps there
    let (dx, dy) = app.guide(b, 5.0, false);
    assert!((dx + 0.4).abs() < 1e-9 && dy == 0.0);
    assert_eq!(app.extra.guide_lines, [(true, 30.0)]);
    // the selection that is being moved is not its own guide; the middle of the field always is one
    assert_eq!(app.guide(b, 5.0, true), (0.0, 0.0));
    let own = laserdesk_core::geometry::Bounds { x0: 0.3, y0: 0.2, x1: 30.3, y1: 20.2 };
    let (dx, dy) = app.guide(own, 5.0, true);
    assert!((dx + 0.3).abs() < 1e-9 && (dy + 0.2).abs() < 1e-9);
    assert_eq!(app.extra.guide_lines, [(true, 0.0), (false, 0.0)]);
    let _ = app.update(Message::Flag(Flag::Guides, false));
    assert_eq!(app.guide(b, 5.0, false), (0.0, 0.0));
    assert!(app.extra.guide_lines.is_empty());
}

#[test]
fn up_to_four_fills() {
    let (mut app, _lock) = app();
    rectangle(&mut app);
    let _ = app.update(Message::Flag(Flag::Fill, true));
    go(&mut app, Extra::Fill(2));
    assert_eq!(app.flag(Flag::SetOn), Some(false));
    let _ = app.update(Message::Flag(Flag::SetOn, true));
    let _ = app.update(Message::Num(Num::HatchAngle, "60".into()));
    let _ = app.update(Message::NumDone(Num::HatchAngle));
    let sets = &app.editor.doc.entities[0].hatch.sets;
    assert_eq!(sets.iter().map(|s| (s.enabled, s.angle)).collect::<Vec<_>>(), [(true, 0.0), (false, 45.0), (true, 60.0)]);
    // the first fill is untouched, and the laser draws two fills
    let lines = |app: &App| app.editor.doc.entities[0].toolpaths(&Context::default(), 0).unwrap().len();
    let both = lines(&app);
    let _ = app.update(Message::Flag(Flag::SetOn, false));
    assert_eq!(app.editor.doc.entities[0].hatch.sets.len(), 1);
    assert!(lines(&app) < both);
    // choosing another object shows its first fill again
    let _ = app.update(Message::Select(app.editor.doc.entities[0].id.clone()));
    assert_eq!(fields::fill(), 0);
}

#[test]
fn presets_and_test_grid() {
    let (mut app, _lock) = app();
    rectangle(&mut app);
    let deep = app.extra.presets.iter().position(|p| p.name == "Steel – deep engraving").unwrap();
    go(&mut app, Extra::Preset(deep));
    go(&mut app, Extra::ApplyPreset);
    let p = &app.editor.doc.pens[0];
    assert_eq!((p.speed, p.power, p.loop_count, p.name.as_str()), (1000.0, 100.0, 10, "Pen 0"));
    go(&mut app, Extra::PresetFill);
    let h = &app.editor.doc.entities[0].hatch;
    assert!(h.enabled && h.sets[0].spacing == 0.025 && h.sets[0].auto_rotate == 37.0);

    // the pen and the fill of the selection, kept under a name
    let _ = app.update(Message::Text(Txt::PresetName, "My steel".into()));
    let _ = app.update(Message::Text(Txt::PresetMaterial, "Steel".into()));
    go(&mut app, Extra::SavePreset);
    assert!(app.modal.is_none(), "{:?}", app.modal);
    let mine = &app.extra.presets[app.extra.preset];
    assert_eq!((mine.name.as_str(), mine.builtin, mine.summary().as_str()), ("My steel", false, "1000 mm/s · 100% · 30 kHz · ×10 · hatch 0.025 mm rotate 37°"));
    assert_eq!(laserdesk_core::presets::user().len(), 1);
    let _ = app.update(Message::More(app.ask_delete_preset().unwrap()));
    let _ = app.update(Message::More(More::Yes));
    assert!(laserdesk_core::presets::user().is_empty() && app.extra.presets.iter().all(|p| p.builtin));
    // a built-in one cannot be deleted or written over
    assert!(app.ask_delete_preset().is_none());
    let _ = app.update(Message::Text(Txt::PresetName, "Titanium – dark".into()));
    go(&mut app, Extra::SavePreset);
    assert!(matches!(app.modal, Some(Modal::Note(_))));
    app.modal = None;

    go(&mut app, Extra::Grid);
    assert_eq!(app.modal, Some(Modal::Grid));
    let _ = app.update(Message::Num(Num::GridCols, "3".into()));
    let _ = app.update(Message::Num(Num::GridFirst, "250".into()));
    go(&mut app, Extra::BuildGrid);
    assert!(matches!(app.modal, Some(Modal::Note(_))), "9 squares do not fit after pen 250");
    assert_eq!(app.editor.doc.entities.len(), 1);
    app.modal = Some(Modal::Grid);
    let _ = app.update(Message::Num(Num::GridFirst, "40".into()));
    go(&mut app, Extra::BuildGrid);
    assert!(app.modal.is_none());
    assert_eq!((app.editor.doc.entities.len(), app.editor.doc.pens[40].name.as_str(), app.editor.doc.pens[57].speed), (2, "Test P30 S300", 1800.0));
    // undo takes the squares and their pens away together
    let _ = app.update(Message::Do(Do::Undo));
    assert_eq!((app.editor.doc.entities.len(), app.editor.doc.pens[40].name.as_str()), (1, "Pen 40"));
}

#[test]
fn files() {
    let (mut app, _lock) = app();
    let dir = folder().join("files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    rectangle(&mut app);

    // a pen as a file, loaded into another pen: the colour of that pen stays when the file has none
    let _ = app.update(Message::Num(Num::Speed, "777".into()));
    go(&mut app, Extra::PenFile(true, Some(dir.join("fast"))));
    assert!(dir.join("fast.gfpen").exists());
    let _ = app.update(Message::Num(Num::PenNo, "200".into()));
    assert_eq!(app.edited_pen, 200);
    go(&mut app, Extra::PenFile(false, Some(dir.join("fast.gfpen"))));
    assert_eq!((app.editor.doc.pens[200].speed, app.editor.doc.pens[200].name.as_str()), (777.0, "Pen 0"));
    std::fs::write(dir.join("old.gfpen"), r#"{"name": "Old", "pen": {"speed": 123}}"#).unwrap();
    let colour = app.editor.doc.pens[200].color.clone();
    go(&mut app, Extra::PenFile(false, Some(dir.join("old.gfpen"))));
    assert_eq!((app.editor.doc.pens[200].speed, &app.editor.doc.pens[200].color, app.editor.doc.pens[200].name.as_str()), (123.0, &colour, "Old"));
    std::fs::write(dir.join("bad.gfpen"), "[1, 2]").unwrap();
    go(&mut app, Extra::PenFile(false, Some(dir.join("bad.gfpen"))));
    assert!(matches!(app.modal.take(), Some(Modal::Note(_))));

    // the laser lines as a drawing and as a picture
    go(&mut app, Extra::ExportTo(false, Some(dir.join("job"))));
    let svg = std::fs::read_to_string(dir.join("job.svg")).unwrap();
    assert!(svg.contains("viewBox=\"0.0000 -20.0000 30.0000 20.0000\"") && svg.contains("<polyline points=\"0.0000,-0.0000 30.0000,-0.0000 30.0000,-20.0000"), "{svg}");
    go(&mut app, Extra::ExportTo(true, Some(dir.join("job.png"))));
    let png = image::open(dir.join("job.png")).unwrap().to_rgb8();
    assert_eq!(png.dimensions(), (340, 240));
    assert_eq!((png.get_pixel(20, 100).0, png.get_pixel(100, 100).0), (app.editor.doc.pens[0].rgb(), [255; 3]));

    // EZCAD files: converted, opened and imported
    let ezd = dir.join("job.ezd");
    std::fs::write(&ezd, include_bytes!("../../core/tests/golden/sample.ezd")).unwrap();
    go(&mut app, Extra::ConvertTo(vec![ezd.clone(), dir.join("missing.ezd")], Some(dir.clone())));
    let Some(Modal::Note(words)) = app.modal.take() else { panic!() };
    assert!(words.starts_with("1 files converted") && words.contains("missing.ezd"), "{words}");
    assert_eq!(laserdesk_core::document::Document::load(&dir.join("job.gfm")).unwrap().entities.len(), 7);

    let _ = app.update(Message::Imported(Some(ezd.clone())));
    assert!(matches!(app.modal.take(), Some(Modal::Note(_))), "the delay object is named");
    assert_eq!((app.editor.doc.entities.len(), app.editor.doc.pens[1].speed, app.editor.selected.len()), (8, 1200.0, 7));
    let _ = app.update(Message::Do(Do::Undo));
    assert_eq!((app.editor.doc.entities.len(), app.editor.doc.pens[1].speed), (1, 500.0));

    let _ = app.update(Message::Opened(Some(ezd)));
    app.modal = None;
    assert_eq!((app.editor.doc.entities.len(), app.editor.doc.pens[1].loop_count), (7, 3));
    // Save asks for a name, so the EZCAD file is never written over
    assert!(app.editor.doc.path.is_none() && app.editor.changed);

    // another picture file in the place of one on the field
    let picture = |name: &str, w: u32| {
        let p = dir.join(name);
        image::RgbImage::from_pixel(w, 20, image::Rgb([10, 10, 10])).save(&p).unwrap();
        p
    };
    let _ = app.update(Message::Imported(Some(picture("a.png", 40))));
    let Some(Kind::Image(before)) = app.shown().map(|e| e.kind.clone()) else { panic!() };
    go(&mut app, Extra::Picture(Some(picture("b.png", 80))));
    let Some(Kind::Image(after)) = app.shown().map(|e| e.kind.clone()) else { panic!() };
    assert!(after.image_b64 != before.image_b64 && after.width_mm == before.width_mm && after.dpi == before.dpi);
    assert!((after.height_mm().unwrap() - before.height_mm().unwrap() / 2.0).abs() < 1e-9);
}

#[test]
fn every_command_runs() {
    let (mut app, _lock) = app();
    rectangle(&mut app);
    let all = commands();
    assert!(all.len() > 60);
    for (i, (name, _, _)) in all.iter().enumerate() {
        // these start the laser or leave the program
        if matches!(*name, "Connect or disconnect the laser" | "Red light" | "Mark" | "New project") {
            continue;
        }
        go(&mut app, Extra::Commands);
        assert_eq!(app.modal, Some(Modal::Commands));
        go(&mut app, Extra::Run(i));
        // a window of the operating system would be open now
        app.dialog = false;
        app.modal = None;
    }
    // the three switches flip
    let grid = all.iter().position(|c| c.0 == "Show or hide the grid").unwrap();
    let was = app.extra.show_grid;
    go(&mut app, Extra::Run(grid));
    assert_eq!(app.extra.show_grid, !was);
    // while the laser works, nothing that opens a window gets through
    app.state = laserdesk_core::laser::runner::State::Marking;
    for m in [Extra::Grid, Extra::Commands, Extra::Help, Extra::About, Extra::SavePen, Extra::Export(true), Extra::Convert] {
        go(&mut app, m);
        assert!(app.modal.is_none() && !app.dialog);
    }
}

#[test]
fn small_things() {
    let (mut app, _lock) = app();
    // a serial number from the list replaces the first text, the next one is added
    let _ = app.update(Message::Tool(Tool::Text));
    click(&mut app, [0.0, 0.0]);
    go(&mut app, Extra::Insert("{serial}".into()));
    go(&mut app, Extra::Insert(" {date:%d/%m/%Y}".into()));
    let Kind::Text(t) = &app.editor.doc.entities[0].kind else { panic!() };
    assert_eq!(t.text, "{serial} {date:%d/%m/%Y}");
    go(&mut app, Extra::InlineDone);
    // the ribbon shows the settings of the selection, and goes back when nothing is selected
    assert_eq!(app.extra.ribbon, crate::extra::Ribbon::Object);
    // a double click on a text types on the field
    let at = app.editor.selection_bounds().unwrap().center();
    let _ = app.update(Message::Mouse(Mouse::Down { at, zoom: 5.0, twice: true, spot: iced::Point::ORIGIN }));
    assert!(app.extra.inline.is_some());
    // typing changes the text on the field at once; Esc puts the old words back
    let _ = app.update(Message::Typed(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('Z'))));
    let Kind::Text(t) = &app.editor.doc.entities[0].kind else { panic!() };
    assert_eq!(t.text, "{serial} {date:%d/%m/%Y}Z");
    go(&mut app, Extra::InlineCancel);
    let Kind::Text(t) = &app.editor.doc.entities[0].kind else { panic!() };
    assert_eq!(t.text, "{serial} {date:%d/%m/%Y}");
    assert!(app.extra.inline.is_none());
    // a new text is typed on the field; an empty one is not kept
    let _ = app.update(Message::Tool(Tool::Text));
    click(&mut app, [-20.0, -20.0]);
    assert!(app.extra.inline.as_ref().is_some_and(|i| i.new) && app.editor.doc.entities.len() == 2);
    go(&mut app, Extra::InlineCancel);
    assert_eq!(app.editor.doc.entities.len(), 1);
    let _ = app.update(Message::Tool(Tool::Text));
    click(&mut app, [-20.0, -20.0]);
    for c in "Hi".chars() {
        let _ = app.update(Message::Typed(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert(c))));
    }
    go(&mut app, Extra::InlineDone);
    let Kind::Text(t) = &app.editor.doc.entities[1].kind else { panic!() };
    assert_eq!(t.text, "Hi");
    app.editor.select_only([app.editor.doc.entities[0].id.clone()]);
    // hidden and locked
    let _ = app.update(Message::Flag(Flag::Hidden, true));
    let _ = app.update(Message::Flag(Flag::Locked, true));
    let e = &app.editor.doc.entities[0];
    assert!(!e.visible && e.locked && app.flag(Flag::Hidden) == Some(true));
    // text on a circle
    let _ = app.update(Message::Tool(Tool::ArcText));
    click(&mut app, [20.0, 20.0]);
    go(&mut app, Extra::InlineDone);
    let Kind::Text(t) = &app.editor.doc.entities[2].kind else { panic!() };
    assert!(t.arc_radius > 0.0);
    // machine settings: usual sizes and the values for pictures
    let _ = app.update(Message::Do(Do::Machine));
    go(&mut app, Extra::FieldSize(175.0));
    let _ = app.update(Message::Num(Num::PicDpi, "1000".into()));
    let _ = app.update(Message::Num(Num::Fly2, "77".into()));
    let _ = app.update(Message::Num(Num::BoardNo, "2".into()));
    let _ = app.update(Message::Flag(Flag::PicRealSize, false));
    let _ = app.update(Message::Do(Do::SaveMachine));
    let s = &app.settings;
    assert_eq!((s.field_size, s.image_dpi, s.fly_res_p2, s.machine_index, s.image_real_size), (175.0, 1000.0, 77, 2, false));
    // without the real size, a picture comes in 20 mm wide
    let p = folder().join("small.png");
    image::RgbImage::new(300, 100).save(&p).unwrap();
    let _ = app.update(Message::Imported(Some(p)));
    let Some(Kind::Image(i)) = app.shown().map(|e| e.kind.clone()) else { panic!() };
    assert_eq!((i.width_mm, i.dpi), (20.0, 1000.0));
}

#[test]
fn ribbon_tabs_and_small_windows() {
    use crate::extra::{Ribbon, Small};
    let (mut app, _lock) = app();
    rectangle(&mut app);
    // the tab of the selection opens by itself, and closes when nothing is selected
    assert_eq!(app.extra.ribbon, Ribbon::Object);
    for r in [Ribbon::File, Ribbon::Home, Ribbon::Draw, Ribbon::Modify, Ribbon::Laser, Ribbon::View, Ribbon::Object] {
        go(&mut app, Extra::Ribbon(r));
        drop(app.view());
    }
    for s in [Small::Fill, Small::Offset, Small::Round, Small::Array, Small::Serial, Small::GridSnap] {
        go(&mut app, Extra::Small(s));
        assert_eq!(app.modal, Some(Modal::Small(s)));
        drop(app.view());
        let _ = app.update(Message::Do(Do::Close));
    }
    // a small window closes before its button does the work
    go(&mut app, Extra::Small(Small::Offset));
    go(&mut app, Extra::CloseAnd(Box::new(Message::More(More::Outside))));
    assert!(app.modal.is_none() && app.editor.doc.entities.len() == 2);
    key(&mut app, Named::Escape);
    key(&mut app, Named::Escape);
    assert!(app.editor.selected.is_empty());
    go(&mut app, Extra::Ribbon(Ribbon::Draw));
    drop(app.view());
    // the tools that need a selection say so
    go(&mut app, Extra::Small(Small::Array));
    assert!(app.modal.is_none());
    // the search finds an object by its name
    let id = app.editor.doc.entities[0].id.clone();
    go(&mut app, Extra::Find(id));
    assert_eq!(app.editor.selected.len(), 1);
    assert_eq!(app.extra.ribbon, Ribbon::Object);
}

#[test]
fn pens_panel_and_status_bar() {
    let (mut app, _lock) = app();
    rectangle(&mut app);
    app.editor.select_only([]);
    // one parameter for everything: every object takes the pen that is shown
    let _ = app.update(Message::EditPen(3));
    go(&mut app, Extra::Simple(false));
    assert_eq!(app.editor.doc.entities[0].pen, 0);
    go(&mut app, Extra::Simple(true));
    assert_eq!(app.editor.doc.entities[0].pen, 3);
    let _ = app.update(Message::Do(Do::Undo));
    assert_eq!(app.editor.doc.entities[0].pen, 0);
    // the look is remembered
    assert!(crate::extra::Extras::default().simple);
    go(&mut app, Extra::Fold(2));
    assert_eq!(crate::extra::Extras::default().open[2], app.extra.open[2]);
    // the small arrows step a value and stay inside its limits
    let speed = app.editor.doc.pens[3].speed;
    go(&mut app, Extra::Step(Num::Speed, 50.0));
    assert_eq!(app.editor.doc.pens[3].speed, speed + 50.0);
    go(&mut app, Extra::Step(Num::Power, 1000.0));
    assert_eq!(app.editor.doc.pens[3].power, 100.0);
    let _ = app.update(Message::Num(Num::JumpLimit, "12".into()));
    assert_eq!(app.editor.doc.pens[3].jump_distance_limit, 12.0);
    // status bar: angle steps and the field size of the lens
    go(&mut app, Extra::Angle(45.0));
    assert_eq!(app.extra.angle_step, 45.0);
    go(&mut app, Extra::Lens(145.0));
    assert_eq!(app.settings.field_size, 145.0);
    for simple in [true, false] {
        app.extra.simple = simple;
        app.extra.open = [true; 4];
        drop(app.view());
    }
}

#[test]
fn arabic_typed_on_the_field() {
    use iced::widget::text_editor::{Action, Edit};
    let (mut app, _lock) = app();
    let _ = app.update(Message::Tool(Tool::Text));
    click(&mut app, [0.0, 0.0]);
    for c in "مرحبا بك 123 لا".chars() {
        let _ = app.update(Message::Typed(Action::Edit(Edit::Insert(c))));
        drop(app.view());
    }
    go(&mut app, Extra::InlineDone);
    let Kind::Text(t) = &app.editor.doc.entities[0].kind else { panic!() };
    assert_eq!(t.text, "مرحبا بك 123 لا");
    assert!(app.editor.drawn[0].error.is_none(), "{:?}", app.editor.drawn[0].error);
    drop(app.view());
}

#[test]
fn camera_with_a_photo() {
    use crate::camera::Cam;
    let (mut app, _lock) = app();
    let cam = |app: &mut App, m: Cam| drop(app.update(Message::Camera(m)));
    let photo = folder().join("camera.png");
    image::RgbImage::from_pixel(64, 48, image::Rgb([200, 30, 30])).save(&photo).unwrap();
    cam(&mut app, Cam::Open);
    assert_eq!(app.modal, Some(Modal::Camera));
    drop(app.view());
    cam(&mut app, Cam::PhotoFile(Some(photo)));
    // not matched to the field yet: nothing lies on it
    app.extra.camera.setup.corners = None;
    cam(&mut app, Cam::Show(true));
    assert!(app.extra.camera.on_field.is_none());
    cam(&mut app, Cam::Corners);
    for p in [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]] {
        drop(app.view());
        cam(&mut app, Cam::Corner(p));
    }
    assert!(app.extra.camera.setup.corners.is_some());
    assert!(app.extra.camera.on_field.is_some());
    drop(app.view());
    // four points on one line are refused
    cam(&mut app, Cam::Corners);
    for x in [0.1, 0.2, 0.3, 0.4] {
        cam(&mut app, Cam::Corner([x, 0.5]));
    }
    assert!(app.extra.camera.setup.corners.is_none() && !app.extra.camera.problem.is_empty());
    let _ = app.update(Message::Do(Do::Close));
    cam(&mut app, Cam::Show(false));
    assert!(app.extra.camera.on_field.is_none());
    drop(app.view());
}

#[test]
fn backup_and_restore() {
    let (mut app, _lock) = app();
    let home = laserdesk_core::laser::settings::config_dir();
    std::fs::create_dir_all(home.join("templates")).unwrap();
    std::fs::write(home.join("device.json"), br#"{"field_size": 175.0}"#).unwrap();
    std::fs::write(home.join("templates").join("tag.gfm"), b"old template").unwrap();
    std::fs::write(home.join("website.secret"), b"secret").unwrap();
    let file = folder().join("all.ldbackup");
    go(&mut app, Extra::BackupFile(true, Some(file.clone())));
    assert!(matches!(&app.modal, Some(Modal::Note(_))), "{:?}", app.modal);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("device.json") && text.contains("templates/tag.gfm") && !text.contains("website.secret"));
    // change things, then bring them back
    std::fs::write(home.join("device.json"), b"{}").unwrap();
    std::fs::remove_file(home.join("templates").join("tag.gfm")).unwrap();
    app.modal = None;
    go(&mut app, Extra::BackupFile(false, Some(file)));
    assert!(matches!(&app.modal, Some(Modal::Note(_))), "{:?}", app.modal);
    assert_eq!(std::fs::read(home.join("device.json")).unwrap(), br#"{"field_size": 175.0}"#);
    assert_eq!(std::fs::read(home.join("templates").join("tag.gfm")).unwrap(), b"old template");
    // the settings from before were kept
    let kept = std::fs::read_dir(&home).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("before-restore-")).unwrap();
    assert_eq!(std::fs::read(kept.path().join("device.json")).unwrap(), b"{}");
    // a file that is no backup changes nothing
    let wrong = folder().join("wrong.ldbackup");
    std::fs::write(&wrong, br#"{"laserdesk_backup":1,"version":"","made":"","files":{"../evil.txt":"QQ=="}}"#).unwrap();
    app.modal = None;
    go(&mut app, Extra::BackupFile(false, Some(wrong)));
    assert!(!folder().join("evil.txt").exists() && !home.parent().unwrap().join("evil.txt").exists());
    std::fs::remove_file(home.join("device.json")).unwrap();
}

#[test]
fn picture_to_outlines() {
    let (mut app, _lock) = app();
    // a dark square on white
    let mut img = image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]));
    for y in 20..60 {
        for x in 30..90 {
            img.put_pixel(x, y, image::Rgb([20, 20, 60]));
        }
    }
    let file = folder().join("logo.png");
    img.save(&file).unwrap();
    let _ = app.update(Message::Imported(Some(file)));
    assert_eq!(app.editor.doc.entities.len(), 1, "{:?}", app.log);
    let id = app.editor.doc.entities[0].id.clone();
    app.editor.select_only([id]);
    go(&mut app, Extra::Small(crate::extra::Small::Trace));
    assert_eq!(app.modal, Some(Modal::Small(crate::extra::Small::Trace)));
    drop(app.view());
    go(&mut app, Extra::Trace);
    assert_eq!(app.modal, None, "{:?}", app.log);
    let [picture, outline] = &app.editor.doc.entities[..] else { panic!("{:?}", app.log) };
    // the picture stays, but only the outline is marked, at the same place
    assert!(!picture.mark_enabled && outline.mark_enabled);
    let Kind::Path(p) = &outline.kind else { panic!() };
    assert_eq!(p.polylines.len(), 1);
    let ctx = app.editor.doc.context();
    let (a, b) = (picture.bounds(&ctx).unwrap().unwrap(), outline.bounds(&ctx).unwrap().unwrap());
    // the square is half as wide and half as high as the picture, in its middle
    assert!((b.width() / a.width() - 0.5).abs() < 0.02 && (b.height() / a.height() - 0.5).abs() < 0.03, "{a:?} {b:?}");
    assert!(((a.x0 + a.x1) - (b.x0 + b.x1)).abs() < 0.5 && ((a.y0 + a.y1) - (b.y0 + b.y1)).abs() < 0.5, "{a:?} {b:?}");
    // one step back takes the outline away again
    let _ = app.update(Message::Do(Do::Undo));
    let _ = app.update(Message::Do(Do::Undo));
    assert_eq!(app.editor.doc.entities.len(), 1);
    assert!(app.editor.doc.entities[0].mark_enabled);
}

#[test]
fn large_design_in_parts() {
    use crate::parts::Part;
    use laserdesk_core::laser::runner::Event;
    let (mut app, _lock) = app();
    let part = |app: &mut App, m: Part| drop(app.update(Message::Part(m)));
    app.settings.field_size = 110.0;
    app.settings.lens_area = 0.0;
    let mut wide = laserdesk_core::entity::Entity::new(Kind::Rect(laserdesk_core::entity::RectParams { x: -150.0, y: -40.0, w: 300.0, h: 80.0, corner_radius: 0.0 }), "Sign", 0);
    wide.id = "sign".into();
    app.editor.add(vec![wide]);
    part(&mut app, Part::Open);
    assert_eq!(app.modal, Some(Modal::Parts));
    drop(app.view());
    // 300 mm with a 110 mm lens: three parts in one row
    assert_eq!(app.extra.parts.list.len(), 3);
    let _ = app.update(Message::Num(Num::PartWidth, "100".into()));
    assert_eq!(app.extra.parts.list.len(), 3);
    assert!(app.extra.parts.way().contains("under the lens"));
    // a part cannot be larger than the lens can mark
    let _ = app.update(Message::Num(Num::PartWidth, "500".into()));
    assert_eq!(app.part_size().0, 110.0);
    let _ = app.update(Message::Num(Num::PartWidth, "100".into()));
    // the laser reports the first part: the next one is to the right, so the workpiece goes left
    app.extra.parts.placed = Some(0);
    let _ = app.update(Message::Laser(Event::PartMarked));
    assert_eq!((app.extra.parts.at, app.extra.parts.done.clone()), (1, vec![true, false, false]));
    assert!(app.extra.parts.way().contains("100 mm to the left"), "{}", app.extra.parts.way());
    drop(app.view());
    // closing and opening the window keeps what is marked
    app.modal = None;
    part(&mut app, Part::Open);
    assert_eq!(app.extra.parts.done, vec![true, false, false]);
    app.extra.parts.placed = Some(1);
    let _ = app.update(Message::Laser(Event::PartMarked));
    app.extra.parts.placed = Some(2);
    let _ = app.update(Message::Laser(Event::PartMarked));
    assert_eq!(app.extra.parts.done, vec![true; 3]);
    assert!(app.log.iter().any(|(_, m)| m.contains("All parts are marked")), "{:?}", app.log);
    drop(app.view());
    part(&mut app, Part::Again);
    assert_eq!((app.extra.parts.at, app.extra.parts.done.clone()), (0, vec![false; 3]));
    // a changed design starts again by itself
    app.extra.parts.done[0] = true;
    app.editor.transform("", laserdesk_core::geometry::Matrix::scale(1.5, 1.0));
    app.modal = None;
    part(&mut app, Part::Open);
    assert_eq!(app.extra.parts.done, vec![false; 5]);
    // with the rotary it is refused in words
    app.settings.rotary_enabled = true;
    part(&mut app, Part::Open);
    assert!(app.extra.parts.list.is_empty() && app.extra.parts.problem.contains("rotary"), "{}", app.extra.parts.problem);
    drop(app.view());
}
