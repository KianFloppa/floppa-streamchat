//! One chat column ("split"): header, messages with bottom-anchored scrolling, input box.

use crate::images::Images;
use crate::layout::{Action, Entry, PaintOpts, Style, THEME};
use crate::model::{Event, Fix, Kind, MessageRef, Platform, Source};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, UiBuilder};
use std::collections::{HashMap, HashSet, VecDeque};

pub struct Completion {
    before: String,
    candidates: Vec<String>,
    idx: usize,
    result: String,
}

/// Where a split's message box sends (splits with chats on several platforms you're logged in to).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum SendTo {
    /// Twitch first, then Kick, then YouTube
    #[default]
    Auto,
    One(Platform),
    All,
}

pub struct Split {
    pub id: u64,
    pub weight: f32,
    pub sources: Vec<Source>,
    pub entries: VecDeque<Entry>,
    row_counter: usize,
    new_count: usize,
    /// Touch screens: speed of a flick (points per second) that keeps scrolling after the finger lifts.
    fling: f32,
    /// Distance from the bottom in points. 0 = following new messages.
    pub offset: f32,
    pub input: String,
    pub reply_to: Option<(String, String)>,
    /// Splits with chats on more than one platform you're logged in to: where the message box sends
    /// (the "Send to" chooser in front of it)
    pub send_to: SendTo,
    pub search: Option<String>,
    pub focus_search: bool,
    pub focus_input: bool,
    history: Vec<String>,
    history_pos: Option<usize>,
    completion: Option<Completion>,
    chatters: VecDeque<String>,
    context_msg: Option<MessageRef>,
    selected_uid: Option<u64>,
    /// "looks offline" notes the user hid (until the app restarts)
    hidden_notes: HashSet<Source>,
}

pub enum SplitAction {
    Close,
    AddSplit,
    Edit,
    Focus,
    UserCard(MessageRef),
    UserCardByName(String),
    MoveLeft,
    MoveRight,
    /// Put this split's chats into the split next to it (left or right) and close this one.
    MergeLeft,
    MergeRight,
    /// All splits of this tab become one merged split.
    MergeAll,
    Send { platform: Platform, channel: String, text: String, reply_to: Option<String> },
    Delete(MessageRef),
    EmotePicker,
    ReloadEmotes,
    Toast(String),
    /// Open the activity feed window.
    Activity,
    /// Open the channel points window of your own channel.
    Rewards(String),
    /// A moderator / streamer action in a Twitch channel.
    Mod { channel: String, cmd: crate::twitch::api::ModCmd },
    /// The button of a "not connected" note above the chat.
    Fix(Source, Fix),
}

pub struct Shared<'a> {
    pub images: &'a Images,
    pub style: &'a Style,
    pub style_gen: u64,
    pub colors: &'a HashMap<String, Color32>,
    pub statuses: &'a HashMap<Source, (String, bool)>,
    pub live: &'a HashMap<String, (String, u64, String)>,
    /// Viewers of every live source (Twitch, YouTube, Kick, TikTok).
    pub viewers: &'a HashMap<Source, u64>,
    pub total_viewers: bool,
    pub emote_names: &'a dyn Fn(&str) -> Vec<String>,
    pub alternate: bool,
    pub separator: bool,
    pub pause_on_hover: bool,
    pub logged_in: bool,
    /// logged in with Kick (kick_login.rs): Kick chats get a message box
    pub kick_logged_in: bool,
    /// timeouts, bans and deleting are allowed on Kick
    pub kick_mod: bool,
    /// logged in with YouTube: YouTube chats get a message box
    pub yt_logged_in: bool,
    pub mod_in: &'a dyn Fn(&str) -> bool,
    /// The logged-in Twitch login ("" when logged out): your own channel looks different.
    pub my_login: &'a str,
    pub focused: bool,
    /// chats that are not connected and need the user
    pub attention: &'a HashMap<Source, (String, Fix)>,
    /// channel point redemptions already completed (true) or refunded (false), by redemption id
    pub resolved: &'a std::sync::RwLock<HashMap<String, bool>>,
    /// splits next to this one (the merge menu only offers what is possible)
    pub has_left: bool,
    pub has_right: bool,
}

/// The note above the chat: a chat that is not connected (or looks offline while the others are live) and its buttons.
struct Note {
    source: Source,
    text: String,
    /// (label, what it does); a None action hides a "looks offline" note
    buttons: Vec<(String, Option<SplitAction>)>,
}

impl Split {
    pub fn new(id: u64, sources: Vec<Source>) -> Self {
        Split {
            id,
            weight: 1.0,
            sources,
            entries: VecDeque::new(),
            row_counter: 0,
            new_count: 0,
            offset: 0.0,
            fling: 0.0,
            input: String::new(),
            reply_to: None,
            send_to: SendTo::Auto,
            search: None,
            focus_search: false,
            focus_input: false,
            history: Vec::new(),
            history_pos: None,
            completion: None,
            chatters: VecDeque::new(),
            context_msg: None,
            selected_uid: None,
            hidden_notes: HashSet::new(),
        }
    }

    pub fn title(&self) -> String {
        if self.sources.is_empty() {
            return "Empty".into();
        }
        // one name per person: "kianfloppa" for Twitch, YouTube @KianFloppa and TikTok kianfloppa
        let mut names: Vec<String> = Vec::new();
        for s in &self.sources {
            let n = s.label().trim_start_matches('@').to_string();
            if !names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                names.push(n);
            }
        }
        names.join(" + ")
    }

    pub fn has(&self, s: &Source) -> bool {
        self.sources.contains(s)
    }

    pub fn twitch_channel(&self) -> Option<&str> {
        self.sources.iter().find(|s| s.platform == Platform::Twitch).map(|s| s.name.as_str())
    }

    pub fn kick_channel(&self) -> Option<&str> {
        self.sources.iter().find(|s| s.platform == Platform::Kick).map(|s| s.name.as_str())
    }

    pub fn youtube_channel(&self) -> Option<&str> {
        self.sources.iter().find(|s| s.platform == Platform::YouTube).map(|s| s.name.as_str())
    }

    /// The chats of this split you can send to (logged in on that platform): Twitch, Kick, YouTube.
    fn send_targets(&self, sh: &Shared) -> Vec<(Platform, String)> {
        let mut v = Vec::new();
        if let Some(t) = self.twitch_channel().filter(|_| sh.logged_in) {
            v.push((Platform::Twitch, t.to_string()));
        }
        if let Some(k) = self.kick_channel().filter(|_| sh.kick_logged_in) {
            v.push((Platform::Kick, k.to_string()));
        }
        if let Some(y) = self.youtube_channel().filter(|_| sh.yt_logged_in) {
            v.push((Platform::YouTube, y.to_string()));
        }
        v
    }

    /// Where the message box sends to (the first one when "All chats" is picked). A Twitch chat while logged out
    /// still gets the box, with the hint to log in.
    fn send_target(&self, sh: &Shared) -> Option<(Platform, String)> {
        let t = self.send_targets(sh);
        let picked = match self.send_to {
            SendTo::One(p) => t.iter().find(|(q, _)| *q == p).or(t.first()),
            _ => t.first(),
        };
        picked.cloned().or_else(|| self.twitch_channel().map(|c| (Platform::Twitch, c.to_string())))
    }

    /// Every chat the next message goes to.
    fn send_all_targets(&self, sh: &Shared) -> Vec<(Platform, String)> {
        let t = self.send_targets(sh);
        if self.send_to == SendTo::All && t.len() > 1 {
            t
        } else {
            self.send_target(sh).into_iter().collect()
        }
    }

    pub fn push(&mut self, msg: MessageRef, limit: usize) {
        if !msg.display_name.is_empty() {
            let name = msg.display_name.split(" (").next().unwrap_or("").to_string();
            if let Some(p) = self.chatters.iter().position(|c| *c == name) {
                self.chatters.remove(p);
            }
            self.chatters.push_front(name);
            self.chatters.truncate(1000);
        }
        let mut e = Entry::new(msg);
        e.row = self.row_counter;
        self.row_counter += 1;
        self.entries.push_back(e);
        self.new_count += 1;
        while self.entries.len() > limit.max(50) {
            self.entries.pop_front();
            self.new_count = self.new_count.min(self.entries.len());
        }
    }

    /// Merge older messages (history, or messages other splits already have) in time order.
    pub fn merge(&mut self, msgs: &[MessageRef], limit: usize) {
        let mut all: Vec<MessageRef> = self.entries.iter().map(|e| e.msg.clone()).collect();
        let have: std::collections::HashSet<(String, String)> =
            all.iter().filter(|m| !m.server_id.is_empty()).map(|m| (m.source.name.clone(), m.server_id.clone())).collect();
        let uids: std::collections::HashSet<u64> = all.iter().map(|m| m.uid).collect();
        for m in msgs {
            if uids.contains(&m.uid) || (!m.server_id.is_empty() && have.contains(&(m.source.name.clone(), m.server_id.clone()))) {
                continue;
            }
            all.push(m.clone());
        }
        all.sort_by_key(|m| m.time);
        let start = all.len().saturating_sub(limit.max(50));
        self.entries.clear();
        self.row_counter = 0;
        for m in all.into_iter().skip(start) {
            let mut e = Entry::new(m);
            e.row = self.row_counter;
            self.row_counter += 1;
            self.entries.push_back(e);
        }
        self.new_count = 0;
        self.offset = 0.0;
    }

    pub fn invalidate(&mut self) {
        for e in &mut self.entries {
            e.invalidate();
        }
    }

    fn matches(&self, e: &Entry, q: &str) -> bool {
        e.msg.text.to_lowercase().contains(q) || e.msg.display_name.to_lowercase().contains(q)
    }

    pub fn show(&mut self, ui: &mut Ui, rect: Rect, sh: &Shared) -> Vec<SplitAction> {
        let mut actions = Vec::new();
        let header_h = 28.0;
        let can_send = self.send_target(sh).is_some();
        let input_h = if can_send { 34.0 } else { 0.0 };
        let search_h = if self.search.is_some() { 30.0 } else { 0.0 };
        let reply_h = if self.reply_to.is_some() && can_send { 22.0 } else { 0.0 };
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), header_h));
        let note = self.note(sh);
        let note_text = note.as_ref().map(|n| {
            ui.ctx().fonts_mut(|f| f.layout(n.text.clone(), FontId::proportional(12.5), Color32::from_rgb(0xF2, 0xE6, 0xCC), (rect.width() - 22.0).max(80.0)))
        });
        let note_h = note_text.as_ref().map(|g| (g.size().y + 46.0).min(rect.height() * 0.5)).unwrap_or(0.0);
        let note_rect = Rect::from_min_size(pos2(rect.left(), header.bottom()), vec2(rect.width(), note_h));
        let search_rect = Rect::from_min_size(pos2(rect.left(), note_rect.bottom()), vec2(rect.width(), search_h));
        let chat = Rect::from_min_max(pos2(rect.left(), search_rect.bottom()), pos2(rect.right(), rect.bottom() - input_h - reply_h));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, THEME.bg);

        self.header(ui, header, sh, &mut actions);
        if let (Some(n), Some(g)) = (note, note_text) {
            let p = ui.painter_at(note_rect);
            p.rect_filled(note_rect, 0.0, Color32::from_rgb(0x3A, 0x2C, 0x12));
            p.rect_filled(Rect::from_min_size(note_rect.min, vec2(3.0, note_rect.height())), 0.0, Color32::from_rgb(0xF0, 0xA0, 0x20));
            p.galley(pos2(note_rect.left() + 12.0, note_rect.top() + 6.0), g.clone(), Color32::WHITE);
            let row = Rect::from_min_max(pos2(note_rect.left() + 10.0, note_rect.top() + 10.0 + g.size().y), pos2(note_rect.right() - 6.0, note_rect.bottom() - 4.0));
            ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
                ui.horizontal(|ui| {
                    for (k, (label, act)) in n.buttons.into_iter().enumerate() {
                        let b = if k == 0 { egui::Button::new(egui::RichText::new(label).color(Color32::BLACK)).fill(Color32::from_rgb(0xF0, 0xA0, 0x20)) } else { egui::Button::new(label) };
                        if ui.add(b).clicked() {
                            match act {
                                Some(a) => actions.push(a),
                                None => {
                                    self.hidden_notes.insert(n.source.clone());
                                }
                            }
                        }
                    }
                });
            });
        }

        if let Some(q) = &mut self.search {
            let mut close = false;
            ui.scope_builder(UiBuilder::new().max_rect(search_rect.shrink2(vec2(6.0, 3.0))), |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(q)
                            .hint_text("Search messages")
                            .desired_width(ui.available_width() - 60.0),
                    );
                    if self.focus_search {
                        r.request_focus();
                        self.focus_search = false;
                    }
                    if ui.button("Close").clicked() || (r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape))) {
                        close = true;
                    }
                });
            });
            if close {
                self.search = None;
            }
        }

        // ------------------------------------------------ messages
        let width = chat.width() - 8.0; // room for the scrollbar
        let ctx = ui.ctx().clone();
        let style = sh.style;
        let query = self.search.as_ref().map(|q| q.to_lowercase()).filter(|q| !q.is_empty());
        let mut total = 0.0;
        let mut new_h = 0.0;
        let n = self.entries.len();
        for (i, e) in self.entries.iter_mut().enumerate() {
            e.ensure(&ctx, style, sh.style_gen, width, sh.images, sh.colors);
            if i >= n - self.new_count.min(n) {
                new_h += e.height;
            }
        }
        // Search builds a list of matching rows; without a search every row counts (no allocation).
        let filtered: Option<Vec<usize>> = query.as_ref().map(|q| (0..n).filter(|&i| self.matches(&self.entries[i], q)).collect());
        let count = filtered.as_ref().map(|v| v.len()).unwrap_or(n);
        let row = |k: usize| filtered.as_ref().map(|v| v[k]).unwrap_or(k);
        for k in 0..count {
            total += self.entries[row(k)].height;
        }
        let resp = ui.interact(chat, egui::Id::unique(("chat", self.id)), Sense::click_and_drag());
        let hovering = resp.hovered() || resp.context_menu_opened();
        let paused_hover = sh.pause_on_hover && hovering && self.offset == 0.0 && n > 0;
        if (self.offset > 0.0 || paused_hover) && query.is_none() {
            // Keep the view still while new messages arrive.
            self.offset += new_h;
        }
        self.new_count = 0;
        if hovering {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            self.offset += dy;
        }
        // Finger scrolling (phones, touch screens): drag moves the chat, a flick keeps it gliding.
        let touch = ui.input(|i| i.any_touches());
        if touch && resp.dragged() {
            let d = resp.drag_delta().y;
            self.offset += d;
            let dt = ui.input(|i| i.stable_dt).max(0.001);
            self.fling = self.fling * 0.5 + (d / dt) * 0.5;
        } else if self.fling.abs() > 20.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            self.offset += self.fling * dt;
            self.fling *= (1.0 - 4.0 * dt).max(0.0);
            ui.ctx().request_repaint();
        } else {
            self.fling = 0.0;
        }
        if touch && resp.drag_started() {
            self.fling = 0.0;
        }
        let max_off = (total - chat.height()).max(0.0);
        self.offset = self.offset.clamp(0.0, max_off);

        let painter = ui.painter_at(chat);
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| chat.contains(*p));
        let content_bottom = if total < chat.height() { chat.top() + total } else { chat.bottom() + self.offset };
        let mut y = content_bottom;
        let time = ui.input(|i| i.time);
        let mut hovered: Option<(usize, Option<usize>)> = None;
        for k in (0..count).rev() {
            let i = row(k);
            let h = self.entries[i].height;
            let top = y - h;
            if top > chat.bottom() {
                y = top;
                continue;
            }
            if y < chat.top() {
                break;
            }
            // On screen: load its images now (emotes of messages nobody sees are never downloaded).
            if self.entries[i].has_pending() && self.entries[i].resolve(sh.images) {
                self.entries[i].ensure(&ctx, style, sh.style_gen, width, sh.images, sh.colors);
                ctx.request_repaint();
            }
            let e = &self.entries[i];
            let origin = pos2(chat.left(), top);
            let mut piece = None;
            if let Some(p) = pointer {
                if p.y >= top && p.y < y {
                    piece = e.hit(p - origin.to_vec2());
                    hovered = Some((i, piece));
                }
            }
            let opts = PaintOpts {
                alternate: sh.alternate,
                separator: sh.separator,
                animate: style.animate,
                hover_piece: piece,
                selected: self.selected_uid == Some(e.msg.uid) || (pointer.is_some_and(|p| p.y >= top && p.y < y) && !resp.dragged()),
            };
            e.paint(&painter, origin, width, &opts, time);
            y = top;
        }
        if n == 0 {
            painter.text(chat.center(), Align2::CENTER_CENTER, "No messages yet", FontId::proportional(13.0), THEME.system);
            // why there is nothing yet: the state of each YouTube / Kick / TikTok chat (offline, needs a key, ...)
            let mut y0 = chat.center().y + 14.0;
            for s in self.sources.iter().filter(|s| s.platform != Platform::Twitch) {
                if let Some((status, _)) = sh.statuses.get(s).filter(|(t, _)| !t.is_empty()) {
                    let mut job = egui::text::LayoutJob::simple(
                        format!("{} {}: {status}", s.platform.name(), s.label()),
                        FontId::proportional(12.0),
                        THEME.system,
                        chat.width() - 24.0,
                    );
                    job.halign = egui::Align::Center;
                    let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                    painter.galley(pos2(chat.center().x, y0), g.clone(), THEME.system);
                    y0 += g.size().y + 4.0;
                }
                // TikTok: the chat can always be watched on TikTok's own LIVE page in the browser
                if s.platform == Platform::TikTok {
                    let text = format!("Open @{}'s LIVE chat on tiktok.com", s.name.trim_start_matches('@'));
                    let link = Color32::from_rgb(0x6E, 0xA8, 0xFE);
                    let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(text, FontId::proportional(12.0), link));
                    let r = Rect::from_min_size(pos2(chat.center().x - g.size().x / 2.0, y0), g.size());
                    let resp = ui.interact(r, egui::Id::new(("ttlink", self.id, &s.name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    painter.galley(r.min, g, link);
                    if resp.hovered() {
                        painter.line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())], egui::Stroke::new(1.0, link));
                    }
                    if resp.clicked() {
                        let _ = crate::platform::open_url(format!("https://www.tiktok.com/@{}/live", s.name.trim_start_matches('@')));
                    }
                    y0 += r.height() + 4.0;
                }
            }
        }

        // Scrollbar
        if total > chat.height() {
            let track = Rect::from_min_max(pos2(chat.right() - 7.0, chat.top()), pos2(chat.right() - 1.0, chat.bottom()));
            let frac_h = (chat.height() / total).clamp(0.05, 1.0);
            let thumb_h = track.height() * frac_h;
            let pos = 1.0 - self.offset / max_off.max(1.0);
            let thumb_top = track.top() + (track.height() - thumb_h) * pos;
            let thumb = Rect::from_min_size(pos2(track.left(), thumb_top), vec2(track.width(), thumb_h));
            let sb = ui.interact(track.expand2(vec2(3.0, 0.0)), egui::Id::unique(("sb", self.id)), Sense::click_and_drag());
            if sb.dragged() || sb.clicked() {
                if let Some(p) = sb.interact_pointer_pos() {
                    let t = ((p.y - track.top() - thumb_h / 2.0) / (track.height() - thumb_h).max(1.0)).clamp(0.0, 1.0);
                    self.offset = (1.0 - t) * max_off;
                }
            }
            let c = if sb.hovered() || sb.dragged() { Color32::from_gray(110) } else { Color32::from_gray(60) };
            painter.rect_filled(thumb, 3.0, c);
        }

        // "More messages below" bar
        if self.offset > 0.5 || paused_hover {
            let bar = Rect::from_min_max(pos2(chat.left(), chat.bottom() - 24.0), chat.max);
            let label = if paused_hover && self.offset <= new_h + 0.5 {
                "Chat paused (mouse over)"
            } else {
                "More messages below. Click to scroll down."
            };
            let br = ui.interact(bar, egui::Id::unique(("more", self.id)), Sense::click());
            painter.rect_filled(bar, 0.0, if br.hovered() { Color32::from_rgb(0x00, 0x8C, 0xC2) } else { Color32::from_rgb(0x00, 0x6F, 0x9A) });
            painter.text(bar.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), Color32::WHITE);
            if br.clicked() {
                self.offset = 0.0;
            }
        }

        // Hover: tooltips, cursor, clicks
        if let Some((i, piece)) = hovered {
            let msg = self.entries[i].msg.clone();
            let action = piece.and_then(|p| self.entries[i].action(p).cloned());
            if action.is_some() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if let Some(p) = piece {
                let tip = self.entries[i].tooltip(p).map(String::from);
                let url = self.entries[i].emote_url(p);
                if tip.is_some() && !resp.dragged() {
                    let images = sh.images;
                    resp.clone().on_hover_ui_at_pointer(|ui| {
                        if let Some(url) = &url {
                            if let crate::images::Status::Ready(f) = images.get(url) {
                                let s = f.size_px;
                                let scale = (112.0 / s.y.max(1.0)).min(3.0);
                                let (r, _) = ui.allocate_exact_size(s * scale / ctx.pixels_per_point().max(1.0) * 1.0, Sense::hover());
                                let (tex, next) = f.frame_at(time);
                                ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                if let Some(d) = next {
                                    ui.ctx().request_repaint_after(d);
                                }
                            }
                        }
                        ui.label(tip.as_deref().unwrap_or(""));
                    });
                }
            }
            if resp.clicked() {
                actions.push(SplitAction::Focus);
                match action {
                    Some(Action::User) => actions.push(SplitAction::UserCard(msg.clone())),
                    Some(Action::Link(url)) => {
                        let _ = crate::platform::open_url(url);
                    }
                    Some(Action::Mention(login)) => actions.push(SplitAction::UserCardByName(login)),
                    None => {}
                }
            }
            if resp.secondary_clicked() {
                self.context_msg = Some(msg.clone());
                self.selected_uid = Some(msg.uid);
            }
        } else if resp.clicked() {
            actions.push(SplitAction::Focus);
        }
        if !resp.context_menu_opened() && !resp.secondary_clicked() {
            self.selected_uid = None;
        }
        let ctx_msg = self.context_msg.clone();
        resp.context_menu(|ui| {
            let Some(m) = &ctx_msg else {
                ui.close();
                return;
            };
            if m.kind != Kind::System {
                if ui.button("Copy message").clicked() {
                    ui.ctx().copy_text(m.text.clone());
                    ui.close();
                }
                if !m.display_name.is_empty() && ui.button("Copy username").clicked() {
                    ui.ctx().copy_text(m.display_name.split(" (").next().unwrap_or("").to_string());
                    ui.close();
                }
                if ui.button("Copy full line").clicked() {
                    ui.ctx().copy_text(format!("{} {}: {}", m.time.format("%H:%M"), m.display_name, m.text));
                    ui.close();
                }
                {
                    use crate::model::MsgAction;
                    use crate::twitch::api::ModCmd;
                    let ch = m.source.name.clone();
                    let opts: Vec<(&str, ModCmd)> = match &m.action {
                        Some(MsgAction::Automod { msg_id }) => vec![
                            ("Allow message", ModCmd::Automod { msg_id: msg_id.clone(), user: String::new(), allow: true }),
                            ("Deny message", ModCmd::Automod { msg_id: msg_id.clone(), user: String::new(), allow: false }),
                        ],
                        Some(MsgAction::Redemption { reward_id, id }) => {
                            // already done (here, in another app or on Twitch): say so instead of offering it again
                            match sh.resolved.read().ok().and_then(|r| r.get(id).copied()) {
                                Some(done) => {
                                    ui.label(egui::RichText::new(if done { "Redemption completed" } else { "Points refunded" }).color(THEME.system));
                                    Vec::new()
                                }
                                None => vec![
                                    ("Complete redemption", ModCmd::Redemption { reward_id: reward_id.clone(), id: id.clone(), fulfil: true }),
                                    ("Refund points", ModCmd::Redemption { reward_id: reward_id.clone(), id: id.clone(), fulfil: false }),
                                ],
                            }
                        }
                        None => Vec::new(),
                    };
                    for (label, cmd) in opts {
                        if ui.button(label).clicked() {
                            actions.push(SplitAction::Mod { channel: ch.clone(), cmd });
                            ui.close();
                        }
                    }
                }
                let kick_reply = m.source.platform == Platform::Kick && sh.kick_logged_in && self.kick_channel() == Some(m.source.name.as_str());
                if kick_reply && !m.server_id.is_empty() && ui.button("Reply").clicked() {
                    self.reply_to = Some((m.server_id.clone(), m.display_name.split(" (").next().unwrap_or("").to_string()));
                    self.send_to = SendTo::One(Platform::Kick);
                    self.focus_input = true;
                    ui.close();
                }
                if m.source.platform == Platform::Twitch && !m.server_id.is_empty() && sh.logged_in {
                    if ui.button("Reply").clicked() {
                        self.reply_to = Some((m.server_id.clone(), m.display_name.split(" (").next().unwrap_or("").to_string()));
                        self.send_to = SendTo::One(Platform::Twitch);
                        self.focus_input = true;
                        ui.close();
                    }
                    if (sh.mod_in)(&m.source.name) && ui.button("Delete message").clicked() {
                        actions.push(SplitAction::Delete(m.clone()));
                        ui.close();
                    }
                }
                if m.source.platform == Platform::Kick && !m.server_id.is_empty() && sh.kick_mod && ui.button("Delete message").clicked() {
                    actions.push(SplitAction::Delete(m.clone()));
                    ui.close();
                }
                if !m.display_name.is_empty() && ui.button("Open usercard").clicked() {
                    actions.push(SplitAction::UserCard(m.clone()));
                    ui.close();
                }
            } else if ui.button("Copy").clicked() {
                ui.ctx().copy_text(m.text.clone());
                ui.close();
            }
        });

        // ------------------------------------------------ input
        if reply_h > 0.0 {
            let r = Rect::from_min_size(pos2(rect.left(), chat.bottom()), vec2(rect.width(), reply_h));
            let p = ui.painter_at(r);
            p.rect_filled(r, 0.0, Color32::from_rgb(0x1E, 0x1E, 0x1E));
            let name = self.reply_to.as_ref().map(|r| r.1.clone()).unwrap_or_default();
            p.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, format!("Replying to @{name}"), FontId::proportional(12.0), THEME.system);
            let x = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(14.0, 14.0));
            let xr = ui.interact(x, egui::Id::unique(("cancel-reply", self.id)), Sense::click());
            paint_cross(&p, x.shrink(3.0), if xr.hovered() { Color32::WHITE } else { THEME.system });
            if xr.clicked() {
                self.reply_to = None;
            }
        }
        if can_send {
            let r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - input_h), rect.max);
            ui.painter_at(r).rect_filled(r, 0.0, Color32::from_rgb(0x1A, 0x1A, 0x1A));
            self.input_ui(ui, r.shrink2(vec2(6.0, 4.0)), sh, &mut actions);
        }
        if sh.focused {
            ui.painter_at(rect).rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, Color32::from_rgb(0x00, 0x6F, 0x9A)), egui::StrokeKind::Inside);
        }
        actions
    }

    /// A chat of this split that is not connected (first), or a TikTok chat that looks offline while the others are live.
    fn note(&self, sh: &Shared) -> Option<Note> {
        for s in &self.sources {
            if let Some((text, fix)) = sh.attention.get(s) {
                let mut buttons: Vec<(String, Option<SplitAction>)> = Vec::new();
                match fix {
                    Fix::UseTikTokPage => {
                        buttons.push(("Connect without a key".into(), Some(SplitAction::Fix(s.clone(), Fix::UseTikTokPage))));
                        buttons.push(("Use an Euler key instead".into(), Some(SplitAction::Fix(s.clone(), Fix::OpenLive))));
                    }
                    Fix::ShowTikTokPage => buttons.push(("Show the TikTok page".into(), Some(SplitAction::Fix(s.clone(), Fix::ShowTikTokPage)))),
                    Fix::OpenAccounts => buttons.push(("Open Settings, Accounts".into(), Some(SplitAction::Fix(s.clone(), Fix::OpenAccounts)))),
                    Fix::OpenLive => buttons.push(("Open Settings, TikTok & Instagram".into(), Some(SplitAction::Fix(s.clone(), Fix::OpenLive)))),
                }
                return Some(Note { source: s.clone(), text: text.clone(), buttons });
            }
        }
        // still connecting: say so, so an empty TikTok chat is never mistaken for a quiet one (Kian 2026-12-14)
        for s in self.sources.iter().filter(|s| s.platform == Platform::TikTok) {
            let st = sh.statuses.get(s).map(|st| st.0.as_str()).unwrap_or("");
            if st.starts_with("Opening the TikTok LIVE page") || st.starts_with("Checking if live") {
                let page = st.contains("TikTok LIVE page");
                let mut buttons: Vec<(String, Option<SplitAction>)> = Vec::new();
                if page {
                    buttons.push(("Show the TikTok page".into(), Some(SplitAction::Fix(s.clone(), Fix::ShowTikTokPage))));
                }
                return Some(Note {
                    source: s.clone(),
                    text: format!(
                        "TikTok @{} is not connected yet: {}. Its chat shows up here once it is.",
                        s.name,
                        if page { "TikTok's page is still loading in the background (a few seconds)" } else { "checking if the stream is live" }
                    ),
                    buttons,
                });
            }
        }
        let live = |s: &Source| sh.statuses.get(s).is_some_and(|st| st.1) || (s.platform == Platform::Twitch && sh.live.contains_key(&s.name));
        if !self.sources.iter().any(|s| s.platform != Platform::TikTok && live(s)) {
            return None;
        }
        let s = self.sources.iter().find(|s| s.platform == Platform::TikTok && !live(s) && !self.hidden_notes.contains(*s))?;
        // only once the TikTok chat said what it is (not while it is still connecting)
        let st = sh.statuses.get(s).map(|st| st.0.as_str()).unwrap_or("");
        if !st.starts_with("Offline") && !st.starts_with("Stream ended") {
            return None;
        }
        let page = st.contains("TikTok page");
        let mut buttons: Vec<(String, Option<SplitAction>)> = Vec::new();
        if page {
            buttons.push(("Show the TikTok page".into(), Some(SplitAction::Fix(s.clone(), Fix::ShowTikTokPage))));
        }
        buttons.push(("Hide".into(), None));
        Some(Note {
            source: s.clone(),
            text: format!("TikTok @{} shows as offline while your other chats are live. If you are live on TikTok too, {}", s.name, if page { "look at the TikTok page: it may want a login or a check." } else { "it connects by itself within a minute." }),
            buttons,
        })
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, sh: &Shared, actions: &mut Vec<SplitAction>) {
        let p = ui.painter_at(r);
        // Titles never run under the buttons on the right.
        let tp = ui.painter_at(Rect::from_min_max(r.min, pos2(r.right() - 3.0 * 24.0 - 6.0, r.bottom())));
        p.rect_filled(r, 0.0, Color32::from_rgb(0x1E, 0x1E, 0x1E));
        let own = !sh.my_login.is_empty() && self.sources.iter().any(|s| s.platform == Platform::Twitch && s.name == sh.my_login);
        if own {
            // Your own channel: an accent line under the header and a "YOUR CHANNEL" tag after its name.
            p.hline(r.x_range(), r.bottom() - 1.0, (2.0, THEME.accent));
        } else {
            p.hline(r.x_range(), r.bottom() - 0.5, (1.0, Color32::from_rgb(0x2C, 0x2C, 0x2C)));
        }
        let buttons = 3.0 * 24.0;
        let mut x = r.left() + 8.0;
        let cy = r.center().y;
        let max_x = r.right() - buttons - 6.0;
        let counts: Vec<u64> = self.sources.iter().filter_map(|s| sh.viewers.get(s).copied()).collect();
        let total: u64 = counts.iter().sum();
        // every live chat shows its own viewers in its platform's color next to its tag, and with more than one
        // (and the setting on) the total comes at the end (Kian 2026-12-14: "color coded, easy to see how many where")
        let show_total = sh.total_viewers && counts.len() > 1;
        let viewers_text = |n: u64| format!("{} {}", fmt_count(n), if n == 1 { "viewer" } else { "viewers" });
        // chats with the same name on several platforms share one name: [TT 2][TW 2][YT 3] kianfloppa (Kian 2026-12-14)
        let key = |s: &Source| s.label().trim_start_matches('@').to_lowercase();
        let mut groups: Vec<Vec<&Source>> = Vec::new();
        for s in &self.sources {
            match groups.iter_mut().find(|g| key(g[0]) == key(s)) {
                Some(g) => g.push(s),
                None => groups.push(vec![s]),
            }
        }
        let tag_font = FontId::new(10.0, egui::FontFamily::Name("bold".into()));
        let icons = sh.style.platform_icons;
        let count_font = FontId::new(11.5, egui::FontFamily::Name("bold".into()));
        for g in &groups {
            if x > max_x - 20.0 {
                break;
            }
            let mut any_live = false;
            for s in g {
                // a chat that is not connected: its mark is dimmed and outlined
                let off = sh.attention.contains_key(*s);
                let tr = platform_mark(&tp, sh.images, s.platform, pos2(x, cy), 16.0, icons, off);
                x = tr.right() + 3.0;
                if let Some(n) = sh.viewers.get(*s) {
                    let cg = ui.ctx().fonts_mut(|f| f.layout_no_wrap(fmt_count(*n), count_font.clone(), s.platform.text_color()));
                    tp.galley(pos2(x, cy - cg.size().y / 2.0), cg.clone(), s.platform.text_color());
                    x += cg.size().x + 6.0;
                }
                let (_, live) = sh.statuses.get(s).cloned().unwrap_or_default();
                any_live |= live || (s.platform == Platform::Twitch && sh.live.contains_key(&s.name));
            }
            x += 1.0;
            if any_live {
                tp.circle_filled(pos2(x + 4.0, cy), 4.0, Color32::from_rgb(0xE9, 0x19, 0x16));
                x += 12.0;
            }
            // the name as the first chat writes it (YouTube's "@Name" without the @ when shared)
            let label = if g.len() > 1 { g[0].label().trim_start_matches('@').to_string() } else { g[0].label() };
            let name_g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(label, FontId::proportional(13.0), THEME.text));
            tp.galley(pos2(x, cy - name_g.size().y / 2.0), name_g.clone(), THEME.text);
            x += name_g.size().x + 10.0;
            if own && g.iter().any(|s| s.platform == Platform::Twitch && s.name == sh.my_login) && x < max_x - 70.0 {
                let yg = ui.ctx().fonts_mut(|f| f.layout_no_wrap("YOUR CHANNEL".into(), tag_font.clone(), THEME.accent));
                let yr = Rect::from_min_size(pos2(x - 4.0, cy - 8.0), vec2(yg.size().x + 8.0, 16.0));
                tp.rect_stroke(yr, 2.0, Stroke::new(1.0, THEME.accent), egui::StrokeKind::Inside);
                tp.galley(yr.center() - yg.size() / 2.0, yg, THEME.accent);
                x = yr.right() + 8.0;
            }
        }
        if show_total && x < max_x - 20.0 {
            let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(format!("{} total", fmt_count(total)), count_font.clone(), Color32::WHITE));
            tp.galley(pos2(x, cy - g.size().y / 2.0), g, Color32::WHITE);
        }
        let hr = ui.interact(Rect::from_min_max(r.min, pos2(max_x, r.bottom())), egui::Id::unique(("hdr", self.id)), Sense::click());
        // the tooltip: the total, then one colored line per chat with its viewers and what it says (title, status)
        let hr = hr.on_hover_ui(|ui| {
            ui.set_max_width(420.0);
            if counts.len() > 1 {
                ui.label(egui::RichText::new(format!("{} in total", viewers_text(total))).strong().color(Color32::WHITE));
                ui.add_space(2.0);
            }
            for s in &self.sources {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    platform_mark_ui(ui, sh.images, s.platform, 16.0, icons);
                    let n = sh.viewers.get(s).copied();
                    // live without a count yet says "live", not "offline" (Kian 2026-12-14)
                    let live = sh.statuses.get(s).is_some_and(|st| st.1) || (s.platform == Platform::Twitch && sh.live.contains_key(&s.name));
                    let (text, color) = match n {
                        Some(n) => (viewers_text(n), s.platform.text_color()),
                        None if sh.attention.contains_key(s) => ("not connected".to_string(), Color32::from_rgb(0xF0, 0xA0, 0x20)),
                        None if live => ("live".to_string(), s.platform.text_color()),
                        None => ("offline".to_string(), THEME.system),
                    };
                    ui.label(egui::RichText::new(text).strong().color(color));
                    ui.label(egui::RichText::new(s.label()).color(THEME.text));
                });
                let (status, _) = sh.statuses.get(s).cloned().unwrap_or_default();
                let line = match (s.platform, sh.live.get(&s.name)) {
                    (Platform::Twitch, Some((title, _, game))) => format!("{title}  ({game})"),
                    _ if sh.attention.contains_key(s) => "Not connected yet (see the note above the chat)".to_string(),
                    _ => status,
                };
                if !line.is_empty() {
                    ui.label(egui::RichText::new(line).size(11.5).color(THEME.system));
                }
            }
        });
        if hr.double_clicked() {
            actions.push(SplitAction::Edit);
        } else if hr.clicked() {
            actions.push(SplitAction::Focus);
        }
        // Buttons (drawn with lines, no font glyphs).
        let mut bx = r.right() - 24.0;
        let mut button = |kind: u8, id: &str| {
            let br = Rect::from_min_size(pos2(bx, r.top() + 2.0), vec2(22.0, 24.0));
            bx -= 24.0;
            let resp = ui.interact(br, egui::Id::unique((id, self.id)), Sense::click());
            if resp.hovered() {
                p.rect_filled(br, 3.0, Color32::from_rgb(0x33, 0x33, 0x33));
            }
            let c = if resp.hovered() { Color32::WHITE } else { Color32::from_gray(170) };
            let ir = Rect::from_center_size(br.center(), vec2(10.0, 10.0));
            match kind {
                0 => paint_cross(&p, ir, c),
                1 => {
                    p.line_segment([pos2(ir.center().x, ir.top()), pos2(ir.center().x, ir.bottom())], (1.5, c));
                    p.line_segment([pos2(ir.left(), ir.center().y), pos2(ir.right(), ir.center().y)], (1.5, c));
                }
                _ => {
                    for k in 0..3 {
                        let yy = ir.top() + 1.0 + k as f32 * 4.0;
                        p.line_segment([pos2(ir.left(), yy), pos2(ir.right(), yy)], (1.5, c));
                    }
                }
            }
            resp
        };
        let close = button(0, "close").on_hover_text("Close split (Ctrl+W)");
        let add = button(1, "add").on_hover_text("New split next to this one. To combine chats in one split: menu, Add or change chats");
        let menu = button(2, "menu").on_hover_text("Split menu");
        if close.clicked() {
            actions.push(SplitAction::Close);
        }
        if add.clicked() {
            actions.push(SplitAction::AddSplit);
        }
        egui::Popup::menu(&menu).show(|ui| {
            ui.set_min_width(170.0);
            // never taller than the window: a long menu scrolls instead of being cut off at the bottom (Kian 2026-12-14)
            let room = (ui.ctx().content_rect().bottom() - ui.max_rect().top() - 12.0).max(120.0);
            egui::ScrollArea::vertical().max_height(room).auto_shrink([true, true]).show(ui, |ui| {
                for s in self.sources.iter().filter(|s| sh.attention.contains_key(*s)) {
                    let fix = sh.attention[s].1;
                    if ui.button(format!("Connect {} {}...", s.platform.name(), s.label())).clicked() {
                        actions.push(SplitAction::Fix(s.clone(), fix));
                        ui.close();
                    }
                }
                if ui.button("Add or change chats...").on_hover_text("Twitch, YouTube, Kick, TikTok and Instagram together in this one chat").clicked() {
                    actions.push(SplitAction::Edit);
                }
                if ui.button("Search (Ctrl+F)").clicked() {
                    self.search = Some(String::new());
                    self.focus_search = true;
                }
                if self.twitch_channel().is_some() && ui.button("Reload emotes").clicked() {
                    actions.push(SplitAction::ReloadEmotes);
                }
                if !sh.my_login.is_empty() && self.sources.iter().any(|s| s.platform == Platform::Twitch && s.name == sh.my_login) {
                    if ui.button("Channel points").on_hover_text("Your rewards, the redemption queue, new rewards").clicked() {
                        actions.push(SplitAction::Rewards(sh.my_login.to_string()));
                        ui.close();
                    }
                }
                if ui.button("Activity feed").on_hover_text("Subs, gifts, bits, raids, follows and redemptions of all your channels in their own window").clicked() {
                    actions.push(SplitAction::Activity);
                    ui.close();
                }
                if ui.button("Clear messages").clicked() {
                    self.entries.clear();
                    self.offset = 0.0;
                }
                // Moderator tools for each Twitch channel of this split where you are a moderator.
                let mod_chans: Vec<String> = self
                    .sources
                    .iter()
                    .filter(|s| s.platform == crate::model::Platform::Twitch && (sh.mod_in)(&s.name))
                    .map(|s| s.name.clone())
                    .collect();
                for ch in mod_chans {
                    use crate::twitch::api::ModCmd;
                    let set = |v: serde_json::Value| ModCmd::Settings(v);
                    ui.separator();
                    ui.menu_button(format!("Moderate #{ch}"), |ui| {
                        let mut pick = |ui: &mut Ui, label: &str, cmd: ModCmd| {
                            if ui.button(label).clicked() {
                                actions.push(SplitAction::Mod { channel: ch.clone(), cmd });
                                ui.close();
                            }
                        };
                        ui.label(egui::RichText::new("Chat modes").small().color(THEME.system));
                        pick(ui, "Slow mode 30 s", set(serde_json::json!({ "slow_mode": true, "slow_mode_wait_time": 30 })));
                        pick(ui, "Slow mode off", set(serde_json::json!({ "slow_mode": false })));
                        pick(ui, "Followers only (10 min)", set(serde_json::json!({ "follower_mode": true, "follower_mode_duration": 10 })));
                        pick(ui, "Followers only off", set(serde_json::json!({ "follower_mode": false })));
                        pick(ui, "Subscribers only", set(serde_json::json!({ "subscriber_mode": true })));
                        pick(ui, "Subscribers only off", set(serde_json::json!({ "subscriber_mode": false })));
                        pick(ui, "Emote only", set(serde_json::json!({ "emote_mode": true })));
                        pick(ui, "Emote only off", set(serde_json::json!({ "emote_mode": false })));
                        pick(ui, "Unique chat", set(serde_json::json!({ "unique_chat_mode": true })));
                        pick(ui, "Unique chat off", set(serde_json::json!({ "unique_chat_mode": false })));
                        ui.separator();
                        pick(ui, "Shield Mode on", ModCmd::Shield(true));
                        pick(ui, "Shield Mode off", ModCmd::Shield(false));
                        pick(ui, "Clear chat for everyone", ModCmd::Clear);
                        pick(ui, "Cancel raid", ModCmd::Unraid);
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Type in the chat box: /announce, /raid name, /shoutout name, /warn name reason, /timeout name 10m, /ban, /unban, /mod, /vip, /slow 60, /followers 30m")
                                .small()
                                .color(THEME.system),
                        );
                    });
                }
                if sh.has_left || sh.has_right {
                    ui.separator();
                    if sh.has_left && ui.button("Move left").clicked() {
                        actions.push(SplitAction::MoveLeft);
                    }
                    if sh.has_right && ui.button("Move right").clicked() {
                        actions.push(SplitAction::MoveRight);
                    }
                    ui.separator();
                    if sh.has_left && ui.button("Merge into the split on the left").clicked() {
                        actions.push(SplitAction::MergeLeft);
                    }
                    if sh.has_right && ui.button("Merge into the split on the right").clicked() {
                        actions.push(SplitAction::MergeRight);
                    }
                    if ui.button("Merge all splits of this tab").clicked() {
                        actions.push(SplitAction::MergeAll);
                    }
                }
                ui.separator();
                for s in &self.sources {
                    let (label, url) = match s.platform {
                        Platform::Twitch => (format!("Open twitch.tv/{}", s.name), format!("https://www.twitch.tv/{}", s.name)),
                        Platform::YouTube => {
                            let url = if s.name.starts_with("http") { s.name.clone() } else { format!("https://www.youtube.com/{}", if s.name.starts_with('@') || s.name.starts_with("UC") { s.name.clone() } else { format!("@{}", s.name) }) };
                            (format!("Open YouTube {}", s.name), url)
                        }
                        Platform::Kick => (format!("Open kick.com/{}", s.name), format!("https://kick.com/{}", s.name)),
                        Platform::TikTok => (format!("Open TikTok @{}", s.name), format!("https://www.tiktok.com/@{}/live", s.name)),
                        Platform::Instagram => (format!("Open Instagram @{}", s.name), format!("https://www.instagram.com/{}/live/", s.name)),
                    };
                    if ui.button(label).clicked() {
                        let _ = crate::platform::open_url(url);
                    }
                }
                if let Some(ch) = self.twitch_channel() {
                    if ui.button("Open Twitch popout player").clicked() {
                        let _ = crate::platform::open_url(format!("https://player.twitch.tv/?channel={ch}&parent=twitch.tv"));
                    }
                }
            });
        });
    }

    fn input_ui(&mut self, ui: &mut Ui, r: Rect, sh: &Shared, actions: &mut Vec<SplitAction>) {
        let id = egui::Id::unique(("input", self.id));
        let has_focus = ui.ctx().memory(|m| m.has_focus(id));
        let channel = self.twitch_channel().unwrap_or("").to_string();
        let (target, target_ch) = self.send_target(sh).unwrap_or((Platform::Twitch, channel.clone()));
        let targets = self.send_targets(sh);
        let all = self.send_to == SendTo::All && targets.len() > 1;
        if has_focus {
            // Tab completion for names and emotes.
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                self.complete(sh, &channel, false);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
                self.complete(sh, &channel, true);
            }
            // Message history.
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) && !self.history.is_empty() {
                let p = self.history_pos.map(|p| p.saturating_sub(1)).unwrap_or(self.history.len() - 1);
                self.history_pos = Some(p);
                self.input = self.history[p].clone();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                if let Some(p) = self.history_pos {
                    if p + 1 < self.history.len() {
                        self.history_pos = Some(p + 1);
                        self.input = self.history[p + 1].clone();
                    } else {
                        self.history_pos = None;
                        self.input.clear();
                    }
                }
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.reply_to = None;
            }
        }
        let mut send = false;
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.horizontal_centered(|ui| {
                let len = self.input.chars().count();
                let counter = if len > 0 { format!("{len}") } else { String::new() };
                // Chats on more than one platform you're logged in to: the "Send to" chooser in front of the box
                // (one platform, or all of them at once). Alt+S cycles through the choices.
                if targets.len() > 1 {
                    let shown: Vec<Platform> = if all { targets.iter().map(|t| t.0).collect() } else { vec![target] };
                    let label = if all { "All".to_string() } else { target.name().to_string() };
                    let galley = ui.painter().layout_no_wrap(label.clone(), egui::FontId::proportional(12.5), Color32::from_gray(220));
                    let icons_w = shown.len() as f32 * 18.0;
                    let (mr, mresp) = ui.allocate_exact_size(vec2(icons_w + galley.size().x + 14.0, 24.0), Sense::click());
                    let bg = if mresp.hovered() { Color32::from_gray(58) } else { Color32::from_gray(40) };
                    ui.painter().rect_filled(mr, 4.0, bg);
                    let mut x = mr.left() + 5.0;
                    for p in &shown {
                        platform_mark(ui.painter(), sh.images, *p, pos2(x, mr.center().y), 15.0, true, false);
                        x += 18.0;
                    }
                    ui.painter().galley(pos2(x + 1.0, mr.center().y - galley.size().y / 2.0), galley, Color32::from_gray(220));
                    let cycle = has_focus && ui.input_mut(|i| i.consume_key(Modifiers::ALT, Key::S));
                    let mresp = mresp.on_hover_text("Where this message goes. Click to choose (Alt+S switches).");
                    if cycle {
                        // Twitch, Kick, YouTube, All, Twitch, ...
                        let order: Vec<SendTo> = targets.iter().map(|t| SendTo::One(t.0)).chain([SendTo::All]).collect();
                        let cur = if all { SendTo::All } else { SendTo::One(target) };
                        let i = order.iter().position(|o| *o == cur).unwrap_or(0);
                        self.send_to = order[(i + 1) % order.len()];
                        self.reply_to = None;
                    }
                    egui::Popup::menu(&mresp).show(|ui| {
                        ui.set_min_width(170.0);
                        ui.label(egui::RichText::new("Send messages to").size(11.5).color(THEME.system));
                        for (p, ch) in &targets {
                            let picked = !all && *p == target;
                            let r = ui.horizontal(|ui| {
                                platform_mark_ui(ui, sh.images, *p, 15.0, true);
                                ui.selectable_label(picked, format!("{} ({ch})", p.name()))
                            });
                            if r.inner.clicked() {
                                self.send_to = SendTo::One(*p);
                                self.reply_to = None;
                                self.focus_input = true;
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(all, "All chats at once").clicked() {
                            self.send_to = SendTo::All;
                            self.reply_to = None;
                            self.focus_input = true;
                        }
                    });
                }
                let hint = if all {
                    format!("Send message to {}", targets.iter().map(|t| t.0.name()).collect::<Vec<_>>().join(", "))
                } else {
                    match target {
                        Platform::Kick => format!("Send message to {target_ch} on Kick"),
                        Platform::YouTube => "Send message to the YouTube live chat".to_string(),
                        _ if sh.logged_in => format!("Send message to #{channel}"),
                        _ => "Log in to Twitch to chat (Settings)".to_string(),
                    }
                };
                let te = egui::TextEdit::singleline(&mut self.input)
                    .id(id)
                    .hint_text(hint)
                    .char_limit(500)
                    .desired_width(ui.available_width() - 48.0 - 2.0 * ui.spacing().item_spacing.x)
                    .frame(egui::Frame::new().fill(Color32::from_rgb(0x22, 0x22, 0x22)).inner_margin(egui::Margin { left: 6, right: if counter.is_empty() { 6 } else { 30 }, top: 4, bottom: 4 }).corner_radius(3));
                let resp = ui.add(te);
                // Letter counter inside the text box on the right, only while typing.
                if !counter.is_empty() {
                    let c = if len > 450 { Color32::from_rgb(0xE0, 0x60, 0x40) } else { THEME.system };
                    ui.painter().text(resp.rect.right_center() - vec2(6.0, 0.0), egui::Align2::RIGHT_CENTER, &counter, egui::FontId::proportional(11.0), c);
                }
                if self.focus_input {
                    resp.request_focus();
                    self.focus_input = false;
                }
                if resp.changed() {
                    if self.completion.as_ref().is_some_and(|c| c.result != self.input) {
                        self.completion = None;
                    }
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    send = true;
                    resp.request_focus();
                }
                if resp.has_focus() {
                    actions.push(SplitAction::Focus);
                }
                // Emote picker button: a face drawn with lines.
                let (br, bresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                let col = if bresp.hovered() { Color32::WHITE } else { Color32::from_gray(150) };
                let p = ui.painter();
                let c = br.center();
                p.circle_stroke(c, 8.0, (1.4, col));
                p.circle_filled(c + vec2(-3.0, -2.5), 1.3, col);
                p.circle_filled(c + vec2(3.0, -2.5), 1.3, col);
                let pts: Vec<egui::Pos2> = (0..=8).map(|k| {
                    let a = std::f32::consts::PI * (0.15 + 0.7 * k as f32 / 8.0);
                    c + vec2(-a.cos() * 4.5, a.sin() * 4.5 - 0.5)
                }).collect();
                p.add(egui::Shape::line(pts, (1.4, col)));
                if bresp.on_hover_text("Emotes (Ctrl+E)").clicked() {
                    actions.push(SplitAction::EmotePicker);
                }
                // Send button: an arrow drawn with shapes (no symbol characters); bright when there is text.
                let (sr, sresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                let ready = !self.input.trim().is_empty();
                let scol = if !ready {
                    Color32::from_gray(90)
                } else if sresp.hovered() {
                    Color32::WHITE
                } else {
                    THEME.accent
                };
                let c = sr.center();
                for half in [[vec2(-7.0, -7.0), vec2(8.0, 0.0), vec2(-3.5, 0.0)], [vec2(-7.0, 7.0), vec2(8.0, 0.0), vec2(-3.5, 0.0)]] {
                    ui.painter().add(egui::Shape::convex_polygon(half.iter().map(|v| c + *v).collect(), scol, egui::Stroke::NONE));
                }
                if sresp.on_hover_text("Send (Enter)").clicked() && ready {
                    send = true;
                    self.focus_input = true;
                }
            });
        });
        if send {
            let text = self.input.trim().to_string();
            if !text.is_empty() {
                let reply = self.reply_to.take().map(|r| r.0);
                let mut dests = self.send_all_targets(sh);
                // Twitch commands (/ban, /timeout, ...) only make sense on Twitch
                if dests.len() > 1 && text.starts_with('/') {
                    dests.retain(|d| d.0 == Platform::Twitch);
                }
                for (p, ch) in dests {
                    let reply_to = if p == target { reply.clone() } else { None };
                    actions.push(SplitAction::Send { platform: p, channel: ch, text: text.clone(), reply_to });
                }
                self.history.push(text);
                if self.history.len() > 100 {
                    self.history.remove(0);
                }
                self.history_pos = None;
                self.input.clear();
                self.completion = None;
                self.offset = 0.0;
            }
        }
    }

    fn complete(&mut self, sh: &Shared, channel: &str, back: bool) {
        if let Some(c) = &mut self.completion {
            if c.result == self.input && !c.candidates.is_empty() {
                let n = c.candidates.len();
                c.idx = if back { (c.idx + n - 1) % n } else { (c.idx + 1) % n };
                c.result = format!("{}{} ", c.before, c.candidates[c.idx]);
                self.input = c.result.clone();
                return;
            }
        }
        let split_at = self.input.rfind(' ').map(|i| i + 1).unwrap_or(0);
        let before = self.input[..split_at].to_string();
        let word = &self.input[split_at..];
        if word.is_empty() {
            return;
        }
        let (at, w) = match word.strip_prefix('@') {
            Some(w) => (true, w.to_lowercase()),
            None => (false, word.to_lowercase()),
        };
        let mut candidates: Vec<String> = self
            .chatters
            .iter()
            .filter(|c| c.to_lowercase().starts_with(&w))
            .map(|c| if at || before.is_empty() { format!("{}{c}", if at { "@" } else { "" }) } else { c.clone() })
            .collect();
        if !at {
            candidates.extend((sh.emote_names)(channel).into_iter().filter(|e| e.to_lowercase().starts_with(&w)));
        }
        candidates.dedup();
        if candidates.is_empty() {
            return;
        }
        let idx = if back { candidates.len() - 1 } else { 0 };
        let result = format!("{before}{} ", candidates[idx]);
        self.input = result.clone();
        self.completion = Some(Completion { before, candidates, idx, result });
    }

    /// Apply a delete / clear event. Returns true if anything changed.
    pub fn apply(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Delete { source, server_id } if self.has(source) => {
                for e in self.entries.iter().rev().take(2000) {
                    if e.msg.server_id == *server_id && e.msg.source == *source {
                        e.msg.deleted.store(true, std::sync::atomic::Ordering::Relaxed);
                        return true;
                    }
                }
                false
            }
            Event::ClearUser { source, user_id, .. } if self.has(source) => {
                for e in self.entries.iter() {
                    if e.msg.source == *source && !user_id.is_empty() && e.msg.user_id == *user_id {
                        e.msg.deleted.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                true
            }
            _ => false,
        }
    }
}

pub fn paint_cross(p: &egui::Painter, r: Rect, c: Color32) {
    p.line_segment([r.left_top(), r.right_bottom()], (1.5, c));
    p.line_segment([r.right_top(), r.left_bottom()], (1.5, c));
}

/// 1234 -> "1,234"
/// A platform's mark: its square icon (the default, Settings, Appearance "Platform icons") or, with icons off or
/// while the icon is still loading, its text tag (TW, YT, KK, TT, IG). `left_mid`: the middle of its left edge.
/// `off`: dimmed with an orange outline (a chat that isn't connected). Returns where it was drawn.
pub fn platform_mark(p: &egui::Painter, images: &Images, platform: Platform, left_mid: egui::Pos2, h: f32, icons: bool, off: bool) -> Rect {
    if icons {
        let url: std::sync::Arc<str> = std::sync::Arc::from(platform.icon_url());
        if let crate::images::Status::Ready(f) = images.get(&url) {
            let r = Rect::from_min_size(pos2(left_mid.x, left_mid.y - h / 2.0), vec2(h, h));
            let tint = if off { Color32::from_gray(90) } else { Color32::WHITE };
            p.image(f.frames[0].id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            if off {
                p.rect_stroke(r.expand(1.0), 2.0, Stroke::new(1.0, Color32::from_rgb(0xF0, 0xA0, 0x20)), egui::StrokeKind::Outside);
            }
            return r;
        }
    }
    let font = FontId::new((h * 0.62).max(8.0), egui::FontFamily::Name("bold".into()));
    let g = p.layout_no_wrap(platform.tag().into(), font, platform.tag_text());
    let r = Rect::from_min_size(pos2(left_mid.x, left_mid.y - h / 2.0), vec2(g.size().x + 8.0, h));
    p.rect_filled(r, 2.0, if off { platform.color().gamma_multiply(0.35) } else { platform.color() });
    if off {
        p.rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_rgb(0xF0, 0xA0, 0x20)), egui::StrokeKind::Inside);
    }
    p.galley(r.center() - g.size() / 2.0, g, if off { Color32::from_gray(200) } else { platform.tag_text() });
    r
}

/// The same, as a widget in a row
pub fn platform_mark_ui(ui: &mut Ui, images: &Images, platform: Platform, h: f32, icons: bool) -> egui::Response {
    // the width depends on icon or text: measure with a painter that draws nothing, then draw for real
    let probe = ui.painter().with_clip_rect(Rect::NOTHING);
    let w = platform_mark(&probe, images, platform, pos2(0.0, 0.0), h, icons, false).width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    platform_mark(ui.painter(), images, platform, r.left_center(), h, icons, false);
    resp
}

fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
