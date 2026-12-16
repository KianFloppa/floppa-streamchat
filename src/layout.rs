//! Message layout and painting, Chatterino style: every word, emote and badge
//! is its own element and lines wrap around them.
//!
//! Two stages keep resizing cheap:
//! 1. `measure`: turn a message into pieces with fixed sizes (text shaped once).
//! 2. `place`: position the pieces for a given width (just arithmetic).

use crate::images::{Frames, Images, Status};
use crate::model::{Elem, Highlight, Kind, Message, MessageRef, Platform};
use egui::{pos2, vec2, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Theme {
    pub bg: Color32,
    pub bg_alt: Color32,
    pub text: Color32,
    pub system: Color32,
    pub link: Color32,
    pub mention_bg: Color32,
    pub first_bg: Color32,
    pub redeem_bg: Color32,
    pub notice_bg: Color32,
    pub separator: Color32,
    pub accent: Color32,
}

pub const THEME: Theme = Theme {
    bg: Color32::from_rgb(0x12, 0x12, 0x12),
    bg_alt: Color32::from_rgb(0x19, 0x19, 0x19),
    text: Color32::from_rgb(0xE6, 0xE6, 0xE6),
    system: Color32::from_rgb(0x8C, 0x8C, 0x8C),
    link: Color32::from_rgb(0x66, 0xA3, 0xFF),
    mention_bg: Color32::from_rgb(0x5A, 0x1E, 0x1E),
    first_bg: Color32::from_rgb(0x1C, 0x3B, 0x24),
    redeem_bg: Color32::from_rgb(0x3D, 0x26, 0x5C),
    notice_bg: Color32::from_rgb(0x2A, 0x22, 0x3D),
    separator: Color32::from_rgb(0x2A, 0x2A, 0x2A),
    accent: Color32::from_rgb(0x00, 0xAE, 0xEF),
};

/// Everything from the settings that changes how messages look.
#[derive(Clone, PartialEq)]
pub struct Style {
    pub font_size: f32,
    pub show_timestamps: bool,
    pub ts_24h: bool,
    pub ts_seconds: bool,
    pub show_badges: bool,
    pub show_platform: bool,
    /// Square platform icons instead of the TW / YT / KK / TT text tags (optional).
    pub platform_icons: bool,
    pub bold_names: bool,
    pub readable_colors: bool,
    pub compact_emotes: bool,
    pub animate: bool,
}

impl Style {
    fn font(&self) -> FontId {
        FontId::new(self.font_size, FontFamily::Proportional)
    }
    fn bold(&self) -> FontId {
        if self.bold_names {
            FontId::new(self.font_size, FontFamily::Name("bold".into()))
        } else {
            self.font()
        }
    }
    fn small(&self) -> FontId {
        FontId::new((self.font_size - 2.0).max(9.0), FontFamily::Proportional)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    User,
    Link(String),
    Mention(String),
}

enum PieceKind {
    Text(Arc<Galley>),
    Image { url: Arc<str>, size: Vec2, scale: f32, zero_width: bool, fallback: Arc<Galley>, frames: Option<Arc<Frames>>, size_known: bool },
    BoxLabel { galley: Arc<Galley>, bg: Color32 },
    Badge { url: Arc<str>, size: Vec2, frames: Option<Arc<Frames>> },
}

struct Piece {
    kind: PieceKind,
    space_before: bool,
    break_before: bool,
    action: Option<Action>,
    tooltip: Option<Arc<str>>,
    /// Image not loaded yet (loading starts when the message is on screen).
    pending: bool,
    image_failed: bool,
}

impl Piece {
    fn size(&self) -> Vec2 {
        match &self.kind {
            PieceKind::Text(g) => g.size(),
            PieceKind::Image { size, fallback, .. } => {
                if self.image_failed { fallback.size() } else { *size }
            }
            PieceKind::BoxLabel { galley, .. } => galley.size() + vec2(8.0, 2.0),
            PieceKind::Badge { size, .. } => *size,
        }
    }
}

pub struct Entry {
    pub msg: MessageRef,
    /// Running row number in its split (for alternating backgrounds).
    pub row: usize,
    pieces: Vec<Piece>,
    measured_for: Option<(u64, f32)>, // (style generation, row height)
    placed: Vec<Rect>,
    placed_width: f32,
    pub height: f32,
    pending: bool,
}

impl Entry {
    pub fn new(msg: MessageRef) -> Self {
        Entry { msg, row: 0, pieces: Vec::new(), measured_for: None, placed: Vec::new(), placed_width: -1.0, height: 0.0, pending: false }
    }

    pub fn invalidate(&mut self) {
        self.measured_for = None;
    }

    /// Make sure the entry is measured and placed for this width. Returns true if the height changed.
    pub fn ensure(&mut self, ctx: &egui::Context, style: &Style, style_gen: u64, width: f32, images: &Images, colors: &HashMap<String, Color32>) -> bool {
        let old_h = self.height;
        if self.measured_for.map(|m| m.0) != Some(style_gen) {
            self.measure(ctx, style, images, colors);
            self.measured_for = Some((style_gen, 0.0));
            self.placed_width = -1.0;
        }
        if (self.placed_width - width).abs() > 0.5 {
            self.place(ctx, style, width);
            self.placed_width = width;
        }
        (self.height - old_h).abs() > 0.01
    }

    pub fn has_pending(&self) -> bool {
        self.pending
    }

    /// Load the images of a message that is on screen. Returns true if its height may have
    /// changed (call `ensure` again). Images of messages nobody scrolls to are never downloaded.
    pub fn resolve(&mut self, images: &Images) -> bool {
        if !self.pending {
            return false;
        }
        let mut changed = false;
        let mut still = false;
        for p in &mut self.pieces {
            if !p.pending {
                continue;
            }
            let url = match &p.kind {
                PieceKind::Image { url, .. } | PieceKind::Badge { url, .. } => url.clone(),
                _ => continue,
            };
            match images.get(&url) {
                Status::Ready(f) => {
                    p.pending = false;
                    match &mut p.kind {
                        PieceKind::Image { size, scale, frames, size_known, .. } => {
                            if !*size_known {
                                *size = f.size_px / *scale;
                                *size_known = true;
                                changed = true;
                            }
                            *frames = Some(f);
                        }
                        PieceKind::Badge { frames, .. } => *frames = Some(f),
                        _ => {}
                    }
                }
                Status::Failed => {
                    p.pending = false;
                    if matches!(p.kind, PieceKind::Image { .. }) {
                        p.image_failed = true;
                        changed = true;
                    }
                }
                Status::Loading => still = true,
            }
        }
        self.pending = still;
        if changed {
            self.placed_width = -1.0;
        }
        changed
    }

    fn measure(&mut self, ctx: &egui::Context, style: &Style, images: &Images, colors: &HashMap<String, Color32>) {
        let msg = &self.msg;
        let mut pieces: Vec<Piece> = Vec::new();
        let font = style.font();
        let small = style.small();
        let bg = THEME.bg;
        let fix = |c: Color32| if style.readable_colors { crate::model::readable(c, bg) } else { c };
        let row_h = ctx.fonts_mut(|f| f.row_height(&font));
        let mut pending = false;
        ctx.fonts_mut(|f| {
            let mut text = |s: &str, font: &FontId, color: Color32| f.layout_no_wrap(s.to_string(), font.clone(), color);
            let simple = |kind: PieceKind| Piece {
                kind,
                space_before: true,
                break_before: false,
                action: None,
                tooltip: None,
                pending: false,
                image_failed: false,
            };
            // Reply line
            if let Some((name, body)) = &msg.reply {
                let mut b: String = body.chars().take(90).collect();
                if body.chars().count() > 90 {
                    b.push_str("...");
                }
                let g = text(&format!("Replying to @{name}: {b}"), &small, THEME.system);
                pieces.push(simple(PieceKind::Text(g)));
            }
            // System line (sub notices, Super Chat amount, first message)
            if let Some(sys) = &msg.system_text {
                let color = match msg.highlight {
                    Highlight::Paid(_) => Color32::WHITE,
                    _ => Color32::from_rgb(0xB8, 0xB8, 0xB8),
                };
                let mut first = true;
                let brk = !pieces.is_empty();
                for w in sys.split(' ').filter(|w| !w.is_empty()) {
                    let mut p = simple(PieceKind::Text(text(w, &font, color)));
                    p.break_before = first && brk;
                    first = false;
                    pieces.push(p);
                }
            }
            let has_chat_line = !msg.display_name.is_empty() || msg.kind == Kind::System;
            if !has_chat_line {
                return;
            }
            let line_start = pieces.len();
            if style.show_timestamps {
                let fmt = match (style.ts_24h, style.ts_seconds) {
                    (true, false) => "%H:%M",
                    (true, true) => "%H:%M:%S",
                    (false, false) => "%-I:%M",
                    (false, true) => "%-I:%M:%S",
                };
                let g = text(&msg.time.format(fmt).to_string(), &small, THEME.system);
                pieces.push(simple(PieceKind::Text(g)));
            }
            if style.show_platform && msg.kind != Kind::System {
                let p = msg.source.platform;
                let mut piece = if style.platform_icons {
                    let bs = (row_h * 0.95).round().max(14.0);
                    let url: Arc<str> = Arc::from(p.icon_url());
                    let frames = images.peek(&url);
                    let loading = frames.is_none();
                    let mut b = simple(PieceKind::Badge { url, size: vec2(bs, bs), frames });
                    // still downloading: draw it once it's there (without this, early messages never showed it)
                    if loading {
                        b.pending = true;
                        pending = true;
                    }
                    b
                } else {
                    let g = text(p.tag(), &FontId::new((style.font_size - 4.0).max(8.0), FontFamily::Name("bold".into())), p.tag_text());
                    simple(PieceKind::BoxLabel { galley: g, bg: p.color() })
                };
                piece.tooltip = Some(Arc::from(match p {
                    Platform::Twitch | Platform::Kick => format!("{}: #{}", p.name(), msg.source.name),
                    Platform::YouTube => format!("YouTube: {}", msg.source.name),
                    Platform::TikTok => format!("TikTok: @{}", msg.source.name),
                    Platform::Instagram => format!("Instagram: @{}", msg.source.name),
                }));
                pieces.push(piece);
            }
            if style.show_badges {
                for b in &msg.badges {
                    // a Twitch badge that wasn't loaded yet when the message came in: look it up again
                    let found = match (&b.url, &b.key) {
                        (None, Some(key)) => crate::twitch::lookup_badge(&msg.source.name, key),
                        _ => None,
                    };
                    let b = found.as_ref().unwrap_or(b);
                    if b.url.is_none() && b.label.is_empty() {
                        continue;
                    }
                    let mut piece = match &b.url {
                        Some(url) => {
                            let bs = (row_h * 0.95).round().max(14.0);
                            let frames = images.peek(url);
                            let mut b = simple(PieceKind::Badge { url: url.clone(), size: vec2(bs, bs), frames: frames.clone() });
                            if frames.is_none() {
                                b.pending = true;
                                pending = true;
                            }
                            b
                        }
                        None => simple(PieceKind::BoxLabel {
                            galley: text(&b.label, &FontId::new((style.font_size - 4.0).max(8.0), FontFamily::Name("bold".into())), Color32::WHITE),
                            bg: b.color,
                        }),
                    };
                    piece.tooltip = Some(Arc::from(b.tooltip.as_str()));
                    pieces.push(piece);
                }
            }
            let user_color = fix(msg.color);
            if !msg.display_name.is_empty() {
                let name = if msg.kind == Kind::Action { msg.display_name.clone() } else { format!("{}:", msg.display_name) };
                let mut p = simple(PieceKind::Text(text(&name, &style.bold(), user_color)));
                p.action = Some(Action::User);
                pieces.push(p);
            }
            let body_color = if msg.kind == Kind::System { THEME.system } else { THEME.text };
            let mut glue = false;
            for e in &msg.elems {
                let mut piece = match e {
                    Elem::Glue => {
                        glue = true;
                        continue;
                    }
                    Elem::Text(s) => simple(PieceKind::Text(text(s, &font, body_color))),
                    Elem::Colored(s, c) => simple(PieceKind::Text(text(s, &font, fix(*c)))),
                    Elem::Link { text: t, url } => {
                        let mut p = simple(PieceKind::Text(text(t, &font, THEME.link)));
                        p.action = Some(Action::Link(url.clone()));
                        p.tooltip = Some(Arc::from(url.as_str()));
                        p
                    }
                    Elem::Mention { text: t, login } => {
                        let c = colors.get(login).map(|c| fix(*c)).unwrap_or(body_color);
                        let mut p = simple(PieceKind::Text(text(t, &style.bold(), c)));
                        p.action = Some(Action::Mention(login.clone()));
                        p
                    }
                    Elem::Emote(em) => {
                        let fallback = text(&em.name, &font, body_color);
                        let cached = images.peek(&em.url);
                        let (size, size_known) = if em.provider == "Emoji" {
                            (Vec2::splat((row_h * 1.1).round()), true)
                        } else if let Some(s) = em.size {
                            (s, true)
                        } else if let Some(f) = &cached {
                            (f.size_px / em.scale, true)
                        } else {
                            (vec2(28.0, 28.0), false)
                        };
                        let mut p = simple(PieceKind::Image {
                            url: em.url.clone(),
                            size,
                            scale: em.scale,
                            zero_width: em.zero_width,
                            fallback,
                            frames: cached.clone(),
                            size_known,
                        });
                        if cached.is_none() {
                            p.pending = true;
                            pending = true;
                        }
                        p.tooltip = Some(Arc::from(if em.provider == "Emoji" {
                            em.name.clone()
                        } else {
                            format!("{}\n{} emote", em.name, em.provider)
                        }));
                        p
                    }
                };
                if glue {
                    piece.space_before = false;
                    glue = false;
                }
                // Very long words get split so they can wrap.
                if let PieceKind::Text(g) = &piece.kind {
                    if g.text().chars().count() > 40 {
                        let color = g.job.sections.first().map(|s| s.format.color).unwrap_or(body_color);
                        let chars: Vec<char> = g.text().chars().collect();
                        let first_space = piece.space_before;
                        let action = piece.action.clone();
                        for (i, chunk) in chars.chunks(30).enumerate() {
                            let s: String = chunk.iter().collect();
                            let mut p = simple(PieceKind::Text(text(&s, &font, color)));
                            p.space_before = i == 0 && first_space;
                            p.action = action.clone();
                            pieces.push(p);
                        }
                        continue;
                    }
                }
                pieces.push(piece);
            }
            if line_start > 0 && line_start < pieces.len() {
                pieces[line_start].break_before = true;
            }
        });
        if style.compact_emotes {
            let max_h = (row_h * 1.5).round();
            for p in &mut pieces {
                if let PieceKind::Image { size, .. } = &mut p.kind {
                    if size.y > max_h {
                        *size *= max_h / size.y;
                    }
                }
            }
        }
        self.pieces = pieces;
        self.pending = pending;
    }

    fn place(&mut self, ctx: &egui::Context, style: &Style, width: f32) {
        const PAD_X: f32 = 6.0;
        const PAD_Y: f32 = 3.0;
        let font = style.font();
        let (space_w, row_h) = ctx.fonts_mut(|f| (f.glyph_width(&font, ' '), f.row_height(&font)));
        let max_x = (width - PAD_X).max(PAD_X + 40.0);
        self.placed.clear();
        self.placed.resize(self.pieces.len(), Rect::NOTHING);
        let mut x = PAD_X;
        let mut y = PAD_Y;
        let mut line: Vec<usize> = Vec::new();
        let mut line_h = row_h;
        let mut last_image: Option<usize> = None;
        let finish = |line: &mut Vec<usize>, placed: &mut Vec<Rect>, y: f32, line_h: f32| {
            for &i in line.iter() {
                let r = placed[i];
                placed[i] = Rect::from_min_size(pos2(r.min.x, y + (line_h - r.height()) / 2.0), r.size());
            }
            line.clear();
        };
        for (i, p) in self.pieces.iter().enumerate() {
            let size = p.size();
            if let PieceKind::Image { zero_width: true, .. } = p.kind {
                if !p.image_failed {
                    if let Some(prev) = last_image {
                        // Overlay emote: centered on the previous emote, placed after its line is final.
                        self.placed[i] = Rect::from_center_size(Pos2::ZERO, size);
                        self.placed[i].min.x = f32::NAN;
                        self.placed[i].max.x = prev as f32;
                        continue;
                    }
                }
            }
            let mut sp = if p.space_before && x > PAD_X { space_w } else { 0.0 };
            if (p.break_before && x > PAD_X) || (x + sp + size.x > max_x && x > PAD_X) {
                finish(&mut line, &mut self.placed, y, line_h);
                y += line_h + 1.0;
                line_h = row_h;
                x = PAD_X;
                sp = 0.0;
            }
            self.placed[i] = Rect::from_min_size(pos2(x + sp, 0.0), size);
            x += sp + size.x;
            line_h = line_h.max(size.y);
            line.push(i);
            if matches!(p.kind, PieceKind::Image { .. }) && !p.image_failed {
                last_image = Some(i);
            }
        }
        finish(&mut line, &mut self.placed, y, line_h);
        // Resolve overlay emotes now that every line has its final position.
        for i in 0..self.placed.len() {
            if self.placed[i].min.x.is_nan() {
                let prev = self.placed[i].max.x as usize;
                let size = self.pieces[i].size();
                self.placed[i] = Rect::from_center_size(self.placed[prev].center(), size);
            }
        }
        self.height = y + line_h + PAD_Y;
    }

    pub fn hit(&self, rel: Pos2) -> Option<usize> {
        self.placed.iter().position(|r| r.contains(rel))
    }

    pub fn action(&self, i: usize) -> Option<&Action> {
        self.pieces.get(i)?.action.as_ref()
    }

    pub fn tooltip(&self, i: usize) -> Option<&str> {
        self.pieces.get(i)?.tooltip.as_deref()
    }

    pub fn emote_url(&self, i: usize) -> Option<Arc<str>> {
        match &self.pieces.get(i)?.kind {
            PieceKind::Image { url, .. } => Some(big_emote(url)),
            // Badges show big on hover too, in the largest file the service has (Twitch: 72 px).
            PieceKind::Badge { url, .. } => Some(big_badge(url)),
            _ => None,
        }
    }

    /// Paint at `origin` (top-left). `row` is the index for alternate backgrounds.
    pub fn paint(&self, painter: &Painter, origin: Pos2, width: f32, opts: &PaintOpts, time: f64) {
        let row = self.row;
        let rect = Rect::from_min_size(origin, vec2(width, self.height));
        let msg: &Message = &self.msg;
        let bg = match msg.highlight {
            Highlight::Mention => Some(THEME.mention_bg),
            Highlight::FirstMessage => Some(THEME.first_bg),
            Highlight::Redeemed => Some(THEME.redeem_bg),
            Highlight::Notice => Some(THEME.notice_bg),
            Highlight::Paid(c) => Some(Color32::from_rgb(c.r() / 3, c.g() / 3, c.b() / 3)),
            Highlight::None if opts.alternate && row % 2 == 1 => Some(THEME.bg_alt),
            Highlight::None => None,
        };
        if let Some(bg) = bg {
            painter.rect_filled(rect, 0.0, bg);
        }
        match msg.highlight {
            Highlight::Paid(c) => {
                painter.rect_filled(Rect::from_min_size(origin, vec2(3.0, self.height)), 0.0, c);
            }
            Highlight::Notice | Highlight::Redeemed => {
                painter.rect_filled(Rect::from_min_size(origin, vec2(3.0, self.height)), 0.0, Color32::from_rgb(0x91, 0x46, 0xFF));
            }
            Highlight::Mention => {
                painter.rect_filled(Rect::from_min_size(origin, vec2(3.0, self.height)), 0.0, Color32::from_rgb(0xE0, 0x40, 0x40));
            }
            _ => {}
        }
        if opts.selected {
            painter.rect_filled(rect, 0.0, Color32::from_white_alpha(10));
        }
        for (i, p) in self.pieces.iter().enumerate() {
            let r = self.placed[i].translate(origin.to_vec2());
            if !painter.clip_rect().intersects(r) {
                continue;
            }
            match &p.kind {
                PieceKind::Text(g) => {
                    painter.galley(r.min, g.clone(), THEME.text);
                    if opts.hover_piece == Some(i) && matches!(p.action, Some(Action::Link(_))) {
                        painter.hline(r.x_range(), r.bottom() - 1.0, (1.0, THEME.link));
                    }
                }
                PieceKind::Image { fallback, frames, .. } => {
                    if p.image_failed {
                        painter.galley(r.min, fallback.clone(), THEME.text);
                        continue;
                    }
                    if let Some(f) = frames {
                        paint_image(painter, f, r, opts.animate, time);
                    }
                }
                PieceKind::Badge { frames, .. } => {
                    if let Some(f) = frames {
                        paint_image(painter, f, r, false, time);
                    }
                }
                PieceKind::BoxLabel { galley, bg } => {
                    painter.rect_filled(r, 2.0, *bg);
                    painter.galley(r.center() - galley.size() / 2.0, galley.clone(), Color32::WHITE);
                }
            }
        }
        if msg.is_deleted() {
            painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0x12, 0x12, 0x12, 150));
        }
        if opts.separator {
            painter.hline(rect.x_range(), rect.bottom() - 0.5, (1.0, THEME.separator));
        }
    }
}

pub struct PaintOpts {
    pub alternate: bool,
    pub separator: bool,
    pub animate: bool,
    pub hover_piece: Option<usize>,
    pub selected: bool,
}

fn paint_image(painter: &Painter, frames: &Frames, r: Rect, animate: bool, time: f64) {
    frames.touch();
    let (tex, next) = if animate { frames.frame_at(time) } else { (&frames.frames[0], None) };
    painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    if let Some(d) = next {
        painter.ctx().request_repaint_after(d);
    }
}

/// Twitch badge ".../badges/v1/ID/1" or "/2" -> "/3" (72 px); other badges stay as they are.
pub fn big_badge(url: &Arc<str>) -> Arc<str> {
    if url.contains("static-cdn.jtvnw.net/badges/v1/") && (url.ends_with("/1") || url.ends_with("/2")) {
        Arc::from(format!("{}3", &url[..url.len() - 1]))
    } else {
        url.clone()
    }
}

/// Largest file for the hover preview where the service always has one (Twitch 3.0, 7TV 4x, BTTV 3x).
pub fn big_emote(url: &Arc<str>) -> Arc<str> {
    let u: &str = url;
    let swap = |from: &[&str], to: &str| -> Option<Arc<str>> {
        from.iter().find(|f| u.ends_with(**f)).map(|f| Arc::from(format!("{}{to}", &u[..u.len() - f.len()])))
    };
    if u.contains("static-cdn.jtvnw.net/emoticons/v2/") {
        return swap(&["/1.0", "/2.0"], "/3.0").unwrap_or_else(|| url.clone());
    }
    if u.contains("cdn.7tv.app/emote/") {
        return swap(&["/1x.webp", "/2x.webp"], "/4x.webp").unwrap_or_else(|| url.clone());
    }
    if u.contains("cdn.betterttv.net/emote/") {
        return swap(&["/1x", "/2x"], "/3x").unwrap_or_else(|| url.clone());
    }
    url.clone()
}
