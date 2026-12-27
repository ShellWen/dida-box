use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use dida_core::{DisplayState, TimedText};
use gpui::{
    Bounds, ContentMask, FontId, FontWeight, GlyphId, Hsla, Pixels, Point, SharedString, Size,
    Window, canvas, fill, point, prelude::*, px, rgb, size,
};

use crate::palette::Palette;

#[derive(Clone, Copy, Default)]
struct Pose {
    y: f32,
    focus: f32,
    scale: f32,
    blur: f32,
}

#[derive(Default)]
struct Motion {
    from: Pose,
    to: Pose,
    delay: f32,
}

impl Motion {
    fn sample(&self, elapsed: f32) -> Pose {
        if elapsed >= 1. + self.delay {
            return self.to;
        }
        let t = (elapsed - self.delay).max(0.) * 8.;
        // Closed-form critical damping keeps the same trajectory at different device frame rates.
        let remaining = (1. + t) * (-t).exp();
        let fade = (1. - elapsed * 1.6).max(0.).powi(2);
        Pose {
            y: self.to.y + (self.from.y - self.to.y) * remaining,
            focus: self.to.focus + (self.from.focus - self.to.focus) * fade,
            scale: self.to.scale + (self.from.scale - self.to.scale) * remaining,
            blur: self.to.blur + (self.from.blur - self.to.blur) * fade,
        }
    }
}

struct Glyph {
    font: FontId,
    id: GlyphId,
    origin: Point<Pixels>,
    emoji: bool,
}

struct Row {
    center: f32,
    height: f32,
    glyphs: Vec<Glyph>,
    motion: Motion,
}

fn balanced_wraps(line: &gpui::WrappedLine, width: Pixels) -> Vec<(usize, usize)> {
    let mut breaks: Vec<_> = line
        .wrap_boundaries()
        .iter()
        .map(|b| (b.run_ix, b.glyph_ix))
        .collect();
    let glyph_at = |(r, g): (usize, usize)| &line.runs()[r].glyphs[g];
    let x = |key| glyph_at(key).position.x;
    let punctuation = ['，', '。', '、', '！', '？', '；', '：'];
    let is_han = |c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}');
    let mut glyphs = line
        .runs()
        .iter()
        .enumerate()
        .flat_map(|(r, run)| {
            run.glyphs
                .iter()
                .enumerate()
                .map(move |(g, glyph)| ((r, g), glyph))
        })
        .rev()
        .peekable();
    // Balance whole words and Han characters without adding lines.
    let mut right = line.unwrapped_layout.width;
    for i in (0..breaks.len()).rev() {
        let left = if i == 0 { px(0.) } else { x(breaks[i - 1]) };
        let midpoint = (left + right) / 2.;
        while let Some((key, glyph)) = glyphs.next_if(|(_, glyph)| glyph.position.x > left) {
            let at = glyph.position.x;
            let before = &line.text[..glyph.index];
            let after = &line.text[glyph.index..];
            if at < x(breaks[i])
                && right - at <= width
                && ((at - midpoint).abs() < (x(breaks[i]) - midpoint).abs()
                    || line.text[glyph_at(breaks[i]).index..].starts_with(punctuation))
                && !after.starts_with(punctuation)
                && (before.ends_with(' ')
                    || before.ends_with(punctuation)
                    || after.starts_with(is_han))
            {
                breaks[i] = key;
            }
        }
        right = x(breaks[i]);
    }
    breaks
}

impl Row {
    fn shape(text: Arc<str>, width: Pixels, font_size: f32, top: f32, window: &Window) -> Self {
        let line_height = px(font_size * 1.2);
        let mut style = window.text_style();
        style.font_weight = FontWeight::BOLD;
        let run = style.to_run(text.len());
        let lines = window
            .text_system()
            .shape_text(
                SharedString::from(text),
                px(font_size),
                &[run],
                Some(width),
                None,
            )
            .expect("shaping lyrics");
        let mut glyphs = Vec::new();
        let mut y = px(0.);
        // Scale the shaped positions, not the wrap width: focus must never move a word to another line.
        for line in lines {
            let mut breaks = balanced_wraps(&line, width).into_iter().peekable();
            let mut left = px(0.);
            let baseline = (line_height + line.ascent() - line.descent()) / 2.;
            for (r, run) in line.runs().iter().enumerate() {
                for (g, glyph) in run.glyphs.iter().enumerate() {
                    if breaks.next_if_eq(&(r, g)).is_some() {
                        left = glyph.position.x;
                        y += line_height;
                    }
                    glyphs.push(Glyph {
                        font: run.font_id,
                        id: glyph.id,
                        origin: glyph.position + point(-left, y + baseline),
                        emoji: glyph.is_emoji,
                    });
                }
            }
            y += line_height;
        }
        let height = f32::from(y);
        Self {
            center: top + height / 2.,
            height,
            glyphs,
            motion: Motion::default(),
        }
    }

    fn paint(
        &self,
        pose: Pose,
        bounds: Bounds<Pixels>,
        font_size: f32,
        ink: Hsla,
        window: &mut Window,
    ) {
        let scale = pose.scale;
        let top = bounds.top() + px(pose.y - self.height * scale / 2.);
        // Bound the number of font sizes retained in the glyph atlas during a transition.
        let em = px((font_size * scale * 4.).round() / 4.);
        let radius = px(pose.blur);
        let soft = ink.opacity((1. - pose.focus) * 0.075);
        let halo = ink.opacity((1. - pose.focus) * 0.035);
        let core = ink.opacity(0.12 + 0.88 * pose.focus);
        for glyph in &self.glyphs {
            let origin = point(bounds.left(), top) + glyph.origin * scale;
            if origin.y < bounds.top() - em || origin.y > bounds.bottom() + em * 2. {
                continue;
            }
            if glyph.emoji {
                window
                    .paint_emoji(origin, glyph.font, glyph.id, em)
                    .expect("painting lyric emoji");
                continue;
            }
            let mut draw = |at, color| {
                window
                    .paint_glyph(at, glyph.font, glyph.id, em, color)
                    .expect("painting lyrics");
            };
            draw(origin, core);
            if pose.blur > 0.1 {
                for (x, y) in [
                    (0.8, 0.),
                    (0.56, 0.56),
                    (0., 0.8),
                    (-0.56, 0.56),
                    (-0.8, 0.),
                    (-0.56, -0.56),
                    (0., -0.8),
                    (0.56, -0.56),
                ] {
                    draw(origin + point(radius * x, radius * y), soft);
                    draw(
                        origin + point(radius * (2. * x - y), radius * (2. * y + x)),
                        halo,
                    );
                }
            }
        }
    }
}

struct Layout {
    source: Arc<[TimedText]>,
    size: Size<Pixels>,
    font_size: f32,
    rows: Vec<Row>,
    current: Option<usize>,
    started: Instant,
    duration: f32,
}

impl Layout {
    fn new(source: Arc<[TimedText]>, size: Size<Pixels>, now: Instant, window: &Window) -> Self {
        let font_size = (f32::from(size.width) * 0.17).clamp(40., 52.);
        let mut top = 0.;
        let rows = source
            .iter()
            .map(|line| {
                let row = Row::shape(line.text.clone(), size.width, font_size, top, window);
                top += row.height + font_size * 0.8;
                row
            })
            .collect();
        Self {
            source,
            size,
            font_size,
            rows,
            current: None,
            started: now,
            duration: 0.,
        }
    }

    fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started).as_secs_f32() / self.duration
    }

    fn focus(&mut self, current: Option<usize>, now: Instant) {
        let initial = self.duration == 0.;
        if !initial && self.current == current {
            return;
        }
        let i = current.unwrap_or(0);
        let row = &self.rows[i];
        let height = f32::from(self.size.height);
        let anchor = (height * 0.35)
            .max(row.height / 2. + height * 0.1)
            .min(height / 2.);
        let offset = if current.is_none() && self.source[0].start.as_secs() >= 2 {
            anchor + self.font_size * 1.4
        } else {
            anchor - row.center
        };
        let elapsed = if initial { 0. } else { self.elapsed(now) };
        let forward = self.current.is_some_and(|prev| prev + 1 == i);
        let snap = initial || (self.rows[i].motion.sample(elapsed).y - anchor).abs() > height;
        let first = self
            .rows
            .partition_point(|row| offset + row.center + row.height / 2. < 0.);
        for (j, row) in self.rows.iter_mut().enumerate() {
            let active = Some(j) == current;
            let distance = j.abs_diff(i) + usize::from(j < i);
            let to = Pose {
                y: offset + row.center,
                focus: if active { 1. } else { 0. },
                scale: if active { 1. } else { 0.97 },
                blur: if active {
                    0.
                } else {
                    (0.8 * (1. + distance as f32)).min(3.)
                },
            };
            row.motion = Motion {
                from: if snap { to } else { row.motion.sample(elapsed) },
                to,
                delay: if forward {
                    j.saturating_sub(first).min(5) as f32 * 0.08
                } else {
                    0.
                },
            };
        }
        self.duration = self.source.get(i + 1).map_or(0.6, |next| {
            next.start
                .saturating_sub(self.source[i].start)
                .as_secs_f32()
                .clamp(0.2, 0.6)
        });
        self.started = now;
        self.current = current;
    }

    fn paint_interlude(
        &self,
        position: Duration,
        elapsed: f32,
        origin: Point<Pixels>,
        ink: Hsla,
        window: &mut Window,
    ) {
        let (start, y, next) = match self.current {
            Some(i) if self.source[i].text.trim().is_empty() => (
                self.source[i].start,
                self.rows[i].motion.sample(elapsed).y,
                i + 1,
            ),
            None => (Duration::ZERO, f32::from(self.size.height) * 0.35, 0),
            _ => return,
        };
        let Some(line) = self.source.get(next) else {
            return;
        };
        if line.start.saturating_sub(start).as_secs() < 2 {
            return;
        }
        let t = position.saturating_sub(start).as_secs_f32();
        let left = line.start.saturating_sub(position).as_secs_f32();
        let opacity = (t.min(left) * 3.).min(1.);
        for i in 0..3 {
            let pulse = (t * 3. - i as f32 * 0.9).sin() * 0.5 + 0.5;
            let d = px(self.font_size * (0.22 + pulse * 0.08));
            let center = origin + point(px(self.font_size * (0.16 + i as f32 * 0.5)), px(y));
            let dot = Bounds::new(center - point(d, d) * 0.5, size(d, d));
            window.paint_quad(
                fill(dot, ink.opacity(opacity * (0.35 + pulse * 0.6))).corner_radii(d / 2.),
            );
        }
    }
}

pub(super) fn view(state: &DisplayState, now: Instant, colors: &Palette) -> impl IntoElement {
    let lines = state.content.timeline.clone();
    let index = state.timeline_index_at(now);
    let position = state.position_at(now);
    let foreground = Hsla::from(rgb(colors.foreground));
    let idle = colors.idle_lyric_opacity;
    canvas(
        move |bounds, window, cx| {
            let layout = window.use_keyed_state("lyric-layout", cx, |window, _| {
                Layout::new(lines.clone(), bounds.size, now, window)
            });
            layout.update(cx, |layout, _| {
                if !Arc::ptr_eq(&layout.source, &lines) || layout.size != bounds.size {
                    *layout = Layout::new(lines, bounds.size, now, window);
                }
                layout.focus(index, now);
            });
            layout
        },
        move |bounds, layout, window, cx| {
            let layout = layout.read(cx);
            let elapsed = layout.elapsed(now);
            let height = f32::from(bounds.size.height);
            let first = layout
                .rows
                .partition_point(|row| row.motion.sample(elapsed).y + row.height / 2. < 0.);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_layer(bounds, |window| {
                    for row in &layout.rows[first..] {
                        let pose = row.motion.sample(elapsed);
                        if pose.y - row.height / 2. > height {
                            break;
                        }
                        let ink = foreground.opacity(idle + (0.9 - idle) * pose.focus);
                        row.paint(pose, bounds, layout.font_size, ink, window);
                    }
                    layout.paint_interlude(position, elapsed, bounds.origin, foreground, window);
                });
            });
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_scroll_keeps_continuity_when_seeking_during_a_transition() {
        let now = Instant::now();
        let mut layout = Layout {
            source: (0..3)
                .map(|i| TimedText {
                    start: Duration::from_secs(4 * (i + 1)),
                    text: "Home".into(),
                })
                .collect(),
            size: size(px(280.), px(900.)),
            font_size: 32.,
            rows: [20., 120., 220.]
                .map(|center| Row {
                    center,
                    height: 40.,
                    glyphs: Vec::new(),
                    motion: Motion::default(),
                })
                .into(),
            current: None,
            started: now,
            duration: 0.,
        };
        let sample = |layout: &Layout, i: usize, t| layout.rows[i].motion.sample(layout.elapsed(t));
        layout.focus(Some(0), now);
        let anchor = sample(&layout, 0, now).y;
        layout.focus(Some(1), now);
        let midway = now + Duration::from_millis(150);
        let previous = sample(&layout, 0, midway);
        let current = sample(&layout, 1, midway);
        let following = sample(&layout, 2, midway);
        assert!(previous.y < anchor && current.y > anchor);
        assert!(current.y - previous.y > 100. && following.y - current.y > 100.);
        assert!(previous.focus > 0. && current.focus > 0.);
        layout.focus(Some(0), midway);
        for (i, before) in [previous, current, following].iter().enumerate() {
            let after = sample(&layout, i, midway);
            assert!((before.y - after.y).abs() < 0.001);
            assert!((before.focus - after.focus).abs() < 0.001);
            assert!((before.scale - after.scale).abs() < 0.001);
            assert!((before.blur - after.blur).abs() < 0.001);
        }
        let settled = sample(&layout, 0, now + Duration::from_secs(1));
        assert_eq!(settled.y, anchor);
        assert_eq!(settled.focus, 1.);
        layout.focus(None, now + Duration::from_secs(1));
        let intro = sample(&layout, 0, now + Duration::from_secs(2));
        assert!(intro.y > anchor);
        assert_eq!(intro.focus, 0.);
    }
}
