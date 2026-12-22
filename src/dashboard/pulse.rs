//! Pulse, shared between the player, the live editor and the burned-in export.

use super::{AccelMode, Dash, BLUE, GREEN};
use crate::i18n::t;
use crate::sei::SeiMetadata;
use crate::theme::{bold, semibold, INTER};
use iced::widget::canvas::{self, Frame, Path, Stroke, Text};
use iced::widget::text::Alignment::{self, Center, Left};
use iced::{mouse, Color, Element, Length, Point, Radians, Rectangle, Renderer, Size, Theme};

/// The graph covers ten seconds of recording, with the playhead 9% in.
pub const HISTORY: f64 = 0.9;
pub const FUTURE: f64 = 9.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Seconds relative to the picture currently on screen.
    pub t: f32,
    pub g: f32,
    pub fsd: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Trace {
    pub readings: Vec<Reading>,
    pub pending: bool,
}

pub const SIZE: iced::Size = iced::Size::new(510.0, 188.0);
pub const RADIUS: f32 = 24.0;

pub fn height(width: f32) -> f32 {
    width * SIZE.height / SIZE.width
}

/// Apply a little hysteresis at the displayed precision. A reading on
/// the boundary between two hundredths should not toggle every frame.
fn stable_g(g: f32, last: f32) -> f32 {
    if g.abs() <= 0.012 || (last == 0.0 && g.abs() < 0.018) {
        0.0
    } else if (g - last).abs() < 0.011 {
        last
    } else {
        (g * 100.0).round() / 100.0
    }
}

/// Process each clip once in recording order. A centered window rejects
/// a single bump without shifting a sustained change later in the video.
/// The result is independent of playback rate, rendering order and seeks.
pub fn smooth_g(raw: &[(f64, SeiMetadata)]) -> Vec<f32> {
    const RADIUS_SECS: f64 = 0.20;
    let mut result = Vec::with_capacity(raw.len());
    let mut last = 0.0;
    for (i, (time, m)) in raw.iter().enumerate() {
        if !m.linear_acceleration_mps2_y.is_finite() {
            result.push(f32::NAN);
            last = 0.0;
            continue;
        }
        if i > 0 && time - raw[i - 1].0 > RADIUS_SECS {
            last = 0.0;
        }
        let left = raw[..i].partition_point(|(t, _)| *t < time - RADIUS_SECS);
        let right = i + raw[i..].partition_point(|(t, _)| *t <= time + RADIUS_SECS);
        let (mut sum, mut min, mut max, mut count) = (0.0, f64::INFINITY, f64::NEG_INFINITY, 0);
        for (_, sample) in &raw[left..right] {
            let g = super::longitudinal_g(sample);
            if g.is_finite() {
                sum += g;
                min = min.min(g);
                max = max.max(g);
                count += 1;
            }
        }
        if count >= 3 {
            sum -= min + max;
            count -= 2;
        }
        last = stable_g((sum / count as f64) as f32, last);
        result.push(last);
    }
    result
}

/// The cached curve samples every other frame. Keep the number, bar,
/// label and dot on that curve even between samples. A lone frame or a
/// cold cache can still show its own signed acceleration.
pub fn current_g(trace: &[Reading], m: &SeiMetadata) -> f32 {
    if !m.linear_acceleration_mps2_y.is_finite() {
        return f32::NAN;
    }
    let at = trace.partition_point(|s| s.t < 0.0);
    trace[at.saturating_sub(1)..(at + 1).min(trace.len())]
        .iter()
        .min_by(|a, b| a.t.abs().total_cmp(&b.t.abs()))
        .filter(|s| s.t.abs() <= 0.10)
        .map_or_else(|| stable_g(super::longitudinal_g(m) as f32, 0.0), |s| s.g)
}

pub fn view<'a, M: 'a>(dash: Dash<'a>, mut trace: Vec<Reading>) -> Element<'a, M> {
    let g = dash.telemetry.map(|m| current_g(&trace, m)).filter(|g| g.is_finite());
    if let (Some(m), Some(g)) = (dash.telemetry, g) {
        let at = trace.partition_point(|s| s.t < 0.0);
        if trace.get(at).is_none_or(|s| s.t != 0.0) {
            trace.insert(at, Reading { t: 0.0, g, fsd: m.autopilot_state == 1 });
        }
    }
    iced::widget::canvas(Panel { dash, trace, g }).width(Length::Fill).height(Length::Fill).into()
}

struct Panel<'a> {
    dash: Dash<'a>,
    trace: Vec<Reading>,
    g: Option<f32>,
}

fn white(a: f32) -> Color {
    Color { a, ..Color::WHITE }
}

const RED: Color = iced::color!(0xff536b);
const MINT: Color = iced::color!(0x4aeda0);
const CYAN: Color = iced::color!(0x60c8ff);

fn label(f: &mut Frame, words: impl Into<String>, at: (f32, f32), size: f32, color: Color, align_x: Alignment, heavy: bool) {
    f.fill_text(Text {
        content: words.into(),
        position: Point::new(at.0, at.1),
        size: size.into(),
        font: if heavy { bold(INTER) } else { semibold(INTER) },
        color,
        align_x,
        align_y: iced::alignment::Vertical::Center,
        ..Text::default()
    });
}

fn pill(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    Path::rounded_rectangle(Point::new(x, y), Size::new(w, h), radius.min(w * 0.5).into())
}

fn stroke(color: Color, width: f32) -> Stroke<'static> {
    Stroke::default().with_color(color).with_width(width)
}

fn motion(g: f32) -> (Color, &'static str) {
    if g <= -0.005 {
        (RED, t("ui.dashboard.decel"))
    } else if g >= 0.005 {
        (MINT, t("ui.dashboard.accel"))
    } else {
        (Color::WHITE, t("ui.dashboard.steady"))
    }
}

impl<M> canvas::Program<M> for Panel<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        f.scale((bounds.width / SIZE.width).min(bounds.height / SIZE.height));
        let surface = pill(0.5, 0.5, 509.0, 187.0, RADIUS);
        let glass = canvas::gradient::Linear::new(Point::ORIGIN, Point::new(0.0, SIZE.height))
            .add_stop(0.0, Color::from_rgba8(57, 61, 72, 0.73))
            .add_stop(0.52, Color::from_rgba8(31, 34, 44, 0.81))
            .add_stop(1.0, Color::from_rgba8(11, 13, 19, 0.90));
        f.fill(&surface, glass);
        f.stroke(&surface, stroke(white(0.24), 0.8));

        let d = &self.dash;
        let Some(m) = d.telemetry else {
            label(&mut f, t("ui.dashboard.noTelemetry"), (255.0, 94.0), 18.0, white(0.8), Center, false);
            return vec![f.into_geometry()];
        };
        let icons = super::icons();
        let active = matches!(m.autopilot_state, 1 | 2);
        // Keep enlarged text inside its instrument, including long translations.
        let value = d.value.min(1.15);
        let small = d.label.min(1.18);
        let bitmap = |f: &mut Frame, x, y, size: f32, icon: &iced::widget::image::Handle, angle: f32| {
            f.draw_image(
                Rectangle::new(Point::new(x - size * 0.5, y - size * 0.5), Size::new(size, size)),
                canvas::Image::new(icon.clone()).rotation(Radians(angle.to_radians())),
            );
        };
        for (x, gear) in [(36.0, 0), (62.5, 2), (89.0, 3), (115.5, 1)] {
            let on = m.gear_state == gear;
            if on {
                let key = pill(x - 11.5, 19.0, 23.0, 24.0, 7.0);
                f.fill(&key, if active { BLUE } else { white(0.18) });
                f.stroke(&key, stroke(white(0.28), 0.8));
            }
            label(&mut f, super::gear_letter(gear), (x, 31.0), 14.0 * value, white(if on { 1.0 } else { 0.52 }), Center, true);
        }
        if active {
            for r in [18.0, 21.0, 24.0] {
                f.fill(&Path::circle(Point::new(47.0, 67.0), r), Color { a: 0.07, ..BLUE });
            }
        }
        bitmap(&mut f, 47.0, 67.0, 32.0, if active { &icons.wheel_on } else { &icons.wheel_off }, d.steering);
        let angle = m.steering_wheel_angle.round() as i32;
        label(&mut f, format!("{angle}°").replace('-', "−"), (72.0, 67.0), 15.0 * value, Color::WHITE, Left, true);
        for (x, on, arrow) in [(175.0, m.blinker_on_left, &icons.blink_left), (335.0, m.blinker_on_right, &icons.blink_right)] {
            let lit = on && (!d.playing || d.blink_ms < 400);
            f.draw_svg(
                Rectangle::new(Point::new(x - 13.5, 23.0), Size::new(27.0, 23.625)),
                iced::advanced::svg::Svg::new(arrow.clone()).color(if on { GREEN } else { Color::WHITE }).opacity(if lit { 1.0_f32 } else { 0.16_f32 }),
            );
        }
        let speed = m.vehicle_speed_mps.abs() * if d.metric { 3.6 } else { 2.236_936_292_054_402 };
        label(&mut f, format!("{}", speed.round()), (255.0, 28.5), 47.0 * value.min(1.06), Color::WHITE, Center, true);
        let unit = t(if d.metric { "ui.dashboard.kmh" } else { "ui.dashboard.mph" });
        label(&mut f, unit.to_lowercase(), (255.0, 57.8), 12.0 * small, white(0.8), Center, false);

        let chip = pill(367.5, 17.0, 115.0, 28.0, 14.0);
        f.fill(&chip, if active { Color { a: 0.22, ..BLUE } } else { white(0.06) });
        f.stroke(&chip, stroke(if active { Color::from_rgba8(113, 166, 255, 0.70) } else { white(0.23) }, 0.85));
        let mode = super::autopilot_words(m.autopilot_state);
        let font_size = (14.0 * small).min(179.0 / mode.chars().count() as f32);
        label(&mut f, mode, (425.0, 31.0), font_size, if active { iced::color!(0xb4d1ff) } else { white(0.86) }, Center, false);
        // The pedals show the corresponding SEI fields, independently of
        // the G-force meter. Regeneration can slow the car with neither lit.
        bitmap(&mut f, 397.0, 69.0, 26.0, if m.brake_applied { &icons.brake_on } else { &icons.brake_off }, 0.0);
        let pct = super::accel_percent(m).clamp(0.0, 100.0);
        let pedal = match d.accel {
            AccelMode::IconBar => &icons.white.fill[((pct / 100.0) * super::FILL_STEPS as f64).round() as usize],
            _ if pct > 5.0 => &icons.white.on,
            _ => &icons.accel_off,
        };
        bitmap(&mut f, 453.0, 69.0, 26.0, pedal, 0.0);
        if d.accel == AccelMode::SideBar && pct > 0.0 {
            let h = 24.0 * pct as f32 / 100.0;
            f.fill(&pill(468.0, 81.0 - h, 3.0, h, 1.5), white(0.80));
        }
        f.fill_rectangle(Point::new(21.0, 92.0), Size::new(468.0, 0.8), white(0.18));
        if let Some(g) = self.g {
            self.graph(&mut f, g, m.autopilot_state == 1);
        }
        vec![f.into_geometry()]
    }
}

impl Panel<'_> {
    fn graph(&self, f: &mut Frame, g: f32, fsd: bool) {
        let (color, action) = motion(g);
        let small = self.dash.label.min(1.12);
        let value = self.dash.value.min(1.15);
        // Split meter, negative left and positive right.
        for (x, c) in [(164.0, RED), (258.0, MINT)] {
            f.fill(&pill(x, 74.0, 88.0, 6.5, 3.25), Color { a: 0.18, ..c });
        }
        let width = 88.0 * (g.abs() / 0.42).min(1.0);
        if width > 0.5 {
            f.fill(&pill(if g < 0.0 { 252.0 - width } else { 258.0 }, 74.0, width, 6.5, 3.25), color);
        }
        f.fill_rectangle(Point::new(254.3, 72.0), Size::new(1.4, 10.5), white(0.85));
        let words = if g.abs() < 0.005 { "0.00 g".to_string() } else { format!("{g:+.2} g").replace('-', "−") };
        label(f, words, (22.0, 108.0), 16.0 * value, color, Left, true);
        label(f, action, (22.0 + 68.0 * value, 109.0), 12.5 * small, white(0.94), Left, false);
        if fsd || self.trace.iter().any(|r| r.fsd) {
            f.fill(&pill(283.0, 108.0, 11.0, 2.2, 1.1), CYAN);
            label(f, "FSD", (299.0, 109.0), 11.0 * small, white(0.83), Left, false);
        }
        for (x, c, key) in [(347.0, RED, "ui.dashboard.decel"), (422.0, MINT, "ui.dashboard.accel")] {
            f.fill(&Path::circle(Point::new(x, 109.0), 3.2), c);
            let word = t(key);
            label(f, word, (x + 8.0, 109.0), (11.0 * small).min(87.0 / word.chars().count() as f32), white(0.83), Left, false);
        }

        const X: f32 = 24.0;
        const W: f32 = 462.0;
        const TOP: f32 = 122.0;
        const H: f32 = 51.0;
        const ZERO: f32 = TOP + H * 0.688;
        let x = |t: f32| X + W * (t + HISTORY as f32) / (HISTORY + FUTURE) as f32;
        let y = |g: f32| (ZERO + g * H * 0.88).clamp(TOP + 1.0, TOP + H - 1.0);
        for i in -3..=1 {
            f.fill_rectangle(Point::new(X, ZERO + 9.0 * i as f32), Size::new(W, 0.7), white(if i == 0 { 0.23 } else { 0.10 }));
        }
        for i in 1..=5 {
            for j in 0..9 {
                f.fill_rectangle(Point::new(X + W * i as f32 / 5.0 - 5.0, TOP + j as f32 * 6.0), Size::new(0.7, 2.5), white(0.17));
            }
        }
        // One polygon per continuous stretch, clipped by the graph's G
        // range. A colour stop on either side of zero splits both the
        // stroke and its translucent fill exactly where the line crosses.
        let gradient = |alpha| canvas::gradient::Linear::new(Point::new(X, ZERO - 0.45), Point::new(X, ZERO + 0.45))
            .add_stop(0.0, Color { a: alpha, ..RED })
            .add_stop(1.0, Color { a: alpha, ..MINT });
        for run in self.trace.chunk_by(|a, b| b.t - a.t <= 0.25) {
            if run.len() < 2 { continue; }
            let first = run[0];
            let last = run[run.len() - 1];
            let shape = |fill: bool| Path::new(|p| {
                p.move_to(Point::new(x(first.t), y(first.g)));
                for s in &run[1..] {
                    p.line_to(Point::new(x(s.t), y(s.g)));
                }
                if fill {
                    p.line_to(Point::new(x(last.t), ZERO));
                    p.line_to(Point::new(x(first.t), ZERO));
                    p.close();
                }
            });
            f.fill(&shape(true), gradient(0.23));
            for part in run.chunk_by(|a, b| a.fsd == b.fsd) {
                if part[0].fsd {
                    let left = x(part[0].t);
                    f.fill_rectangle(Point::new(left, ZERO - 0.65), Size::new(x(part[part.len() - 1].t) - left, 1.3), CYAN);
                }
            }
            f.stroke(&shape(false), Stroke { style: canvas::Style::Gradient(gradient(1.0).into()), width: 1.8, ..Stroke::default() });
        }
        f.fill_rectangle(Point::new(x(0.0) - 0.55, TOP), Size::new(1.1, H), white(0.86));
        let now = Point::new(x(0.0), y(g));
        f.fill(&Path::circle(now, 4.6), Color::WHITE);
        f.fill(&Path::circle(now, 3.1), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::overlay::Painter;

    #[test]
    fn pulse_uses_the_filtered_curve_between_frames_and_signed_sei_in_a_gap() {
        let m = SeiMetadata { linear_acceleration_mps2_y: 2.0601, ..Default::default() };
        let trace = [
            Reading { t: -0.04, g: -0.20, fsd: false },
            Reading { t: 0.02, g: -0.19, fsd: false },
        ];
        assert_eq!(current_g(&trace, &m), -0.19);
        assert_eq!(current_g(&[], &m), -0.21);
        assert_eq!(current_g(&[Reading { t: -0.80, ..trace[0] }], &m), -0.21);
        let raw = [
            (0.0, m.clone()),
            (1.0, SeiMetadata { linear_acceleration_mps2_y: f64::NAN, ..m.clone() }),
            (2.0, SeiMetadata { linear_acceleration_mps2_y: -0.981, ..m }),
        ];
        assert!(current_g(&trace, &raw[1].1).is_nan());
        let filtered = smooth_g(&raw);
        assert_eq!(filtered[0], -0.21);
        assert!(filtered[1].is_nan());
        assert_eq!(filtered[2], 0.10);
    }

    #[test]
    fn pulse_pedals_are_independent_of_g_and_assistance() {
        let mut painter = Painter::new().unwrap();
        let mut draw = |m: &SeiMetadata, blink_ms| {
            let dash = Dash {
                telemetry: Some(m), time: String::new(), metric: true, playing: true, blink_ms,
                scale: 1.0, accel: AccelMode::Solid, steering: 0.0, label: 1.0, value: 1.0,
            };
            painter.paint::<()>(view(dash, Vec::new()), Size::new(510, 188)).rgba
        };
        let patch = |image: &[u8], x, y| -> Vec<u8> {
            (y..y + 24).flat_map(|row: usize| {
                let start = (row * 510 + x) * 4;
                image[start..start + 24 * 4].iter().copied()
            }).collect()
        };
        let mut m = SeiMetadata { autopilot_state: 1, linear_acceleration_mps2_y: 6.867, ..Default::default() };
        let slowing = draw(&m, 0);
        m.linear_acceleration_mps2_y = -2.4525;
        let speeding = draw(&m, 0);
        let meter_pixel = |image: &[u8], x: usize| {
            let i = (77 * 510 + x) * 4;
            (image[i], image[i + 1])
        };
        let (r, g) = meter_pixel(&slowing, 210);
        assert!(r > 180 && r > g, "deceleration should light the left red bar");
        let (r, g) = meter_pixel(&speeding, 290);
        assert!(g > 180 && g > r, "acceleration should light the right green bar");
        for x in [385, 441] {
            assert_eq!(patch(&slowing, x, 57), patch(&speeding, x, 57));
        }
        m.autopilot_state = 0;
        m.brake_applied = true;
        m.blinker_on_left = true;
        let braking = draw(&m, 0);
        assert_ne!(patch(&speeding, 385, 57), patch(&braking, 385, 57));
        assert_eq!(patch(&speeding, 441, 57), patch(&braking, 441, 57));
        assert_ne!(patch(&speeding, 35, 55), patch(&braking, 35, 55));
        let off = draw(&m, 500);
        assert_ne!(patch(&braking, 163, 23), patch(&off, 163, 23));
        assert_eq!(patch(&braking, 323, 23), patch(&off, 323, 23));
        m.brake_applied = false;
        m.accelerator_pedal_position = 0.65;
        let throttle = draw(&m, 0);
        assert_ne!(patch(&throttle, 441, 57), patch(&braking, 441, 57));
        assert_eq!(patch(&throttle, 385, 57), patch(&speeding, 385, 57));
    }
}
