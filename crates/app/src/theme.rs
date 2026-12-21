//! Colors and fonts.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeId {
    #[default]
    Synthwave,
    NeonNoir,
    IceBreaker,
    Renraku,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// Headings and frames.
    pub primary: Color32,
    /// Numbers and anything that can be clicked.
    pub accent: Color32,
    /// Augmented values and warnings.
    pub warm: Color32,
    pub danger: Color32,
    pub sky: [Color32; 2],
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl ThemeId {
    pub const ALL: [ThemeId; 4] =
        [ThemeId::Synthwave, ThemeId::NeonNoir, ThemeId::IceBreaker, ThemeId::Renraku];

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Synthwave => "Synthwave",
            ThemeId::NeonNoir => "Neon noir",
            ThemeId::IceBreaker => "Icebreaker",
            ThemeId::Renraku => "Renraku red",
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            ThemeId::Synthwave => Palette {
                bg: c(0x0D0618),
                panel: c(0x190D2E),
                raised: c(0x2A1749),
                text: c(0xF3E9FF),
                dim: c(0xA58CC9),
                primary: c(0xFF3CAC),
                accent: c(0x2DE2E6),
                warm: c(0xFFB454),
                danger: c(0xFF4365),
                sky: [c(0x1B0838), c(0x7A1B6E)],
            },
            ThemeId::NeonNoir => Palette {
                bg: c(0x07090D),
                panel: c(0x10151D),
                raised: c(0x1C2530),
                text: c(0xE8EEF4),
                dim: c(0x8593A3),
                primary: c(0xFCEE0A),
                accent: c(0x4DE8F4),
                warm: c(0xFF9F43),
                danger: c(0xFF4D4D),
                sky: [c(0x0A1018), c(0x3B3A10)],
            },
            ThemeId::IceBreaker => Palette {
                bg: c(0x030B0C),
                panel: c(0x08181A),
                raised: c(0x10292B),
                text: c(0xDDFBF3),
                dim: c(0x7BA69E),
                primary: c(0x33F0A1),
                accent: c(0x7DF9FF),
                warm: c(0xE4F06A),
                danger: c(0xFF5D73),
                sky: [c(0x03141A), c(0x0B4A48)],
            },
            ThemeId::Renraku => Palette {
                bg: c(0x0C0607),
                panel: c(0x1A0E10),
                raised: c(0x2D171B),
                text: c(0xF8ECEA),
                dim: c(0xB08F8D),
                primary: c(0xFF3B3F),
                accent: c(0xFFC2A1),
                warm: c(0xFFB000),
                danger: c(0xFF7A5C),
                sky: [c(0x190709), c(0x6B1418)],
            },
        }
    }
}

pub fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha)
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let fonts: [(&str, &[u8]); 4] = [
        ("orbitron", include_bytes!("../fonts/Orbitron.ttf")),
        ("rajdhani", include_bytes!("../fonts/Rajdhani-Medium.ttf")),
        ("rajdhani-semibold", include_bytes!("../fonts/Rajdhani-SemiBold.ttf")),
        ("sharetech", include_bytes!("../fonts/ShareTechMono.ttf")),
    ];
    for (name, bytes) in fonts {
        f.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    // egui's own fonts stay behind ours for the symbols ours lack.
    let fallback = f.families[&FontFamily::Proportional].clone();
    let with = |name: &str| {
        let mut l = vec![name.to_string()];
        l.extend(fallback.iter().cloned());
        l
    };
    let families = [
        (FontFamily::Proportional, "rajdhani"),
        (FontFamily::Monospace, "sharetech"),
        (FontFamily::Name("heading".into()), "orbitron"),
        (FontFamily::Name("strong".into()), "rajdhani-semibold"),
    ];
    for (family, name) in families {
        f.families.insert(family, with(name));
    }
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut v = Visuals::dark();
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0_f32, p.primary);
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = fade(p.raised, 0.45);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = fade(p.primary, 0.45);
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    let sharp = CornerRadius::same(2);
    v.window_corner_radius = sharp;
    v.menu_corner_radius = sharp;
    let w = &mut v.widgets;
    for (s, fill, stroke) in [
        (&mut w.noninteractive, p.panel, fade(p.primary, 0.35)),
        (&mut w.inactive, p.raised, fade(p.accent, 0.35)),
        (&mut w.hovered, p.raised, p.accent),
        (&mut w.active, fade(p.primary, 0.6), p.primary),
        (&mut w.open, p.raised, p.primary),
    ] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0_f32, stroke);
        s.fg_stroke = Stroke::new(1.0_f32, p.text);
        s.corner_radius = sharp;
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(14.0)),
            (TextStyle::Body, FontId::proportional(17.0)),
            (TextStyle::Button, strong(17.0)),
            (TextStyle::Heading, heading(19.0)),
            (TextStyle::Monospace, mono(15.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.interaction.tooltip_delay = 0.15;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let l = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
    }

    /// Neon is no excuse for text nobody can read (WCAG AA: 4.5 to 1).
    #[test]
    fn every_theme_is_readable() {
        for t in ThemeId::ALL {
            let p = t.palette();
            for (name, fg) in [
                ("text", p.text),
                ("dim", p.dim),
                ("primary", p.primary),
                ("accent", p.accent),
                ("warm", p.warm),
                ("danger", p.danger),
            ] {
                for bg in [p.bg, p.panel] {
                    let ratio = (luminance(fg) + 0.05) / (luminance(bg) + 0.05);
                    assert!(ratio >= 4.5, "{} {name}: {ratio:.1}", t.label());
                }
            }
        }
    }
}
