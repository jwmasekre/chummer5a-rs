//! The characters in a folder, as cards.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use base64::Engine as _;
use chummer_core::character::{Character, Currency};
use eframe::egui::{self, Align2, ColorImage, Pos2, Rect, RichText, Sense, TextureHandle, Vec2};

use crate::theme::{fade, heading, mono, strong, Palette};
use crate::widgets::{self, nothing};

const PORTRAIT: u32 = 176;

struct Entry {
    path: PathBuf,
    card: Result<Card, String>,
}

struct Card {
    name: String,
    line: String,
    status: String,
    portrait: Option<TextureHandle>,
}

#[derive(Default)]
pub struct Roster {
    entries: Vec<Entry>,
    incoming: Option<Receiver<Entry>>,
    filter: String,
}

pub enum Action {
    New,
    Open(PathBuf),
    Folder(PathBuf),
}

/// The main portrait of a character, cropped to a square.
pub fn portrait(ch: &Character) -> Option<ColorImage> {
    let index = ch.root.int("mainmugshotindex").max(0) as usize;
    let data = ch.items("mugshots", "mugshot").nth(index)?.own_text();
    let compact: String = data.split_whitespace().collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(compact).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8_192);
    limits.max_image_height = Some(8_192);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let side = img.width().min(img.height());
    // Faces are near the top of tall pictures.
    let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 6, side, side);
    let img = img.resize_exact(PORTRAIT, PORTRAIT, image::imageops::FilterType::Triangle).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([PORTRAIT as usize; 2], img.as_raw()))
}

pub fn species(ch: &Character) -> String {
    let (kind, variant) = (ch.root.text("metatype"), ch.root.text("metavariant"));
    if kind.is_empty() {
        "No metatype yet".into()
    } else if variant.is_empty() || variant == "None" {
        kind.to_string()
    } else {
        format!("{kind} ({variant})")
    }
}

/// What the character is awakened, emerged or augmented as.
pub fn calling(ch: &Character) -> &'static str {
    let on = |n: &str| ch.root.flag(n);
    match (on("magician"), on("adept"), on("technomancer")) {
        (true, true, _) => "Mystic adept",
        (true, _, _) => "Magician",
        (_, true, _) => "Adept",
        (_, _, true) => "Technomancer",
        _ if on("depenabled") => "A.I.",
        _ => "Mundane",
    }
}

impl Roster {
    /// Reads a folder on another thread: portraits take a while.
    pub fn scan(&mut self, dir: &Path, ctx: &egui::Context) {
        self.entries.clear();
        let (send, receive) = channel();
        self.incoming = Some(receive);
        let (dir, ctx) = (dir.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            for path in chummer_data::list_characters(&dir) {
                let card = chummer_data::load_character(&path).map_err(|e| e.message).map(|ch| Card {
                    name: ch.display_name().to_string(),
                    line: format!("{} · {}", species(&ch), calling(&ch)),
                    status: if ch.created() {
                        format!("{} karma earned", ch.earned(Currency::Karma).normalize())
                    } else {
                        "In creation".into()
                    },
                    portrait: portrait(&ch)
                        .map(|i| ctx.load_texture(path.to_string_lossy(), i, egui::TextureOptions::LINEAR)),
                });
                if send.send(Entry { path, card }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        folder: Option<&Path>,
        motion: bool,
    ) -> Option<Action> {
        if let Some(r) = &self.incoming {
            loop {
                match r.try_recv() {
                    Ok(e) => self.entries.push(e),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.incoming = None;
                        break;
                    }
                }
            }
        }
        let mut out = None;
        let (banner, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 190.0), Sense::hover());
        let time = if motion { ui.input(|i| i.time) as f32 * 0.35 } else { 0.0 };
        widgets::horizon(ui, p, banner, time);
        widgets::neon_title(ui, p, banner.left_top() + Vec2::new(28.0, 54.0), "SHADOWRUNNERS", 34.0);
        if motion {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("New runner").color(p.accent)).clicked() {
                out = Some(Action::New);
            }
            if ui.button("Choose folder…").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    out = Some(Action::Folder(dir));
                }
            }
            if ui.button("Open file…").clicked() {
                let dialog = rfd::FileDialog::new().add_filter("Chummer character", &["chum5"]);
                if let Some(file) = dialog.pick_file() {
                    out = Some(Action::Open(file));
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.filter).hint_text("Find a runner").desired_width(220.0),
            );
            if let Some(f) = folder {
                ui.label(RichText::new(f.display().to_string()).color(p.dim));
            }
            if self.incoming.is_some() {
                ui.spinner();
            }
        });
        ui.add_space(6.0);
        if self.entries.is_empty() && self.incoming.is_none() {
            nothing(
                ui,
                p,
                match folder {
                    Some(_) => "There are no .chum5 characters in this folder.",
                    None => "Choose the folder where you keep your .chum5 characters.",
                },
            );
        }
        let filter = self.filter.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let size = widgets::tile_size(ui, 330.0, 112.0);
            ui.horizontal_wrapped(|ui| {
                for e in &self.entries {
                    let file = e.path.file_name().unwrap_or_default().to_string_lossy();
                    let text = match &e.card {
                        Ok(c) => format!("{} {} {file}", c.name, c.line),
                        Err(_) => file.to_string(),
                    };
                    if text.to_lowercase().contains(&filter) && entry(ui, p, size, e, &file) {
                        out = Some(Action::Open(e.path.clone()));
                    }
                }
            });
        });
        out
    }
}

fn entry(ui: &mut egui::Ui, p: &Palette, size: Vec2, e: &Entry, file: &str) -> bool {
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    let name = e.card.as_ref().map_or(file, |c| c.name.as_str());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if ui.is_rect_visible(r) {
        let hot = response.hovered() || response.has_focus();
        let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let fill = if hot { p.raised } else { p.panel };
        paint.rect(
            r.shrink(1.0),
            2.0,
            fill,
            egui::Stroke::new(1.0_f32, fade(p.accent, if hot { 1.0 } else { 0.35 })),
            egui::StrokeKind::Inside,
        );
        let pic = Rect::from_min_size(r.min + Vec2::splat(12.0), Vec2::splat(88.0));
        let texture = e.card.as_ref().ok().and_then(|c| c.portrait.as_ref());
        match texture {
            Some(t) => {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                paint.image(t.id(), pic, uv, egui::Color32::WHITE);
            }
            None => {
                paint.rect_filled(pic, 2.0, p.bg);
                let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                paint.text(pic.center(), Align2::CENTER_CENTER, initial, heading(38.0), fade(p.primary, 0.8));
            }
        }
        let x = pic.right() + 14.0;
        let line = |y: f32, text: &str, font, color| {
            paint.text(Pos2::new(x, r.top() + y), Align2::LEFT_CENTER, text, font, color);
        };
        line(28.0, name, strong(21.0), p.text);
        match &e.card {
            Ok(c) => {
                line(54.0, &c.line, strong(15.0), p.accent);
                line(78.0, &c.status, mono(13.5), p.dim);
            }
            Err(m) => line(54.0, m, strong(14.0), p.danger),
        }
    }
    response.on_hover_text(file).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
