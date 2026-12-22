//! The Tesla Mobile dashboard, as earlier versions exported it: the frame
//! grows a date bar on top ("Saturday, November 7, 2026   1:05:09 PM")
//! and a data bar at the bottom or top, dark grey across the whole width.
//! In the editor each bar can be moved and resized on its own (see
//! export::layout).
//! The data bar: brake and gear in circles at the left, steering wheel
//! and accelerator at the right, and blinkers, speed and the Autopilot
//! state in the middle.

use super::overlay::{DashState, Painter, Picture};
use crate::dashboard::{autopilot_words, gear_letter, icon_set, BLUE};
use iced::widget::canvas::{self, Frame, Path, Text};
use iced::{mouse, Color, Point, Radians, Rectangle, Renderer, Size, Theme};

const BAR: Color = Color { r: 0x1a as f32 / 255.0, g: 0x1a as f32 / 255.0, b: 0x1a as f32 / 255.0, a: 1.0 };
const LINE: Color = Color { r: 0x33 as f32 / 255.0, g: 0x33 as f32 / 255.0, b: 0x33 as f32 / 255.0, a: 1.0 };
const GREEN: Color = Color { r: 0x34 as f32 / 255.0, g: 0xd3 as f32 / 255.0, b: 0x99 as f32 / 255.0, a: 1.0 };

fn grey(v: u8) -> Color {
    Color::from_rgb8(v, v, v)
}

fn even(n: f64) -> u32 {
    let r = n.round() as u32;
    r + r % 2
}

/// The two bars' heights for a frame `width` wide: date W/45, data W/38.
pub fn bar_heights(width: u32) -> (u32, u32) {
    (even(width as f64 / 45.0), even(width as f64 / 38.0))
}

/// Full date in the selected language followed by the recording time.
pub fn date_line(t: crate::library::LocalSecs, h24: bool) -> String {
    let days = t.div_euclid(86400);
    let date = chrono::NaiveDate::from_num_days_from_ce_opt((days + 719_163) as i32).unwrap_or_default();
    let date = crate::i18n::calendar_date(date, true);
    let time = crate::dashboard::time_of_day(t.rem_euclid(86400), h24);
    format!("{date}   {time}")
}

/// The date bar's drawing, at whatever size it's given, its text `.1`
/// times the usual size (the Date Bar Size).
struct Date(String, f32);

impl<M> canvas::Program<M> for Date {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, b: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, b.size());
        f.fill_rectangle(Point::ORIGIN, b.size(), BAR);
        f.fill_rectangle(Point::new(0.0, b.height - 1.0), Size::new(b.width, 1.0), LINE);
        f.fill_text(Text {
            content: self.0.to_string(),
            position: Point::new(b.width / 2.0, b.height / 2.0),
            color: Color::WHITE,
            // Bigger than usual, kept inside the bar.
            size: (b.height * 0.55 * self.1).min(b.height * 0.85).into(),
            font: crate::theme::INTER,
            align_x: iced::widget::text::Alignment::Center,
            align_y: iced::alignment::Vertical::Center,
            ..Text::default()
        });
        vec![f.into_geometry()]
    }
}

/// The date bar, filling what it's given (the export, or the editor
/// while it plays); `size`: the Date Bar Size.
pub fn date_bar<'a, M: 'a>(line: String, size: f32) -> iced::Element<'a, M> {
    iced::widget::canvas(Date(line, size)).width(iced::Length::Fill).height(iced::Length::Fill).into()
}

/// The date bar.
pub fn paint_date(painter: &mut Painter, width: u32, height: u32, line: &str, size: f32) -> Picture {
    let c = iced::widget::canvas(Date(line.to_string(), size)).width(width as f32).height(height as f32);
    painter.paint::<()>(c.into(), Size::new(width, height))
}

struct DataBar {
    state: DashState,
    metric: bool,
    /// The separator on the bar's top edge (bar at the bottom) or bottom.
    line_on_top: bool,
    /// Label Size (the speed's unit) and Value Size (the speed, gear and
    /// Autopilot words); the circles and icons keep to the bar.
    sizes: (f32, f32),
}

impl<M> canvas::Program<M> for DataBar {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, b: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, b.size());
        let (w, h) = (b.width, b.height);
        f.fill_rectangle(Point::ORIGIN, b.size(), BAR);
        f.fill_rectangle(Point::new(0.0, if self.line_on_top { 0.0 } else { h - 1.0 }), Size::new(w, 1.0), LINE);
        let y = h / 2.0;
        let text = |f: &mut Frame, s: String, x: f32, size: f32, color: Color, align: iced::widget::text::Alignment, bold: bool| {
            f.fill_text(Text {
                content: s,
                position: Point::new(x, y),
                color,
                size: size.into(),
                font: if bold { crate::theme::bold(crate::theme::INTER) } else { crate::theme::INTER },
                align_x: align,
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        };
        use iced::widget::text::Alignment::{Center, Left, Right};
        let Some(m) = self.state.telemetry.as_ref() else {
            text(&mut f, crate::i18n::t("app.parked").to_string(), w / 2.0, h * 0.45, Color::WHITE, Center, true);
            return vec![f.into_geometry()];
        };
        let r = (h * 0.38).round();
        let diam = r * 2.0;
        let gap = (r * 0.5).round();
        let edge = (w * 0.03).round();
        let brake_x = edge + r;
        let gear_x = edge + diam + gap + r;
        let accel_x = w - edge - r;
        let steer_x = w - edge - diam - gap - r;
        let base_spacing = w * 0.32 / 3.0;
        let (label, value) = self.sizes;
        // Bigger than usual, text keeps to its place in the middle group
        // (about `chars` characters in `room`), as earlier versions' editor
        // capped it.
        let fit = |size: f32, scale: f32, chars: f32, room: f32| if scale > 1.0 { (size * scale).min((room / (chars * 0.55)).max(size)) } else { size * scale };
        let speed_gap = diam * 0.08;
        let speed_size = fit(diam * 0.95, value, 5.0, base_spacing).min(h * 0.85);
        let unit_size = fit(diam * 0.65, label, 4.0, base_spacing * 0.7).min(h * 0.85);
        let mode_size = fit(diam * 0.65, value, 16.0, base_spacing).min(h * 0.85);

        // Reserve the width of KM/H plus half the widest translated mode.
        // Keep the instruments still when the Autopilot state changes.
        let longest = (0..=3).map(|a| autopilot_words(a).chars().count()).max().unwrap_or(0);
        let half_mode = mode_size * (0.30 * longest as f32).max(3.0);
        let spacing = base_spacing.max(speed_gap + unit_size * 3.0 + gap + half_mode).min(w * 0.18);
        let cx = w / 2.0;
        let (left_x, speed_x, ap_x, right_x) = (cx - spacing * 1.5, cx - spacing * 0.5, cx + spacing * 0.5, cx + spacing * 1.5);
        let icons = icon_set();
        let ap_on = matches!(m.autopilot_state, 1 | 2);
        let circle = |f: &mut Frame, x: f32, color: Color| f.fill(&Path::circle(Point::new(x, y), r), color);
        let image = |f: &mut Frame, x: f32, size: f32, handle: &iced::widget::image::Handle, turn: f32| {
            f.draw_image(Rectangle::new(Point::new(x - size / 2.0, y - size / 2.0), Size::new(size, size)), canvas::Image::new(handle.clone()).rotation(Radians(turn.to_radians())));
        };

        // Brake: dark red when pressed.
        circle(&mut f, brake_x, if m.brake_applied { Color::from_rgb8(0x50, 0, 0) } else { grey(0x30) });
        image(&mut f, brake_x, diam * 0.6, if m.brake_applied { &icons.brake_on } else { &icons.brake_off }, 0.0);
        // Gear: blue under Autopilot.
        circle(&mut f, gear_x, if ap_on { BLUE } else { grey(0x40) });
        text(&mut f, gear_letter(m.gear_state).to_string(), gear_x, (diam * 0.70 * value).min(diam * 0.85), Color::WHITE, Center, true);
        // Blinkers (on for the first 400 of 700 ms).
        let blink = self.state.blink_ms < 400;
        for (on, x, handle) in [(m.blinker_on_left, left_x, &icons.blink_left), (m.blinker_on_right, right_x, &icons.blink_right)] {
            let lit = on && blink;
            let size = diam * 0.9;
            // The icons are 200 x 175: drawn in a box that shape, so their
            // tips aren't cut off.
            let width = size * 200.0 / 175.0;
            f.draw_svg(
                Rectangle::new(Point::new(x - width / 2.0, y - size / 2.0), Size::new(width, size)),
                iced::advanced::svg::Svg::new(handle.clone()).color(if lit { GREEN } else { grey(0x40) }),
            );
        }
        // Speed and its unit.
        let mps = m.vehicle_speed_mps.abs();
        let speed = if self.metric { (mps * 3.6).round() } else { (mps * 2.236_936_292_054_402).round() };
        let unit = crate::i18n::t(if self.metric { "ui.dashboard.kmh" } else { "ui.dashboard.mph" });
        text(&mut f, format!("{speed}"), speed_x - speed_gap, speed_size, Color::WHITE, Right, true);
        text(&mut f, unit.to_string(), speed_x + speed_gap, unit_size, grey(0x80), Left, false);
        // Autopilot state.
        text(&mut f, autopilot_words(m.autopilot_state).to_string(), ap_x, mode_size, if ap_on { BLUE } else { grey(0x80) }, Center, false);
        // Steering wheel, turned.
        image(&mut f, steer_x, diam, if ap_on { &icons.wheel_on } else { &icons.wheel_off }, self.state.steering);
        // Accelerator: lighter when pressed past 5%.
        let accel = if m.accelerator_pedal_position > 1.0 { m.accelerator_pedal_position } else { m.accelerator_pedal_position * 100.0 };
        circle(&mut f, accel_x, if accel > 5.0 { grey(0x50) } else { grey(0x30) });
        image(&mut f, accel_x, diam * 0.6, if accel > 5.0 { &icons.accel_on } else { &icons.accel_off }, 0.0);
        vec![f.into_geometry()]
    }
}

/// The data bar, filling what it's given; `sizes`: Label Size and Value
/// Size.
pub fn data_bar<'a, M: 'a>(state: DashState, metric: bool, line_on_top: bool, sizes: (f32, f32)) -> iced::Element<'a, M> {
    iced::widget::canvas(DataBar { state, metric, line_on_top, sizes }).width(iced::Length::Fill).height(iced::Length::Fill).into()
}

/// The data bar.
pub fn paint_data(painter: &mut Painter, width: u32, height: u32, state: &DashState, metric: bool, line_on_top: bool, sizes: (f32, f32)) -> Picture {
    let c = iced::widget::canvas(DataBar { state: state.clone(), metric, line_on_top, sizes }).width(width as f32).height(height as f32);
    painter.paint::<()>(c.into(), Size::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_and_date_line() {
        // A 6-camera High export (3258 wide): 72 and 86 px bars.
        assert_eq!(bar_heights(3258), (72, 86));
        let t = crate::library::parse_stamp("2026-11-07_13-05-09").unwrap();
        assert_eq!(date_line(t, false), "Saturday, November 7, 2026   1:05:09 PM");
        let mut p = Painter::new().unwrap();
        let state = DashState {
            telemetry: Some(crate::sei::SeiMetadata { gear_state: 1, vehicle_speed_mps: 26.8, autopilot_state: 1, blinker_on_left: true, brake_applied: true, ..Default::default() }),
            time: String::new(),
            steering: 15.0,
            blink_ms: 0,
        };
        let pic = paint_data(&mut p, 3258, 86, &state, false, true, (1.0, 1.0));
        assert_eq!((pic.width, pic.height), (3258, 86));
        // Opaque bar colour away from everything drawn on it.
        let at = |x: usize, y: usize| pic.rgba[(y * 3258 + x) * 4..(y * 3258 + x) * 4 + 4].to_vec();
        assert_eq!(at(700, 10), vec![0x1a, 0x1a, 0x1a, 255]);
        if let Some(path) = std::env::var_os("SENTRY_DUMP_OVERLAY") {
            ::image::RgbaImage::from_raw(3258, 86, pic.rgba.clone()).unwrap().save(path).unwrap();
        }
        let date = paint_date(&mut p, 3258, 72, &date_line(t, false), 1.0);
        assert_eq!(date.rgba.len(), 3258 * 72 * 4);
    }
}
