//! Camera positioning: the picture of a USB camera behind the design.
//!
//! The camera is read by a helper: the same program, started a second time with `--camera-helper`.
//! Windows needs every thread that owns a window to answer it, and the camera part of Windows gives
//! its thread a hidden window. In a helper of its own that can never freeze LaserDesk, and a camera
//! driver that fails cannot close it.
use crate::theme::*;
use crate::tr::tr;
use crate::view::{BOLD, El, label};
use crate::{App, Do, Message, Modal};
use iced::futures::channel::mpsc::UnboundedSender;
use iced::mouse::{self, Button};
use iced::widget::canvas::{self, Action, Event, Frame as Paper, Geometry, Path, Stroke, Text};
use iced::widget::image::Handle;
use iced::widget::{Canvas, button, checkbox, column, container, pick_list, row, slider, space, text};
use iced::{Alignment, Color, Length, Point, Rectangle, Renderer, Size, Task, Theme};
use laserdesk_core::calibration;
use laserdesk_core::camera::{CameraSetup, Frame, on_field};
use laserdesk_core::geometry::Pt;
use laserdesk_core::laser::runner::{MarkOptions, State};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const HELPER: &str = "--camera-helper";
const SIGN: &[u8; 4] = b"LDF1";
/// Wider pictures are made smaller before they travel to LaserDesk.
const WIDEST: u32 = 1280;

#[derive(Debug, Clone)]
pub enum Cam {
    Open,
    Show(bool),
    Choose(Named),
    Photo,
    PhotoFile(Option<PathBuf>),
    Frame(Arc<Frame>),
    Ended(String),
    Strength(f64),
    Square(f64),
    Square2(bool),
    Corners,
    Corner(Pt),
}

/// A camera in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named(pub u32, pub String);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

pub struct Camera {
    pub setup: CameraSetup,
    pub on: bool,
    pub cameras: Vec<Named>,
    helper: Option<Child>,
    /// The reader waits with the next picture until the last one is on the screen.
    busy: Arc<AtomicBool>,
    pub send: Option<UnboundedSender<Message>>,
    frame: Option<Arc<Frame>>,
    /// The picture as the camera sees it, for the setup.
    raw: Option<Handle>,
    /// The picture as it lies on the field.
    pub on_field: Option<Handle>,
    /// Corners clicked so far, while the four corners are being set.
    picking: Option<Vec<Pt>>,
    pub problem: String,
    photo: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            setup: CameraSetup::load(),
            on: false,
            cameras: Vec::new(),
            helper: None,
            busy: Arc::default(),
            send: None,
            frame: None,
            raw: None,
            on_field: None,
            picking: None,
            problem: String::new(),
            photo: false,
        }
    }
}

impl Camera {
    fn stop(&mut self) {
        if let Some(mut h) = self.helper.take() {
            let _ = h.kill();
            let _ = h.wait();
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------- the helper

/// True when this process was started as the camera helper; it has done its work then.
pub fn helper() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(HELPER) {
        return false;
    }
    let what = args.next().unwrap_or_default();
    let out = std::io::stdout();
    let end = if what == "list" {
        list_here().map(|names| {
            let mut out = out.lock();
            for (i, name) in names {
                let _ = writeln!(out, "{i}\t{name}");
            }
        })
    } else {
        what.parse::<u32>().map_err(|_| "no camera number".to_string()).and_then(|i| stream(i, &mut out.lock()))
    };
    if let Err(why) = end {
        eprintln!("{why}");
        std::process::exit(2);
    }
    true
}

fn write_frame(out: &mut impl Write, width: u32, height: u32, rgb: &[u8]) -> std::io::Result<()> {
    // every n-th pixel is enough for a wide picture
    let n = width.div_ceil(WIDEST).max(1) as usize;
    let (w, h) = (width as usize / n, height as usize / n);
    out.write_all(SIGN)?;
    out.write_all(&(w as u32).to_le_bytes())?;
    out.write_all(&(h as u32).to_le_bytes())?;
    if n == 1 {
        out.write_all(&rgb[..w * h * 3])?;
    } else {
        let mut small = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let at = (y * n * width as usize + x * n) * 3;
                small.extend_from_slice(&rgb[at..at + 3]);
            }
        }
        out.write_all(&small)?;
    }
    out.flush()
}

/// For trying LaserDesk without a camera: LASERDESK_FAKE_CAMERA names a picture that is sent instead.
fn fake() -> Option<Result<Frame, String>> {
    let path = std::env::var_os("LASERDESK_FAKE_CAMERA")?;
    Some(picture(&PathBuf::from(path)))
}

fn picture(path: &std::path::Path) -> Result<Frame, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.into_rgb8();
    let (width, height) = img.dimensions();
    Ok(Frame { width, height, rgb: img.into_raw() })
}

fn stream(index: u32, out: &mut impl Write) -> Result<(), String> {
    if let Some(f) = fake() {
        let f = f?;
        while write_frame(out, f.width, f.height, &f.rgb).is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        return Ok(());
    }
    live(index, out)
}

#[cfg(windows)]
fn list_here() -> Result<Vec<(u32, String)>, String> {
    if fake().is_some() {
        return Ok(vec![(0, "Test picture".into())]);
    }
    let all = nokhwa::query(nokhwa::utils::ApiBackend::MediaFoundation).map_err(|e| e.to_string())?;
    Ok(all.iter().enumerate().map(|(i, c)| (c.index().as_index().unwrap_or(i as u32), c.human_name())).collect())
}

#[cfg(windows)]
fn live(index: u32, out: &mut impl Write) -> Result<(), String> {
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};
    let wanted = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(CameraFormat::new_from(1280, 720, FrameFormat::MJPEG, 30)));
    let mut camera = nokhwa::Camera::new(CameraIndex::Index(index), wanted)
        .or_else(|_| nokhwa::Camera::new(CameraIndex::Index(index), RequestedFormat::new::<RgbFormat>(RequestedFormatType::None)))
        .map_err(|e| format!("The camera could not be opened: {e}"))?;
    camera.open_stream().map_err(|e| format!("The camera gives no picture: {e}"))?;
    let mut failed = 0;
    loop {
        let got = camera.frame().map_err(|e| e.to_string()).and_then(|f| f.decode_image::<RgbFormat>().map_err(|e| e.to_string()));
        match got {
            Ok(img) => {
                failed = 0;
                let (w, h) = img.dimensions();
                if write_frame(out, w, h, img.as_raw()).is_err() {
                    return Ok(()); // LaserDesk has closed the camera
                }
            }
            Err(why) => {
                failed += 1;
                if failed > 30 {
                    return Err(format!("The camera stopped: {why}"));
                }
            }
        }
        // eight pictures a second are enough to place a part
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

#[cfg(not(windows))]
fn list_here() -> Result<Vec<(u32, String)>, String> {
    if fake().is_some() { Ok(vec![(0, "Test picture".into())]) } else { Ok(Vec::new()) }
}

#[cfg(not(windows))]
fn live(_: u32, _: &mut impl Write) -> Result<(), String> {
    Err("The live camera works on Windows. Use a photo instead".into())
}

// ---------------------------------------------------------------- LaserDesk's side

fn run_helper(what: &str) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?).args([HELPER, what]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
}

/// The cameras of this PC, and what the helper said when it found none.
fn cameras() -> (Vec<Named>, String) {
    let Ok(out) = run_helper("list").and_then(Child::wait_with_output) else { return (Vec::new(), String::new()) };
    let found = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(i, name)| Some(Named(i.trim().parse().ok()?, name.trim().to_string())))
        .collect();
    (found, String::from_utf8_lossy(&out.stderr).trim().to_string())
}

fn read_frame(pipe: &mut impl Read) -> Option<Frame> {
    let mut head = [0u8; 12];
    pipe.read_exact(&mut head).ok()?;
    if &head[..4] != SIGN {
        return None;
    }
    let width = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    let height = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    pipe.read_exact(&mut rgb).ok()?;
    Some(Frame { width, height, rgb })
}

impl App {
    fn start_camera(&mut self) {
        let cam = &mut self.extra.camera;
        cam.stop();
        cam.photo = false;
        cam.problem.clear();
        let Some(send) = cam.send.clone() else { return };
        let mut child = match run_helper(&cam.setup.camera.to_string()) {
            Ok(c) => c,
            Err(e) => {
                cam.problem = format!("{}: {e}", tr("The camera could not be started"));
                return;
            }
        };
        let (pipe, words) = (child.stdout.take(), child.stderr.take());
        cam.helper = Some(child);
        cam.busy = Arc::default();
        let busy = cam.busy.clone();
        std::thread::spawn(move || {
            let Some(mut pipe) = pipe else { return };
            while let Some(frame) = read_frame(&mut pipe) {
                // a picture that LaserDesk has no time for is dropped
                if !busy.swap(true, Ordering::SeqCst) && send.unbounded_send(Message::Camera(Cam::Frame(Arc::new(frame)))).is_err() {
                    return;
                }
            }
            let mut why = String::new();
            if let Some(mut w) = words {
                let _ = w.read_to_string(&mut why);
            }
            let _ = send.unbounded_send(Message::Camera(Cam::Ended(why.trim().to_string())));
        });
    }

    fn lay_on_field(&mut self) {
        let field = self.settings.field_size;
        let cam = &mut self.extra.camera;
        cam.on_field = None;
        let Some(frame) = cam.frame.as_ref().filter(|_| cam.on) else { return };
        let side = ((field * 6.0) as u32).clamp(200, 900);
        if let Some(rgba) = on_field(frame, &cam.setup, field, side) {
            cam.on_field = Some(Handle::from_rgba(side, side, rgba));
        }
    }

    fn take_frame(&mut self, frame: Arc<Frame>) {
        let open = self.modal == Some(Modal::Camera);
        let cam = &mut self.extra.camera;
        cam.raw = open.then(|| {
            let rgba: Vec<u8> = frame.rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            Handle::from_rgba(frame.width, frame.height, rgba)
        });
        cam.frame = Some(frame);
        self.lay_on_field();
    }

    pub fn camera(&mut self, m: Cam) -> Task<Message> {
        match m {
            Cam::Open => {
                if self.modal.is_none() {
                    let (found, why) = cameras();
                    if found.is_empty() && self.extra.camera.frame.is_none() {
                        self.extra.camera.problem = format!("{} {why}", tr("No camera was found. Plug it in and open this window again, or use a photo."));
                    }
                    self.extra.camera.cameras = found;
                    self.extra.camera.picking = None;
                    self.modal = Some(Modal::Camera);
                    if let Some(f) = self.extra.camera.frame.clone() {
                        self.take_frame(f);
                    }
                }
            }
            Cam::Show(on) => {
                self.extra.camera.on = on;
                if on && self.extra.camera.helper.is_none() && !self.extra.camera.photo {
                    self.start_camera();
                } else if !on {
                    self.extra.camera.stop();
                }
                self.lay_on_field();
            }
            Cam::Choose(Named(i, _)) => {
                self.extra.camera.setup.camera = i;
                self.extra.camera.on = true;
                self.save_camera();
                self.start_camera();
            }
            Cam::Photo => {
                if !self.state.is_busy() && !self.dialog {
                    self.dialog = true;
                    let d = rfd::AsyncFileDialog::new().add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "bmp"]);
                    return Task::perform(d.pick_file(), |f| Message::Camera(Cam::PhotoFile(f.map(|f| f.path().into()))));
                }
            }
            Cam::PhotoFile(path) => {
                self.dialog = false;
                let Some(path) = path else { return Task::none() };
                match image::ImageReader::open(&path).and_then(image::ImageReader::with_guessed_format).map_err(|e| e.to_string()).and_then(|r| r.decode().map_err(|e| e.to_string())) {
                    Ok(img) => {
                        let img = img.into_rgb8();
                        let (width, height) = img.dimensions();
                        let cam = &mut self.extra.camera;
                        cam.stop();
                        cam.photo = true;
                        cam.on = true;
                        cam.problem.clear();
                        self.take_frame(Arc::new(Frame { width, height, rgb: img.into_raw() }));
                    }
                    Err(e) => self.extra.camera.problem = format!("{}: {e}", tr("This picture could not be opened")),
                }
            }
            Cam::Frame(frame) => {
                // the reader may send the next one now
                self.extra.camera.busy.store(false, Ordering::SeqCst);
                if self.extra.camera.helper.is_some() {
                    self.take_frame(frame);
                }
            }
            Cam::Ended(why) => {
                let cam = &mut self.extra.camera;
                if cam.helper.is_some() {
                    cam.stop();
                    cam.problem = if why.is_empty() { tr("The camera stopped").into() } else { why };
                }
            }
            Cam::Strength(v) => {
                self.extra.camera.setup.strength = v;
                self.save_camera();
                self.lay_on_field();
            }
            Cam::Square(v) => {
                let cam = &mut self.extra.camera;
                if (cam.setup.square - v).abs() > 1e-9 {
                    cam.setup.square = v;
                    cam.setup.corners = None;
                    self.save_camera();
                    self.lay_on_field();
                }
            }
            Cam::Square2(mark) => self.camera_square(mark),
            Cam::Corners => self.extra.camera.picking = Some(Vec::new()),
            Cam::Corner(p) => {
                let cam = &mut self.extra.camera;
                let Some(got) = &mut cam.picking else { return Task::none() };
                got.push(p);
                if let [a, b, c, d] = got[..] {
                    cam.setup.corners = Some([a, b, c, d]);
                    cam.picking = None;
                    if cam.setup.field_to_picture().is_none() {
                        cam.setup.corners = None;
                        cam.problem = tr("These four points do not make a square. Try again").into();
                    } else {
                        cam.problem.clear();
                        cam.on = true;
                    }
                    self.save_camera();
                    self.lay_on_field();
                }
            }
        }
        Task::none()
    }

    fn save_camera(&mut self) {
        if let Err(e) = self.extra.camera.setup.save() {
            self.extra.camera.problem = e.0;
        }
    }

    /// The square whose corners tie the picture to the field: with the red light, or marked.
    fn camera_square(&mut self, mark: bool) {
        let size = self.extra.camera.setup.square;
        if !matches!(self.state, State::Idle | State::Light) || self.dialog {
            return;
        }
        if size > self.settings.field_size {
            self.extra.camera.problem = tr("The square is larger than the field").into();
            return;
        }
        let doc = calibration::test_square(size, &self.editor.doc.pens, self.edited_pen);
        self.progress = 0.0;
        let r = if mark { self.laser.mark(&doc, MarkOptions { test: true, ..Default::default() }) } else { self.laser.light(&doc, None) };
        self.check(r);
    }

    // ------------------------------------------------------------ the window

    pub fn camera_box(&self) -> El<'_> {
        let cam = &self.extra.camera;
        let small = |name: &'static str, then: Option<Message>| button(text(tr(name)).size(13)).padding([6, 12]).style(outlined).on_press_maybe(then);
        let ready = matches!(self.state, State::Idle | State::Light);
        let now = cam.cameras.iter().find(|c| c.0 == cam.setup.camera && !cam.photo).cloned();
        let sizes: Vec<f64> = [20.0, 30.0, 40.0, 50.0, 60.0, 80.0, 100.0].into_iter().filter(|s| *s <= self.settings.field_size).collect();
        let step = |n: &'static str, words: &'static str| row![text(n).size(13).font(BOLD).color(BLUE), text(tr(words)).size(13).width(Length::Fill)].spacing(8);
        let state = match (&cam.picking, cam.setup.corners.is_some()) {
            (Some(got), _) => format!("{} {} / 4. {}", tr("Corner"), got.len() + 1, tr("Order: top left, top right, bottom right, bottom left.")),
            (None, true) => tr("The picture is matched to the field.").to_string(),
            (None, false) => tr("The picture is not matched to the field yet.").to_string(),
        };
        let right = column![
            checkbox(cam.on).label(tr("Show the camera picture on the field")).size(16).text_size(13).style(check).on_toggle(|on| Message::Camera(Cam::Show(on))),
            row![
                pick_list(cam.cameras.clone(), now, |c| Message::Camera(Cam::Choose(c))).placeholder(tr("Choose a camera")).text_size(13).padding([5, 8]).width(Length::Fill).style(list),
                small("Photo...", Some(Message::Camera(Cam::Photo))),
            ].spacing(6).align_y(Alignment::Center),
            row![label(tr("Strength")), slider(10.0..=100.0, cam.setup.strength, |v| Message::Camera(Cam::Strength(v))).step(5.0)].spacing(8).align_y(Alignment::Center),
            text(tr("Match the picture to the field (once)")).size(14).font(BOLD),
            step("1", "Fix the camera so that it sees the whole field. Put a piece of card under the laser."),
            step("2", "Mark a square on the card. Do not move the card afterwards."),
            row![
                pick_list(sizes, Some(cam.setup.square), |v| Message::Camera(Cam::Square(v))).text_size(13).padding([5, 8]).width(86).style(list),
                label("mm"),
                small("Red light", ready.then_some(Message::Camera(Cam::Square2(false)))),
                small("Mark square", ready.then_some(Message::Camera(Cam::Square2(true)))),
            ].spacing(6).align_y(Alignment::Center),
            step("3", "Press the button, then click the four corners of the square in the picture."),
            row![small("Set the four corners", cam.frame.is_some().then_some(Message::Camera(Cam::Corners))), text(state).size(12).color(MUTED).width(Length::Fill)].spacing(8).align_y(Alignment::Center),
            text(cam.problem.as_str()).size(12).color(RED),
            text(tr("Do the match again when the camera or the lens was moved. The picture is true at the height of the card: a thick part looks a little shifted.")).size(12).color(MUTED),
        ].spacing(9).width(330);
        let picture: El<'_> = Canvas::new(Picker { picture: cam.raw.as_ref(), size: cam.frame.as_ref().map(|f| (f.width, f.height)), picking: cam.picking.as_deref(), corners: cam.setup.corners })
            .width(560).height(420).into();
        let page = column![
            text(tr("Camera positioning")).size(18).font(BOLD),
            row![container(picture).style(card(Color::from_rgb8(0x11, 0x18, 0x27))), right].spacing(16),
            row![space::horizontal(), button(text(tr("Done")).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press(Message::Do(Do::Close))],
        ].spacing(14);
        container(page).padding(20).width(950).style(dialog).into()
    }
}

/// The picture of the camera with the corners of the square on it.
struct Picker<'a> {
    picture: Option<&'a Handle>,
    size: Option<(u32, u32)>,
    picking: Option<&'a [Pt]>,
    corners: Option<[Pt; 4]>,
}

impl Picker<'_> {
    /// Where the picture lies inside the area, kept in its shape.
    fn area(&self, bounds: Size) -> Option<Rectangle> {
        let (w, h) = self.size?;
        let k = (bounds.width / w as f32).min(bounds.height / h as f32);
        let size = Size::new(w as f32 * k, h as f32 * k);
        Some(Rectangle::new(Point::new((bounds.width - size.width) / 2.0, (bounds.height - size.height) / 2.0), size))
    }
}

impl canvas::Program<Message> for Picker<'_> {
    type State = ();

    fn update(&self, (): &mut (), event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Message>> {
        let Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) = event else { return None };
        self.picking?;
        let p = cursor.position_in(bounds)?;
        let area = self.area(bounds.size())?;
        let at = [f64::from((p.x - area.x) / area.width), f64::from((p.y - area.y) / area.height)];
        (0.0..1.0).contains(&at[0]).then_some(())?;
        (0.0..1.0).contains(&at[1]).then_some(())?;
        Some(Action::publish(Message::Camera(Cam::Corner(at))).and_capture())
    }

    fn draw(&self, (): &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Paper::new(renderer, bounds.size());
        let (Some(area), Some(picture)) = (self.area(bounds.size()), self.picture) else {
            f.fill_text(Text { content: tr("No picture yet. Choose a camera or a photo.").into(), position: Point::new(20.0, 20.0), color: Color::WHITE, size: 13.0.into(), ..Text::default() });
            return vec![f.into_geometry()];
        };
        f.draw_image(area, canvas::Image::new(picture.clone()));
        let dots: &[Pt] = self.picking.or(self.corners.as_ref().map(<[Pt; 4]>::as_slice)).unwrap_or(&[]);
        let at = |p: &Pt| Point::new(area.x + p[0] as f32 * area.width, area.y + p[1] as f32 * area.height);
        if dots.len() > 1 {
            let outline = Path::new(|path| {
                path.move_to(at(&dots[0]));
                dots[1..].iter().for_each(|p| path.line_to(at(p)));
                if dots.len() == 4 {
                    path.close();
                }
            });
            f.stroke(&outline, Stroke::default().with_color(GREEN).with_width(1.5));
        }
        for (i, p) in dots.iter().enumerate() {
            let c = at(p);
            f.fill(&Path::circle(c, 5.0), GREEN);
            f.fill_text(Text { content: (i + 1).to_string(), position: Point::new(c.x + 8.0, c.y - 8.0), color: Color::WHITE, size: 13.0.into(), ..Text::default() });
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, (): &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if self.picking.is_some() && cursor.is_over(bounds) { mouse::Interaction::Crosshair } else { mouse::Interaction::default() }
    }
}
