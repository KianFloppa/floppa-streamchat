# Floppa StreamChat

Twitch, **YouTube, Kick and TikTok** live chat in one window, in the style of [Chatterino](https://chatterino.com), written in Rust.

**Download: https://floppastreamchat.pages.dev** (Windows 10/11, one `.exe`, no installer, no admin rights, updates itself).

## Features

**Chat sources**
- **Twitch**: anonymous reading (no login), or log in to send, reply and moderate. One WebSocket connection serves every channel. The last 200 messages load when a channel opens (recent-messages.robotty.de, like Chatterino; can be switched off).
- **YouTube**: no API key and no quota. Add a channel as `@handle`, channel link or `UC...` id and it connects by itself whenever the channel goes live (checks every minute), or paste a video link. Read-only. Super Chats, Super Stickers, memberships, gifted memberships, member badges, owner/moderator tags, channel emojis, deleted messages.
- **Kick**: no login. Add a channel by name or kick.com link. Reads Kick's realtime chat (the same service kick.com uses: an anonymous connection token, then the channel's chatroom). Kick emotes, 7TV emotes for Kick accounts, subscriber badges with the channel's own images, moderator/VIP/OG/founder badges, name colors, replies, subs, gifted subs, hosts, deleted messages, bans and chat clears. Read-only.
- **TikTok LIVE**: add a user as `@name` or a tiktok.com link. TikTok has no public chat API, so chat is read through [Euler Stream](https://www.eulerstream.com)'s WebSocket service with the user's own free API key (Settings, Accounts). Comments with emotes and badges, gifts with their diamond value (one line per finished streak), subscriptions, follows, deleted comments and the viewer count. Read-only.
- **Merged splits**: any mix of Twitch, YouTube, Kick and TikTok sources in one split, ordered by time, with small `TW` / `YT` / `KK` / `TT` tags.

**Looks like Chatterino**
- Tabs and splits side by side, unread/mention tab colors, split header with live state and viewer count (Twitch viewer count needs login).
- Twitch, BetterTTV, FrankerFaceZ and 7TV emotes (global + channel), animated GIF/WebP, zero-width overlay emotes, Twemoji images for emoji, emote tooltips with a big preview.
- Badges (built-in images for global badges, channel/subscriber badges when logged in), readable name colors, bold names, timestamps (12/24 h, seconds), reply lines, first-message / highlighted-message / sub / announcement styles, deleted messages greyed out.
- Usercards with the user's messages, open channel, copy name, mention, and timeouts / ban / unban for moderators (Twitch Helix API).
- Right-click menu: copy message / name / line, reply, delete (mods), usercard.
- Highlights for your name and custom words, with the Windows notification sound and a flashing taskbar button.
- Input: Tab completion of names and emotes, Up/Down history, 500 character counter, Ctrl+E emote picker.
- Ctrl + mouse wheel zoom, resizable splits, live notifications, Reload emotes.
- Search (Ctrl+F), bottom-anchored scrolling that holds still while you read, optional pause on hover.

**Efficient**
- Reactive rendering: no frame is drawn unless something changed. Network threads and animated emotes share one 40 ms tick, so a busy chat redraws at most 25 times a second.
- Messages are measured once (text shaping is width-independent), re-wrapping on resize is just arithmetic, and only visible messages are painted. Hit testing is manual, so there is no per-message widget.
- Own image pipeline: worker threads, disk cache (30 days), format sniffing (PNG/GIF/WebP/JPEG), 1x or 2x images depending on screen DPI, textures unused for 5 minutes are freed. Only visible emotes animate.
- The Asian font fallback is loaded only when a message needs it.
- Profiled with 12 busy Twitch channels + one YouTube chat: the app's own code was about 3 % of its CPU time; the rest was drawing (done by the GPU on a normal PC).

## Building

```
rustup target add x86_64-pc-windows-gnu
apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu   # target/x86_64-pc-windows-gnu/release/FloppaStreamChat.exe
cargo test --release                                     # unit tests (Linux)
```

It also runs on Linux (`cargo run --release`), which is how it is tested. More in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Twitch login

See [docs/TWITCH_LOGIN.md](docs/TWITCH_LOGIN.md).

## Files on your PC

- `%APPDATA%\FloppaStreamChat\settings.json`: tabs, channels, settings, Twitch login token
- `%APPDATA%\FloppaStreamChat\log.txt`: log of starts, updates and errors (no chat content)
- `%LOCALAPPDATA%\FloppaStreamChat\images\`: emote and badge cache (files older than 30 days are deleted)

## Changelog

### 0.3.0 (2026-12-12)
- New: Kick chat. Channel lookup (chatroom id, subscriber badges, live state and viewers every 2 minutes), anonymous realtime token, chat socket with automatic reconnect (tokens last about 45 minutes). `[emote:ID:NAME]` codes become Kick emote images; 7TV emotes of the Kick account load too.
- New: TikTok LIVE chat through Euler Stream (bring your own free key). Close codes are explained in the split header (offline, key not accepted, plan limit) and the chat reconnects by itself when the stream starts.
- The add-channel dialog has Kick and TikTok fields; split menus and usercards open the right Kick/TikTok pages; live notifications work for every platform.

### 0.2.2 (2026-12-12)
- Fixed: the window could open outside every screen (positions saved in points break when monitors use different scaling). On Windows the window rectangle is now saved in screen pixels and restored only if it is still on a monitor with its title bar visible; otherwise the window is centred on the main screen at its default size. While running it is checked every 5 seconds (monitor unplugged or rearranged).
- Faster, less memory, same look: loaded emotes and badges are held by the message itself (no locked cache lookup per emote per frame); images are only downloaded once their message is on screen, not for the whole history; textures are freed when no message holds them and they weren't drawn for 5 minutes; no per-frame list allocation without a search. Measured on 12 busy chats: about 290 MB to 206 MB.
- Windows build targets x86-64-v2 (SSE4.2/POPCNT).

### 0.2.1 (2026-12-12)
- Renderer switched from OpenGL to wgpu (DirectX 12 / Vulkan on Windows), with automatic fallback to OpenGL if it can't start, and a Renderer choice in Settings > Appearance. Fixes a window that stayed white or showed white in Alt+Tab / Task View.
- Opaque window background (no see-through clear color).
- Log file `%APPDATA%\FloppaStreamChat\log.txt` (startup, renderer, update checks and failures, crashes); Settings > About > Open log file.

### 0.2.0 (2026-12-12)
- Ctrl + mouse wheel zooms the whole window in 10 % steps like Chatterino (Ctrl+0 resets); the Settings zoom slider is now -/+ buttons.
- Fixed: changing the zoom garbled the chat text (cached text is now re-measured when the pixel density changes).
- Splits can be resized by dragging the line between them (double-click: equal widths); widths are saved.
- Live notifications: a notice, the highlight sound and a flashing taskbar button when a chat in your splits goes live (YouTube always, Twitch while logged in).
- "Reload emotes" in the split menu (picks up new 7TV / BetterTTV / FFZ emotes without a restart).
- The message under the mouse is lightly highlighted; double-click a tab to rename it; long split titles no longer run under the header buttons.
- Fixed: the window came back smaller after a restart when zoomed (its size was saved in zoomed units).

### 0.1.1 (2026-12-12)
One-click Twitch login: the official Floppa StreamChat Twitch application (Client ID built into `src/twitch/auth.rs`, public client type, redirect `http://localhost:17563`). A Client ID in Settings still overrides it.

### 0.1.0 (2026-12-12)
First version: everything listed above.

## License

MIT, see [LICENSE](LICENSE). Emoji graphics: [Twemoji](https://github.com/jdecked/twemoji), CC-BY 4.0. Not affiliated with Twitch, YouTube, Google or Chatterino.
