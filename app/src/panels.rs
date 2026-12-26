//! Windows and panels for the CAD tools, templates, jig, inbox and lens calibration.

use crate::fields::{Flag, Num, Txt};
use crate::theme::*;
use crate::tools::{More, STEPS, Sure};
use crate::tr::tr;
use crate::view::{BOLD, El, heading, icon, label, row_of, section};
use crate::{App, Do, Message, fields};
use iced::widget::{Column, Row, button, column, container, pick_list, progress_bar, row, scrollable, space, svg, text, text_input};
use iced::{Alignment, Color, Length, Padding};
use laserdesk_core::inbox::{Item, Online};
use laserdesk_core::jig::Jig;
use laserdesk_core::laser::runner::State;
use laserdesk_core::templates;

fn press<'a>(name: &'a str, m: Option<More>) -> El<'a> {
    button(text(tr(name)).size(12)).padding([5, 10]).style(outlined).on_press_maybe(m.map(Message::More)).into()
}

fn main_press<'a>(name: &'a str, m: Option<More>) -> El<'a> {
    button(text(tr(name)).size(13).font(BOLD)).padding([8, 18]).style(filled(BLUE)).on_press_maybe(m.map(Message::More)).into()
}

fn cancel<'a>(name: &'a str) -> El<'a> {
    button(text(tr(name)).size(13).font(BOLD)).padding([8, 18]).style(outlined).on_press(Message::Do(Do::Close)).into()
}

fn note<'a>(s: impl text::IntoFragment<'a>) -> El<'a> {
    text(s).size(12).color(MUTED).into()
}

fn window<'a>(title: &'a str, inside: El<'a>, buttons: Vec<El<'a>>, size: (f32, f32)) -> El<'a> {
    let page = column![
        text(tr(title)).size(18).font(BOLD),
        scrollable(container(inside).padding(Padding::ZERO.right(12)).width(Length::Fill)).height(Length::Fill),
        Row::with_children(buttons).spacing(8).align_y(Alignment::Center),
    ].spacing(14);
    container(page).padding(20).width(size.0).height(size.1).style(dialog).into()
}

/// Title and sentences, each in English and Arabic.
type Page = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

/// The six pages of the lens calibration, English and Arabic.
const PAGES: [Page; STEPS] = [
    ("What you need", "ما تحتاجه", &[
        ("You will mark a square, measure it with a ruler or caliper, and LaserDesk works out the correct settings for you.",
         "تحفر مربعاً، تقيسه بالمسطرة أو القدمة، ثم يحسب البرنامج الإعدادات الصحيحة تلقائياً."),
        ("You need a flat scrap plate (metal or anodised aluminium), a ruler or better a caliper, and the laser focused on the plate.",
         "تحتاج قطعة مستوية للتجربة (معدن أو ألمنيوم)، ومسطرة أو قدمة (أدق)، وضبط البعد البؤري على القطعة."),
    ]),
    ("Your lens", "العدسة", &[
        ("Type the marking area written on your lens or its box (for example 110×110 or 115×115).",
         "اكتب مساحة الحفر المكتوبة على العدسة أو علبتها (مثلاً 110×110 أو 115×115)."),
        ("It is shown as a red box on the field. Keep designs inside it.", "تظهر كمربع أحمر في مساحة العمل، وضع تصاميمك داخله."),
    ]),
    ("The test square", "مربع الاختبار", &[
        ("LaserDesk marks a square with a centre cross, X and Y arrows and a tick every 10 mm.",
         "سيُحفر مربع فيه علامة في الوسط وسهمان X و Y وعلامة كل 10 ملم."),
        ("Use a pen that marks clearly but fast, such as your normal setting for this material.",
         "اختر قلماً يحفر بوضوح وبسرعة، مثل إعدادك المعتاد لهذه المادة."),
    ]),
    ("Mark it", "احفر المربع", &[
        ("Put the plate in the middle of the field and focus the laser. Press Red light to see where it goes, then Mark.",
         "ضع القطعة في منتصف مساحة العمل واضبط البعد البؤري. اضغط الضوء الأحمر لترى المكان، ثم احفر."),
        ("Do not move the plate until you have measured.", "لا تحرك القطعة حتى تنتهي من القياس."),
    ]),
    ("Measure it", "قِس المربع", &[
        ("Measure the OUTSIDE of the square along the X arrow, then along the Y arrow. Type the numbers in mm.",
         "قِس المربع من الحافة الخارجية باتجاه السهم X ثم باتجاه السهم Y، واكتب الأرقام بالمليمتر."),
        ("A caliper gives the best result. Measure in the middle of each side.", "القدمة تعطي أدق نتيجة. قِس من منتصف كل ضلع."),
    ]),
    ("Save the result", "حفظ النتيجة", &[
        ("Press Save. The new field size and scale are stored in the machine settings. Then mark the square again: it should now have the right size.",
         "اضغط حفظ. تُحفظ مساحة العمل الجديدة ونسبة X و Y في إعدادات الجهاز. بعدها احفر المربع مرة ثانية للتأكد أن المقاس أصبح صحيحاً."),
    ]),
];

fn picture(step: usize, lens: f64) -> svg::Handle {
    let words = match step {
        0 => include_str!("../assets/calibration/welcome.svg"),
        1 => include_str!("../assets/calibration/lens.svg"),
        2 => include_str!("../assets/calibration/pattern.svg"),
        3 => include_str!("../assets/calibration/mark.svg"),
        4 => include_str!("../assets/calibration/measure.svg"),
        _ => include_str!("../assets/calibration/done.svg"),
    };
    svg::Handle::from_memory(words.replace("{size}", &fields::show(lens)).into_bytes())
}

impl App {
    // ------------------------------------------------------------ CAD tools

    pub fn pair<'a>(&'a self, a: &'a str, n: Num, b: &'a str, m: Num) -> El<'a> {
        row![container(label(a)).width(52), self.number_box(n), container(label(b)).width(46), self.number_box(m)].spacing(6).align_y(Alignment::Center).into()
    }

    // ------------------------------------------------------------ templates

    pub fn templates_box(&self) -> El<'_> {
        let d = &self.desk;
        let mut list = Column::new().spacing(2);
        let names = templates::names(&d.templates());
        if names.is_empty() {
            list = list.push(container(note(tr("No templates yet."))).padding(8));
        }
        for n in names {
            let on = d.template.as_ref().is_some_and(|t| t.0 == n);
            let mut line = row![icon(Icon::template, 16.0), text(n.clone()).size(13).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
            if d.inbox.default_template == n {
                line = line.push(note(tr("usual")));
            }
            list = list.push(button(line).padding([6, 8]).width(Length::Fill).style(flat(on)).on_press(Message::More(More::PickTemplate(n))));
        }
        let save = section("Save this design as a template", vec![
            note(tr("Write {cert_no} or {field:Customer name} in a text or a code. The website, or you below, puts the real values there. Serial numbers and dates stay live.")),
            row![
                text_input(tr("Name"), &d.template_name).size(13).padding([5, 8]).style(input(false)).on_input(|s| Message::Text(Txt::TemplateName, s)),
                press("Save as template", (!d.template_name.trim().is_empty() && !self.editor.doc.entities.is_empty()).then_some(More::SaveTemplate)),
            ].spacing(8).into(),
        ]);
        let mut right: Vec<El<'_>> = vec![];
        if let Some((name, _, values)) = &d.template {
            for (n, v) in values {
                let own = n.clone();
                right.push(row![
                    container(text(n.clone()).size(12).color(MUTED)).width(116),
                    text_input("", v).size(13).padding([5, 8]).style(input(false)).on_input(move |s| Message::More(More::Field(own.clone(), s))),
                ].spacing(8).align_y(Alignment::Center).into());
            }
            if values.is_empty() {
                right.push(note(tr("This template asks for no values.")));
            }
            let usual = d.inbox.default_template == *name;
            right.push(row![space::horizontal(), main_press("Make a tag from it", Some(More::FillTemplate))].into());
            right.push(row![
                press("Change", Some(More::EditTemplate)),
                press(if usual { "Not the usual one" } else { "Use as the usual one" }, Some(More::UsualTemplate)),
                press("Delete", Some(More::Ask(Sure::Template(name.clone())))),
            ].spacing(6).into());
        } else {
            right.push(note(tr("Pick a template on the left.")));
        }
        let title = d.template.as_ref().map_or("Template", |t| t.0.as_str());
        let lists = row![
            container(section("Templates", vec![list.into()])).width(Length::FillPortion(2)),
            container(section(title, right)).width(Length::FillPortion(3)),
        ].spacing(10);
        window("Templates", column![save, lists].spacing(10).into(), vec![space::horizontal().into(), cancel("Close")], (760.0, 560.0))
    }

    // ------------------------------------------------------------ jig

    pub fn jig_box(&self) -> El<'_> {
        let d = &self.desk;
        let mut list = Column::new().spacing(2);
        let names = Jig::names();
        if names.is_empty() {
            list = list.push(container(note(tr("No saved layouts yet."))).padding(8));
        }
        for n in names {
            let del = button(icon(Icon::trash, 15.0)).padding(5).style(flat(false)).on_press(Message::More(More::Ask(Sure::Jig(n.clone()))));
            list = list.push(row![
                button(text(n.clone()).size(13)).padding([6, 8]).width(Length::Fill).style(flat(d.jig_draft.name == n)).on_press(Message::More(More::LoadJig(n))),
                del,
            ].align_y(Alignment::Center));
        }
        let left = column![
            section("Saved layouts", vec![
                list.into(),
                text_input(tr("Name"), &d.jig_name).size(13).padding([5, 8]).style(input(false)).on_input(|s| Message::Text(Txt::JigName, s)).into(),
                row![space::horizontal(), press("Save this layout", (!d.jig_name.trim().is_empty()).then_some(More::KeepJig))].into(),
            ]),
            section("Objects on the field", vec![
                note(tr("Select objects first. Each one goes to the middle of the next slot.")),
                row![space::horizontal(), press("Move them to the slots", (!self.editor.selected.is_empty()).then_some(More::MoveToJig))].into(),
            ]),
        ].spacing(10).width(Length::FillPortion(1));
        let right = section("Slots", vec![
            self.num("Columns", Num::JigCols, ""),
            self.num("Rows", Num::JigRows, ""),
            self.num("Distance right", Num::JigPitchX, "mm, centre to centre"),
            self.num("Distance down", Num::JigPitchY, "mm, centre to centre"),
            self.num("Slot width", Num::JigW, "mm"),
            self.num("Slot height", Num::JigH, "mm"),
            self.num("Middle X", Num::JigX, "mm"),
            self.num("Middle Y", Num::JigY, "mm"),
            self.check_box("Fill column by column", Flag::JigByColumns),
            self.check_box("Show the slots on the field", Flag::JigShow),
        ]);
        let inside = row![left, container(right).width(Length::FillPortion(1))].spacing(10);
        window("Jig: several tags in one run", inside.into(), vec![space::horizontal().into(), cancel("Cancel"), main_press("Use this jig", Some(More::SaveJig))], (740.0, 560.0))
    }

    // ------------------------------------------------------------ inbox

    pub fn inbox_tab(&self) -> El<'_> {
        let d = &self.desk;
        let (color, words) = match d.online.0 {
            Online::Off => (MUTED, "The inbox is off"),
            Online::Checking => (AMBER, "Checking"),
            Online::Yes => (GREEN, if d.inbox.mode == "folder" { "Watching the folder" } else { "Online" }),
            Online::No => (RED, "No connection. LaserDesk tries again"),
            Online::Refused => (RED, "Not accepted"),
        };
        let mut head = vec![
            row![
                container(space()).width(10).height(10).style(dot(color)),
                text(tr(words)).size(13).color(color).width(Length::Fill),
            ].spacing(7).align_y(Alignment::Center).into(),
        ];
        if !d.online.1.is_empty() {
            head.push(text(&d.online.1).size(12).color(RED).into());
        }
        head.push(row![press("Check now", (d.online.0 != Online::Off).then_some(More::Check)), press("Settings", Some(More::Inbox))].spacing(6).into());
        let mut list = Column::new().spacing(3);
        let mut shown = 0;
        for t in d.tags.iter().filter(|t| self.tag_shown(t)).take(200) {
            list = list.push(self.tag_row(t));
            shown += 1;
        }
        if shown == 0 && !d.tags.is_empty() {
            list = list.push(note(tr("No tag fits the search.")));
        }
        if d.tags.is_empty() {
            list = list.push(note(tr("New tags from your website or from a folder come here by themselves. Open Settings to connect.")));
        }
        let (one, any) = (d.chosen.len() == 1, !d.chosen.is_empty());
        let buttons = column![
            row![press("Open", one.then_some(More::OpenTag)), press("Add to the field", any.then_some(More::AddTag)), press("Remove", any.then_some(More::Ask(Sure::Tags)))].spacing(6),
            row![press("Fill the jig", (d.chosen.len() > 1 || d.new_tags() > 0).then_some(More::FillJig)), note(tr("Ctrl and click: choose several"))].spacing(8).align_y(Alignment::Center),
        ].spacing(6);
        column![section("Inbox", head), section("Tags", vec![self.tag_filter(), buttons.into(), list.into()])].spacing(10).into()
    }

    fn tag_row<'a>(&'a self, t: &'a Item) -> El<'a> {
        let (name, color) = match t.status.as_str() {
            "new" => ("New", BLUE),
            "opened" => ("Opened", AMBER),
            "marked" => ("Marked", GREEN),
            _ => ("Problem", RED),
        };
        let m = t.minutes();
        let age = if m < 1 { tr("now").into() } else if m < 60 { format!("{m} {}", tr("min")) } else if m < 48 * 60 { format!("{} {}", m / 60, tr("h")) } else { format!("{} {}", m / 1440, tr("d")) };
        let mut state = tr(name).to_owned();
        if t.marks > 1 {
            state += &format!(" × {}", t.marks);
        }
        if self.desk.is_on_field(&t.id) {
            state += &format!(", {}", tr("on the field"));
        }
        let inside = column![
            text(&t.title).size(13).font(if t.status == "new" { BOLD } else { iced::Font::with_name("Inter") }).wrapping(text::Wrapping::None),
            row![text(state).size(11).color(color), space::horizontal(), text(age).size(11).color(MUTED)],
        ].spacing(2);
        button(inside).padding([6, 9]).width(Length::Fill).clip(true).style(flat(self.desk.chosen.contains(&t.id))).on_press(Message::More(More::Choose(t.id.clone()))).into()
    }

    fn inbox_words<'a>(&'a self, name: &'a str, t: Txt, example: &'a str) -> El<'a> {
        let v = fields::inbox_text(&mut self.desk.inbox_draft.clone(), t).cloned().unwrap_or_default();
        row_of(name, text_input(example, &v).size(13).padding([5, 8]).style(input(false)).on_input(move |s| Message::Text(t, s)))
    }

    fn folder_row<'a>(&'a self, name: &'a str, t: Txt, example: &'a str) -> El<'a> {
        row![container(self.inbox_words(name, t, example)).width(Length::Fill), press("Choose", Some(More::AskFolder(t)))].spacing(6).align_y(Alignment::Center).into()
    }

    pub fn inbox_box(&self) -> El<'_> {
        let d = &self.desk;
        let s = &d.inbox_draft;
        let ways = [("folder", "A folder on this PC or network"), ("api", "My website, with the LaserDesk add-on"), ("web", "A website with a login page")];
        let mut from = vec![
            self.check_box("Fetch new tags by itself", Flag::InboxOn),
            Row::with_children(ways.map(|(m, n)| {
                button(text(tr(n)).size(12)).padding([6, 10]).style(flat(s.mode == m)).on_press(Message::More(More::Mode(m.into()))).into()
            })).spacing(4).into(),
        ];
        let secret = |name| -> El<'_> {
            row_of(name, text_input("", &d.secret).secure(true).size(13).padding([5, 8]).style(input(false)).on_input(|s| Message::Text(Txt::Secret, s)))
        };
        let mut addresses = vec![];
        match s.mode.as_str() {
            "api" => {
                addresses.push(&s.base_url);
                from.extend([
                    self.inbox_words("Address", Txt::Site, "https://your-site.com"),
                    secret("Token"),
                    self.inbox_words("Name of this PC", Txt::ThisPc, "Laser 1"),
                    self.check_box("Tell the website when a tag is marked", Flag::Report),
                ]);
            }
            "web" => {
                addresses.extend([&s.login_url, &s.list_url]);
                from.extend([
                    self.inbox_words("Login page", Txt::LoginPage, "https://your-site.com/login"),
                    self.inbox_words("Page with tags", Txt::ListPage, "https://your-site.com/certificates"),
                    self.inbox_words("User name", Txt::User, ""),
                    secret("Password"),
                    self.inbox_words("Links to DXF", Txt::Links, ""),
                    self.inbox_words("Box for the name", Txt::UserBox, tr("found by itself")),
                    self.inbox_words("Box for password", Txt::PassBox, tr("found by itself")),
                ]);
            }
            _ => from.extend([
                self.folder_row("Folder", Txt::Folder, ""),
                self.inbox_words("File types", Txt::Types, "dxf, svg, png"),
                self.check_box("Look in its subfolders too", Flag::Subfolders),
                self.check_box("Take the files that are there already", Flag::OldFiles),
                self.check_box("Move marked files to the subfolder \"Marked\"", Flag::MoveMarked),
            ]),
        }
        if addresses.iter().any(|a| a.trim().to_lowercase().starts_with("http://") && !["localhost", "127.0.0.1"].iter().any(|h| a.contains(h))) {
            from.push(text(tr("This address starts with http, so others on the way can read your token or password. Use https if the website has it.")).size(12).color(AMBER).into());
        }
        if s.mode != "folder" {
            from.push(self.check_box("Check the certificate of the website (leave this on)", Flag::CheckSite));
        }
        from.push(self.num("Check every", Num::InboxEvery, "seconds"));
        let mut test = row![press(if d.testing { "Testing" } else { "Test the connection" }, (!d.testing).then_some(More::Test))].spacing(10).align_y(Alignment::Center);
        if let Some(r) = &d.test {
            test = test.push(match r {
                Ok(t) => text(t).size(12).color(GREEN),
                Err(e) => text(e).size(12).color(RED),
            });
        }
        from.push(test.into());
        let pens: Vec<PenChoice> = self.editor.doc.pens.iter().take(16.max(s.pen + 1)).enumerate().map(|(i, p)| PenChoice(i, p.name.clone())).collect();
        let chosen = pens.iter().find(|p| p.0 == s.pen).cloned();
        let mut open = vec![
            self.check_box("Open a new tag by itself when the field is free. It never marks by itself", Flag::AutoOpen),
            self.check_box("Keep the place it has in its file, instead of the middle", Flag::KeepPlace),
            row_of("Pen for drawings", pick_list(pens, chosen, |p| Message::More(More::InboxPen(p.0))).text_size(13).padding([5, 8]).width(Length::Fill).style(list)),
            self.check_box("Fill closed shapes", Flag::AutoFill),
        ];
        if s.auto_hatch {
            open.push(self.num("Line distance", Num::InboxGap, "mm"));
            open.push(self.num("Angle", Num::InboxAngle, "°"));
        }
        open.push(self.folder_row("Fixed parts from", Txt::Frame, "a project with a frame, logo or pens"));
        open.push(self.folder_row("Templates folder", Txt::Templates, "the usual one"));
        let inside = column![section("Where tags come from", from), section("When a tag is opened", open)].spacing(10);
        window("Inbox settings", inside.into(), vec![space::horizontal().into(), cancel("Cancel"), main_press("Save", Some(More::SaveInbox))], (720.0, 640.0))
    }

    // ------------------------------------------------------------ calibration

    pub fn calibration_box(&self) -> El<'_> {
        let w = &self.desk.wizard;
        let (en, ar, words) = PAGES[w.step];
        let dots = Row::with_children((0..STEPS).map(|i| {
            container(space()).width(10).height(10).style(dot(if i == w.step { RED } else if i < w.step { Color { a: 0.4, ..RED } } else { LINE })).into()
        })).spacing(6);
        let head = row![text(format!("Step {} of {STEPS}  ·  الخطوة {} من {STEPS}", w.step + 1, w.step + 1)).size(12).color(MUTED), space::horizontal(), dots].align_y(Alignment::Center);
        let mut page = column![
            container(svg(picture(w.step, w.lens)).width(400).height(200)).center_x(Length::Fill),
            row![text(en).size(17).font(BOLD), space::horizontal(), text(ar).size(17).font(BOLD)],
        ].spacing(10);
        for (e, a) in words {
            page = page.push(text(*e).size(13));
            page = page.push(container(text(*a).size(13).color(MUTED)).align_right(Length::Fill));
        }
        let both = |en: &'static str, ar: &'static str, n: Num| -> El<'_> {
            row![text(format!("{en}  /  {ar}")).size(13).width(Length::Fill), self.number_box(n), label("mm")].spacing(8).align_y(Alignment::Center).into()
        };
        match w.step {
            1 => {
                page = page.push(both("Size written on the lens", "المقاس المكتوب على العدسة", Num::CalLens));
                page = page.push(note(format!("Field size now  /  مساحة العمل الحالية: {} mm", fields::show(self.settings.field_size))));
            }
            2 => {
                page = page.push(both("Square size", "مقاس المربع", Num::CalSize));
                let pens: Vec<PenChoice> = self.editor.doc.pens.iter().take(16.max(self.edited_pen + 1)).enumerate().map(|(i, p)| PenChoice(i, p.name.clone())).collect();
                let chosen = pens.iter().find(|p| p.0 == self.edited_pen).cloned();
                page = page.push(row![text("Pen  /  القلم").size(13).width(Length::Fill), pick_list(pens, chosen, |p| Message::EditPen(p.0)).text_size(13).padding([5, 8]).width(180).style(list)].align_y(Alignment::Center));
                if let Some(p) = self.editor.doc.pens.get(self.edited_pen) {
                    page = page.push(note(format!("{} %, {} mm/s, {} kHz", fields::show(p.power), fields::show(p.speed), fields::show(p.frequency))));
                }
            }
            3 => page = page.push(self.test_buttons()),
            4 => {
                page = page.push(both("Width along X", "العرض على اتجاه X", Num::CalX));
                page = page.push(both("Height along Y", "الارتفاع على اتجاه Y", Num::CalY));
            }
            5 => page = page.push(self.result()).push(self.test_buttons()),
            _ => {}
        }
        if !w.problem.is_empty() {
            page = page.push(text(&w.problem).size(13).color(RED));
        }
        let stop = button(row![icon(Icon::stop, 18.0), text("Stop (F4)  /  إيقاف").size(13)].spacing(6).align_y(Alignment::Center)).padding([7, 12]).style(outlined).on_press(Message::Do(Do::Stop));
        let next = if w.step + 1 < STEPS { "Next  /  التالي" } else if w.saved { "Saved  /  تم الحفظ" } else { "Save  /  حفظ" };
        let feet = row![
            cancel("Close  /  إغلاق"), stop, space::horizontal(),
            button(text("Back  /  السابق").size(13).font(BOLD)).padding([8, 14]).style(outlined).on_press_maybe((w.step > 0).then_some(Message::More(More::Back))),
            main_press(next, (w.step + 1 < STEPS || !w.saved).then_some(More::Next)),
        ].spacing(8).align_y(Alignment::Center);
        let inside = column![head, scrollable(container(page).padding(Padding::ZERO.right(12))).height(Length::Fill), feet].spacing(12);
        container(inside).padding(20).width(660).height(660).style(dialog).into()
    }

    fn test_buttons(&self) -> El<'_> {
        if !self.state.is_connected() {
            let words = if self.state == State::Connecting { "Connecting  /  جاري الاتصال" } else { "Connect the laser  /  اتصل بالليزر" };
            return row![
                button(text(words).size(13).font(BOLD)).padding([8, 16]).style(filled(BLUE)).on_press_maybe((self.state == State::Disconnected).then_some(Message::Do(Do::Connect))),
                note(self.log.front().filter(|l| l.0).map_or("", |l| l.1.as_str())),
            ].spacing(10).align_y(Alignment::Center).into();
        }
        let ready = matches!(self.state, State::Idle | State::Light);
        let now = match self.state {
            State::Light => "Red light is on  /  الضوء الأحمر يعمل",
            State::Paused => "Paused  /  متوقف مؤقتاً",
            State::Marking | State::Waiting => "Marking  /  جاري الحفر",
            _ if self.settings.simulate => "Simulator, no laser  /  محاكاة بدون ليزر",
            _ => "",
        };
        column![
            row![
                button(row![icon(Icon::red, 20.0), text("Red light  /  الضوء الأحمر").size(13)].spacing(6).align_y(Alignment::Center)).padding([8, 12]).style(outlined).on_press_maybe(ready.then_some(Message::More(More::TestLight))),
                button(row![icon(Icon::mark, 20.0), text("Mark the square  /  احفر").size(13).font(BOLD)].spacing(6).align_y(Alignment::Center)).padding([8, 12]).style(filled(BLUE)).on_press_maybe(ready.then_some(Message::More(More::TestMark))),
                text(now).size(12).color(RED),
            ].spacing(8).align_y(Alignment::Center),
            progress_bar(0.0..=1.0, self.progress).girth(5),
        ].spacing(8).into()
    }

    fn result(&self) -> El<'_> {
        let (w, s) = (&self.desk.wizard, &self.settings);
        let Some(r) = &w.result else { return space().into() };
        let line = |name: &'static str, now: f64, new: f64, unit: &'static str| -> El<'_> {
            row![
                text(name).size(13).width(Length::Fill),
                text(format!("{} {unit}", fields::show(now))).size(13).color(MUTED).width(110),
                text(format!("{} {unit}", fields::show(new))).size(13).font(BOLD).width(110),
            ].into()
        };
        let lens = if s.lens_area > 0.0 { s.lens_area } else { s.field_size };
        let mut all = column![
            text(format!("The square was {:+.1} % in X and {:+.1} % in Y.", r.error_x, r.error_y)).size(13),
            row![space::horizontal(), text("Now  /  الآن").size(12).color(MUTED).width(110), text("New  /  الجديد").size(12).color(MUTED).width(110)],
            line("Field size  /  مساحة العمل", s.field_size, r.field_size, "mm"),
            line("Scale X", s.scale_x, r.scale_x, "%"),
            line("Scale Y", s.scale_y, r.scale_y, "%"),
            line("Lens can mark  /  مقاس العدسة", lens, w.lens, "mm"),
        ].spacing(6);
        if r.uneven {
            all = all.push(text("Width and height differ a lot. Did you measure along the arrows?  /  الفرق بين العرض والارتفاع كبير، تأكد من القياس.").size(12).color(AMBER));
        }
        if w.saved {
            all = all.push(text("Saved. Mark the square again to check.  /  تم الحفظ. احفر المربع مرة ثانية للتأكد.").size(13).font(BOLD).color(GREEN));
        }
        container(all).padding(12).width(Length::Fill).style(card(Color::WHITE)).into()
    }

    pub fn sure_box<'a>(&'a self, what: &'a Sure) -> El<'a> {
        let (question, words, yes) = match what {
            Sure::Tags => ("Remove these tags?", format!("{} {}. {}", tr("Tags:"), self.desk.chosen.len(), tr("LaserDesk deletes its copy and does not fetch them again. The website or folder keeps its own.")), "Remove"),
            Sure::Template(n) => ("Delete this template?", format!("\"{n}\" {}", tr("cannot be brought back.")), "Delete"),
            Sure::Replace(n) => ("Replace this template?", format!("{} \"{n}\". {}", tr("There is already a template"), tr("Its old design is lost.")), "Replace"),
            Sure::Preset(n) => ("Delete this preset?", format!("\"{n}\" {}", tr("cannot be brought back.")), "Delete"),
            Sure::Unsaved(_) => ("Delete this unsaved work?", tr("It cannot be brought back.").to_owned(), "Delete"),
            Sure::Jig(n) => ("Delete this jig layout?", format!("\"{n}\" {}", tr("cannot be brought back.")), "Delete"),
        };
        let inside = column![
            heading(question),
            text(words).size(14),
            row![space::horizontal(), cancel("Cancel"), button(text(tr(yes)).size(13).font(BOLD)).padding([8, 18]).style(filled(RED)).on_press(Message::More(More::Yes))].spacing(8),
        ].spacing(16);
        container(inside).padding(22).width(460).style(dialog).into()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct PenChoice(usize, String);

impl std::fmt::Display for PenChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
