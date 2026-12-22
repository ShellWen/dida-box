pub struct Palette {
    pub background: u32,
    pub foreground: u32,
    pub secondary: u32,
    pub artist: u32,
    pub accent: u32,
    pub track: u32,
    pub sleeve: u32,
    pub label: u32,
    pub idle_lyric_opacity: f32,
}

impl Palette {
    pub fn new(accent: u32, light_mode: bool) -> Self {
        let tint = |base: u32| {
            [16, 8, 0].into_iter().fold(0, |color, shift| {
                let channel = (((accent >> shift) & 0xff) * 8 + base * 92) / 100;
                color | (channel << shift)
            })
        };
        if light_mode {
            let [_, r, g, b] = accent.to_be_bytes().map(f32::from);
            let peak = r.max(g).max(b);
            let brightness = (0.2126 * r * r + 0.7152 * g * g + 0.0722 * b * b).sqrt();
            // Use white ink when lifting the hue to support dark ink would clip a channel.
            let gain = (166. / brightness.max(1.)).clamp(1., 255. / peak.max(1.));
            let (scale, foreground, secondary) = if brightness * gain >= 150. {
                (gain, 0x101114_u32, tint(30))
            } else {
                (96. / brightness.max(96.), 0xffffff, tint(252))
            };
            let background = accent.to_be_bytes().map(|c| (c as f32 * scale) as u8);
            let ink = foreground.to_be_bytes();
            let track = u32::from_be_bytes(std::array::from_fn(|i| {
                ((u16::from(background[i]) * 3 + u16::from(ink[i])) / 4) as u8
            }));
            Self {
                background: u32::from_be_bytes(background),
                foreground,
                secondary,
                artist: secondary,
                accent: foreground,
                track,
                sleeve: track,
                label: accent,
                idle_lyric_opacity: 0.62,
            }
        } else {
            Self {
                background: tint(16),
                foreground: 0xffffff,
                secondary: 0xc7c9d1,
                artist: 0xbabac0,
                accent,
                track: 0x34363e,
                sleeve: 0x1c1d22,
                label: 0x343640,
                idle_lyric_opacity: 0.22,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Palette;

    #[test]
    fn light_background_preserves_saturated_teal_and_deep_berry() {
        let teal = Palette::new(0x328da0, true);
        let [_, r, g, b] = teal.background.to_be_bytes();
        assert!(b > g && g > r && b - r > 120);
        assert!(b >= 200);
        let berry = Palette::new(0xa02c5e, true);
        let [_, r, g, b] = berry.background.to_be_bytes();
        assert!(r > b && b > g && g < 80);
    }

    #[test]
    fn light_text_and_progress_have_readable_contrast() {
        fn luminance(color: u32) -> f32 {
            let [_, r, g, b] = color.to_be_bytes().map(|channel| {
                let c = channel as f32 / 255.;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        for accent in [
            0xffffff, 0xffff00, 0x00ff00, 0xff0000, 0x0000ff, 0x000000, 0xa02c5e, 0x8bce00,
            0x2386a0, 0x909098, 0xff00ff, 0x00ffff,
        ] {
            let colors = Palette::new(accent, true);
            let fill = luminance(colors.accent) + 0.05;
            let background = luminance(colors.background) + 0.05;
            let ink = luminance(colors.foreground) + 0.05;
            let artist = luminance(colors.artist) + 0.05;
            let track = luminance(colors.track) + 0.05;
            assert!(background.max(ink) / background.min(ink) >= 4.5);
            assert!(background.max(artist) / background.min(artist) >= 4.5);
            assert!(track.max(fill) / track.min(fill) >= 3.);
            assert!(background.max(fill) / background.min(fill) >= 4.5);
        }
    }
}
