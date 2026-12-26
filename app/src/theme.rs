//! Colours, icons and the look of buttons and boxes.

use iced::widget::{button, checkbox, container, pick_list, svg, text_input};
use iced::{Background, Border, Color, Shadow, Theme};

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const INK: Color = rgb(0x1f2937);
pub const MUTED: Color = rgb(0x6b7280);
pub const LINE: Color = rgb(0xe5e7eb);
pub const SOFT: Color = rgb(0xf6f7f9);
pub const CANVAS: Color = rgb(0xf1f3f6);
pub const BLUE: Color = rgb(0x2563eb);
pub const BLUE_SOFT: Color = rgb(0xeaf1ff);
pub const BLUE_EDGE: Color = rgb(0xc7d7fe);
pub const GREEN: Color = rgb(0x16a34a);
pub const RED: Color = rgb(0xdc2626);
pub const RED_SOFT: Color = rgb(0xfef2f2);
pub const AMBER: Color = rgb(0xb45309);

pub fn theme() -> Theme {
    Theme::custom("LaserDesk", iced::theme::Palette { background: Color::WHITE, text: INK, primary: BLUE, success: GREEN, warning: AMBER, danger: RED })
}

macro_rules! icons {
    ($($name:ident)*) => {
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub fn handle(self) -> svg::Handle {
                match self { $(Self::$name => {
                    static H: std::sync::LazyLock<svg::Handle> = std::sync::LazyLock::new(||
                        svg::Handle::from_memory(include_bytes!(concat!("../assets/icons/", stringify!($name), ".svg")).as_slice()));
                    H.clone()
                }),* }
            }
        }
    };
}
icons!(new open save imp undo redo grp ungrp ctr gear select line rect ellipse copy paste trash polygon star text point spiral qr up down red mark stop zoomsel field mirror_h mirror_v rot_l rot_r eye arc measure calib template jig circle moveby copyby rotateby offset menu pan material arctext hatch array fillet snap cut selall align search typehere angle barcode image serial inbox globe tag usb export info grid al_left al_center al_right f_font pen dxf f_x f_y f_w f_h f_height f_widthr f_italic f_spacing f_linesp f_arcr f_name clock sliders bulb chev_right chev_down spin_up spin_down dm pause play start history);

pub fn edge(color: Color, radius: f32) -> Border {
    Border { color, width: 1.0, radius: radius.into() }
}

fn plain(bg: Color, ink: Color, border: Border) -> button::Style {
    button::Style { background: Some(bg.into()), text_color: ink, border, shadow: Shadow::default(), snap: true }
}

/// Flat button of the tool bars; `on` = chosen.
pub fn flat(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let mut s = match (on, status) {
            (true, _) => plain(BLUE_SOFT, BLUE, edge(BLUE_EDGE, 7.0)),
            (_, button::Status::Hovered | button::Status::Pressed) => plain(SOFT, INK, edge(LINE, 7.0)),
            _ => plain(Color::TRANSPARENT, INK, edge(Color::TRANSPARENT, 7.0)),
        };
        if status == button::Status::Disabled {
            s.text_color = rgb(0xb6bcc6);
        }
        s
    }
}

pub fn outlined(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered | button::Status::Pressed => plain(SOFT, INK, edge(rgb(0xcbd2dc), 7.0)),
        button::Status::Disabled => plain(Color::WHITE, rgb(0xb6bcc6), edge(LINE, 7.0)),
        button::Status::Active => plain(Color::WHITE, INK, edge(rgb(0xd5dae2), 7.0)),
    }
}

/// Filled button in one colour.
pub fn filled(color: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| match status {
        button::Status::Disabled => plain(Color { a: 0.35, ..color }, Color::WHITE, edge(Color::TRANSPARENT, 8.0)),
        button::Status::Hovered | button::Status::Pressed => {
            let d = |c: f32| c * 0.88;
            plain(Color::from_rgb(d(color.r), d(color.g), d(color.b)), Color::WHITE, edge(Color::TRANSPARENT, 8.0))
        }
        button::Status::Active => plain(color, Color::WHITE, edge(Color::TRANSPARENT, 8.0)),
    }
}

pub fn tile(color: Color, on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let mut s = plain(if on { RED_SOFT } else { Color::WHITE }, color, Border { width: 1.5, ..edge(Color { a: 0.55, ..color }, 9.0) });
        match status {
            button::Status::Hovered | button::Status::Pressed => s.background = Some(RED_SOFT.into()),
            button::Status::Disabled => {
                s.text_color = Color { a: 0.35, ..color };
                s.border.color = LINE;
            }
            button::Status::Active => {}
        }
        s
    }
}

pub fn card(bg: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(bg.into()), border: edge(LINE, 9.0), ..Default::default() }
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style { background: Some(Color::WHITE.into()), border: edge(LINE, 0.0), ..Default::default() }
}

pub fn dialog(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::WHITE.into()),
        // no shadow: without a graphics card iced 0.14 paints it over the window again and again
        border: edge(LINE, 12.0),
        ..Default::default()
    }
}

pub fn veil(_: &Theme) -> container::Style {
    container::Style { background: Some(Color::from_rgba8(15, 23, 42, 0.35).into()), ..Default::default() }
}

pub fn dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(color.into()), border: edge(Color::from_rgba8(0, 0, 0, 0.12), 20.0), ..Default::default() }
}

pub fn input(wrong: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: Background::Color(if wrong { RED_SOFT } else { Color::WHITE }),
            border: edge(if wrong { RED } else if focused { BLUE } else { rgb(0xd5dae2) }, 6.0),
            icon: MUTED,
            placeholder: rgb(0xa3aab5),
            value: if status == text_input::Status::Disabled { MUTED } else { INK },
            selection: BLUE_EDGE,
        }
    }
}

pub fn check(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let mut s = checkbox::primary(theme, status);
    s.border.radius = 5.0.into();
    s
}

pub fn list(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let on = !matches!(status, pick_list::Status::Active);
    pick_list::Style {
        text_color: INK,
        placeholder_color: MUTED,
        handle_color: MUTED,
        background: Color::WHITE.into(),
        border: edge(if on { BLUE } else { rgb(0xd5dae2) }, 6.0),
    }
}
