mod lyrics;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use dida_core::DisplayState;
use gpui::{
    Div, FontWeight, ObjectFit, RenderImage, SharedString, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, relative, rgb, rgba,
};

use crate::palette::Palette;

pub fn text_line(text: Arc<str>, font_size: f32, color: u32) -> Div {
    div()
        .w_full()
        .text_size(px(font_size))
        .line_height(px(font_size * 1.3))
        .text_color(rgb(color))
        .child(SharedString::from(text))
}

pub fn metadata(title: Arc<str>, subtitle: Arc<str>, colors: &Palette, compact: bool) -> Div {
    let title_size = if compact { 28. } else { 32. };
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .flex_shrink_0()
        .child(
            text_line(title, title_size, colors.foreground)
                .line_height(px(title_size * 1.2))
                .font_weight(FontWeight::BLACK)
                .line_clamp(2),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .size(px(6.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(colors.accent)),
                )
                .child(
                    text_line(subtitle, if compact { 22. } else { 26. }, colors.artist)
                        .min_w_0()
                        .font_weight(FontWeight::BOLD)
                        .line_clamp(1),
                ),
        )
}

pub fn timeline(state: &DisplayState, now: Instant, colors: &Palette) -> Div {
    if state.content.timeline.is_empty() {
        return div().flex_1().min_h_0().pt_8().overflow_hidden().child(
            text_line(state.content.body.clone(), 34., colors.secondary)
                .font_weight(FontWeight::BOLD),
        );
    }
    let background = colors.background;
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .relative()
        .overflow_hidden()
        .child(lyrics::view(state, now, colors))
        .children([0., 180.].into_iter().map(|angle| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(relative(0.1))
                .when(angle == 180., |this| this.top_0())
                .when(angle == 0., |this| this.bottom_0())
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(rgb(background), 0.),
                    linear_color_stop(rgba((background << 8) & 0xffffff00), 1.),
                ))
        }))
}

#[derive(Default)]
struct Artwork {
    source: Option<Arc<[u8]>>,
    image: Option<Arc<RenderImage>>,
}

pub fn album_art(data: Option<Arc<[u8]>>, edge: f32, colors: &Palette) -> Div {
    div()
        .w(px(edge))
        .h(px(edge))
        .flex_shrink_0()
        .relative()
        .rounded(px(6.))
        .bg(rgb(colors.sleeve))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(edge * 0.62))
                        .rounded_full()
                        .bg(rgb(0x101114))
                        .border_1()
                        .border_color(rgb(0x3b3d45))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(edge * 0.2))
                                .rounded_full()
                                .bg(rgb(colors.label))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div().size(px(edge * 0.04)).rounded_full().bg(rgb(0x101114)),
                                ),
                        ),
                ),
        )
        .child(
            img(move |window: &mut gpui::Window, cx: &mut gpui::App| {
                let cache = window.use_keyed_state("album-art", cx, |_, _| Artwork::default());
                cache.update(cx, |cache, _| {
                    let unchanged = match (&cache.source, &data) {
                        (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                        (None, None) => true,
                        _ => false,
                    };
                    if !unchanged {
                        if let Some(old) = cache.image.take() {
                            let _ = window.drop_image(old);
                        }
                        cache.source = data.clone();
                        cache.image = data.as_ref().and_then(|bytes| {
                            let mut pixels = image::load_from_memory(bytes).ok()?.into_rgba8();
                            for pixel in pixels.chunks_exact_mut(4) {
                                pixel.swap(0, 2);
                            }
                            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
                        });
                    }
                    cache.image.clone().map(Ok)
                })
            })
            .absolute()
            .size_full()
            .object_fit(ObjectFit::Contain),
        )
}

pub fn progress(position: Duration, duration: Duration, colors: &Palette) -> Div {
    let fraction = if duration.is_zero() {
        0.
    } else {
        (position.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32
    };
    let position = position.as_secs();
    let duration = duration.as_secs();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .h(px(4.))
                .w_full()
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(colors.track))
                .child(div().h_full().w(relative(fraction)).bg(rgb(colors.accent))),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(colors.secondary))
                .child(format!("{}:{:02}", position / 60, position % 60))
                .child(format!("{}:{:02}", duration / 60, duration % 60)),
        )
}
