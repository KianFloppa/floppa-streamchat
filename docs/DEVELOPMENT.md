# Working on Floppa StreamChat

Everything a new contributor needs to continue the project without the earlier conversation.

## What it is

A Chatterino-style chat app in Rust (egui/eframe, glow renderer) that shows Twitch, YouTube, Kick and TikTok live chat, also merged in one split. Downloads and self-updates come from https://floppastreamchat.pages.dev (Cloudflare Pages, this repo's `updates/` folder), the same setup as Floppa Boost.

## Layout

| Path | What it is |
|---|---|
| `src/lib.rs` | Shared library: modules, desktop start (`run_desktop`: window setup, wgpu with OpenGL fallback, crypto provider ring) and `android_main` |
| `src/main.rs` | Desktop program, calls `run_desktop` |
| `android/`, `tools/build_apk.sh` | Android: manifest (NativeActivity, minSdk 26), launcher icons, APK build (cargo-ndk, aapt2, zipalign, apksigner). The release key is never in this repo: `APK_KEYSTORE` / `APK_KEYPASS` point to it. Losing it means users must uninstall before the next update. |
| `src/app.rs` | Main window: tabs, dialogs (add channels, rename, usercard, settings, emote picker), event pump, shortcuts, saving |
| `src/split.rs` | One chat column: header, bottom-anchored scrolling, scrollbar, hover/click/tooltip, context menu, input with completion and history |
| `src/layout.rs` | Message layout and painting: `measure` (width independent, text shaped once) and `place` (wrapping), theme colors |
| `src/images.rs` | Image cache: worker threads, disk cache, format sniffing, animated frames, the shared 40 ms redraw tick, eviction |
| `src/emoji.rs` | Splits emoji sequences out of words and maps them to Twemoji images (unit tests) |
| `src/twitch/mod.rs` | Twitch IRC over WebSocket (one connection, joins in batches, reconnect with backoff), message building, recent-messages history |
| `src/twitch/api.rs` | BTTV / FFZ / 7TV emotes, badges, Helix (badges, live status, moderation) |
| `src/twitch/auth.rs` | Login (localhost OAuth flow, token validation), `BUILTIN_CLIENT_ID` |
| `src/youtube.rs` | YouTube live chat via the chat popout's own endpoints (`live_chat` page + `youtubei/v1/live_chat/get_live_chat`), live detection from the channel's `/live` page |
| `src/kick.rs` | Kick chat: channel info from `kick.com/api/v2/channels/{slug}`, anonymous token from `web.kick.com/api/v1/realtime/auth/connection`, socket address from `.../realtime/channels/{id}/chat/connection`, Centrifugo JSON protocol (`connect`, `subscribe chatrooms.{id}.v2`, reply `{}` to `{}` pings), `App\Events\*` pushes (ChatMessage, MessageDeleted, UserBanned, ChatroomClear, Subscription, GiftedSubscriptions, StreamHost). Tests: `cargo test kick`, live: `KICK_CHATROOM=<id> cargo test live_kick_socket -- --ignored --nocapture` |
| `src/tiktok_page.rs`, `src/tiktok_page.js` | TikTok option 2 (Windows, no key): a WebView2 child page of the main window, placed outside the visible area, loads tiktok.com/@name/live; the script reads rows marked `data-e2e="chat-message"` / `"message-owner-name"` and posts them with `window.ipc.postMessage`; offline pages reload every minute; Settings can show the page over the chat to log in. Cookies in `%LOCALAPPDATA%\FloppaStreamChat\tiktok-page`. |
| `src/tiktok.rs` | TikTok LIVE chat via Euler Stream: `wss://ws.eulerstream.com?uniqueId=NAME&apiKey=KEY`, JSON frames `{"messages":[{"type":"WebcastChatMessage","data":{...}}]}` (TikTok's protobuf as JSON, schema in the npm package `tiktok-live-proto`), close codes 4404 not live / 4401 bad key / 4429 too many. Parser test: `cargo test tiktok` |
| `src/overlay.rs`, `src/overlay.html` | OBS overlay: local HTTP server on 127.0.0.1:17564, `/` serves the page (embedded with `include_str!`), `/events` is a Server-Sent Events stream of message JSON (`message_json`), deletes (`del`), user clears (`clearUser`) and chat clears (`clear`). A page that stops reading is dropped, never blocks the chat. Since 0.4.7 the plain link is the "same as the app" look: `sync_overlay` (app.rs) sends the app's look as `{style: {mode: "app", font, row, ppp, ts, badges, tags, ...}}` when a setting changes and `{reset: 1}` plus the open tab's messages when another tab is opened; the server keeps the look and the last 300 events and gives them to every page that connects (OBS start, refresh). Link options (size, font, fade, ...) switch the page to its own ChatIS-style look. |
| `src/net.rs` | One shared HTTP agent (ureq, platform certificate verifier, honors HTTPS_PROXY), TLS socket helper, 1x/2x image choice |
| `src/store.rs` | Emotes, badges, account and highlight words shared between threads |
| `src/update.rs` | Self-update (version.json, SHA-256 check, swap and restart; automatic only at start, a bar while running) |
| `src/settings.rs` | `%APPDATA%\FloppaStreamChat\settings.json` |
| `updates/` | What Cloudflare Pages serves: `version.json` + `FloppaStreamChat.exe` and the website **generated** by `tools/build_site.py` (never edit the HTML there by hand) |
| `tools/build_site.py`, `tools/site/` | Website generator, stylesheet and scripts (same design system as floppaboost.pages.dev, purple accent) |
| `functions/`, `wrangler.toml` | Pages Functions: `/api/live`, `/api/downloads`, `_middleware.js` (counts exe downloads; app updates have the user agent `FloppaStreamChat/<version>`); shared counter worker `kianfloppa-live`, stats name `floppastreamchat` |
| `tools/glyph_check.py` | Fails a release if UI strings contain emoji or symbol glyphs (icons are drawn with lines) |

## Rules

- No emoji or symbol glyphs in the UI; draw icons with the painter.
- Never put a busy loop or a timer that repaints continuously: everything that needs a redraw calls `images::repaint_on_tick` (or `request_repaint` for one-off events).
- Never block the UI thread on the network.
- The app must never restart itself while running (only at start).
- Public texts: say "game projects and content".

## Build and test

```
cargo xwin build --release --target x86_64-pc-windows-msvc   # Windows (since 0.4.5: MSVC, WebView2 loader linked in)
cargo test --release
cargo run --release        # Linux, for testing
FLOPPA_DEBUG=1 cargo run --release   # prints FPS and repaint causes every 5 s
```

Testing done so far: real Twitch chats (12 busy channels merged) and a real YouTube live chat on Linux under Xvfb, including scrolling, pause, tooltips, usercards, settings, the add-channel dialog and new tabs. Not tested yet: Twitch login and sending (the official Twitch app's Client ID was checked against Twitch's authorize endpoint), YouTube @handle live detection (YouTube shows a bot check to cloud servers; it works from a home connection like a browser), the Windows build on real Windows.

## Releasing

1. Bump `version` in `Cargo.toml`, set `WHATS_NEW` in `src/update.rs`, add the README changelog entry.
2. `./release.sh "plain-language patch note"`: runs the tests and the glyph check, builds the exe, copies it to `updates/`, writes `version.json` (version, SHA-256, notes, date) and `changelog.json`, regenerates the website and runs the SEO and CSP checks.
3. Commit and push to `main`. Cloudflare deploys `updates/` in about 90 seconds. Installed copies update on their next start.

Without `APK_KEYSTORE` (the key is on the owner's PC) `release.sh` builds Windows and Linux only: `version.json` then lists no Android file, so Android copies see no update (no download loop), and `updates/android.json` keeps the last APK (version, hash) for the download page. The next release with the key puts Android back.

**The owner approves every release.**

## Website (floppastreamchat.pages.dev)

- **Never move `/version.json` or `/FloppaStreamChat.exe`.**
- Pages: `/`, `/download/`, `/features/`, `/help/`, `/patch-notes/`, `/stats/`, `/privacy/`, `/legal/`, `/contact/`, `404.html`. Change texts in `tools/build_site.py`, looks in `tools/site/site.css`, then run it.
- Same standards as the other KianFloppa sites: strict security headers in `updates/_headers`, no inline scripts, `tools/seo_check.py` and `tools/csp_check.py` must pass, sitemap `lastmod` only changes when a page changed.
- Search engines (done 2026-12-12): Google Search Console verified with `updates/googlee3e2342532254b80.html` (written by the generator; never remove it) and `sitemap.xml` submitted; Bing Webmaster Tools verified with the `msvalidate.01` meta tag on the home page and `sitemap.xml` submitted; IndexNow pings changed pages on every push (`.github/workflows/indexnow.yml`).
- Cloudflare Pages project `floppastreamchat` (created 2026-12-12 through the API, GitHub source `KianFloppa/floppa-streamchat`, branch `main`, output `updates`, Durable Object binding `PRESENCE` to the `kianfloppa-live` worker's namespace).
