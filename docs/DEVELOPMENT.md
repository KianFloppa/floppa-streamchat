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
| `src/twitch/auth.rs` | Login (localhost OAuth flow, token validation), `BUILTIN_CLIENT_ID`, `SCOPES` (mod tools, channel points, follows, hype train...), `missing_scopes` (a one-time toast asks to log in again when new scopes were added) |
| `src/twitch/eventsub.rs` | Twitch EventSub over WebSocket: AutoMod held messages (Allow / Deny), restricted users' messages (mods only), follows (activity feed), own channel: channel point redemptions (reward color, name, cost; Complete / Refund only for app-made rewards), redemption status updates, built-in reward redemptions (v2), hype trains. `fmt_points` (12.5K). Tests: `cargo test eventsub` |
| `src/twitch/rewards.rs` | Channel points of your own channel (Helix): list all rewards (marks the ones this app made with `only_manageable_rewards`), create / update / delete, the queue of waiting redemptions. Twitch rule: only the app that made a reward may change it or complete / refund its redemptions. The window is `rewards_ui` / `rewards_body` in app.rs (split menu, Channel points) |
| `src/toast.rs` | Corner overlay for update checks (Windows: native popup on its own thread, WS_EX_NOACTIVATE + MA_NOACTIVATE so it never takes focus, per-monitor DPI, fade, click closes; same look and sounds as Floppa Studio's). `sound(kind)` alone for an update. Other systems: no-op |
| `src/traymenu.rs` | The tray's right-click menu drawn by the app (Floppa Studio's look, bold, DPI-aware), native popup on its own thread; `show(x, y, items, on_pick)` |
| `src/tray.rs` | Tray icon (Windows: tray-icon crate; Linux: linuxtray.rs): Show, Check for updates (quiet: tooltip, window only for an update), Quit; close-to-tray option |
| `src/linuxtray.rs`, `src/traymenu_linux.rs` | Linux tray: on KDE our own StatusNotifierItem without a menu (Plasma then passes the right click on) and the black menu as Wayland layer surfaces; elsewhere ksni. The same two files are in floppa-shot, finals-data-app and floppachat/desktop: change them together. Sizes and colours follow `traymenu.rs`. Testing without a screen: floppa-launcher docs/MAINTAINERS.md, 3.12.2 |
| `src/youtube.rs` | YouTube live chat via the chat popout's own endpoints (`live_chat` page + `youtubei/v1/live_chat/get_live_chat`), live detection from the channel's `/live` page |
| `src/kick.rs` | Kick chat: channel info from `kick.com/api/v2/channels/{slug}`, anonymous token from `web.kick.com/api/v1/realtime/auth/connection`, socket address from `.../realtime/channels/{id}/chat/connection`, Centrifugo JSON protocol (`connect`, `subscribe chatrooms.{id}.v2`, reply `{}` to `{}` pings), `App\Events\*` pushes (ChatMessage, MessageDeleted, UserBanned, ChatroomClear, Subscription, GiftedSubscriptions, StreamHost). Tests: `cargo test kick`, live: `KICK_CHATROOM=<id> cargo test live_kick_socket -- --ignored --nocapture` |
| `src/tiktok_page.rs`, `src/tiktok_page.js` | TikTok option 2 (Windows, no key): a WebView2 child page of the main window, placed outside the visible area, loads tiktok.com/@name/live; the script reads rows marked `data-e2e="chat-message"` / `"message-owner-name"` and posts them with `window.ipc.postMessage`; offline pages reload every minute; Settings can show the page over the chat to log in. Cookies in `%LOCALAPPDATA%\FloppaStreamChat\tiktok-page`. |
| `src/tiktok.rs` | TikTok LIVE chat via Euler Stream: `wss://ws.eulerstream.com?uniqueId=NAME&apiKey=KEY`, JSON frames `{"messages":[{"type":"WebcastChatMessage","data":{...}}]}` (TikTok's protobuf as JSON, schema in the npm package `tiktok-live-proto`), close codes 4404 not live / 4401 bad key / 4429 too many. Parser test: `cargo test tiktok` |
| `src/overlay.rs`, `src/overlay/` (index.html, overlay.css, overlay.js; the same files are copied to the site's `/overlay/chat/`) | OBS overlay: local HTTP server on 127.0.0.1:17564, `/` serves the page (embedded with `include_str!`), `/events` is a Server-Sent Events stream of message JSON (`message_json`), deletes (`del`), user clears (`clearUser`) and chat clears (`clear`). A page that stops reading is dropped, never blocks the chat. Since 0.4.7 the plain link is the "same as the app" look: `sync_overlay` (app.rs) sends the app's look as `{style: {mode: "app", font, row, ppp, ts, badges, tags, ...}}` when a setting changes and `{reset: 1}` plus the open tab's messages when another tab is opened; the server keeps the look and the last 300 events and gives them to every page that connects (OBS start, refresh). Link options (size, font, fade, ...) switch the page to its own ChatIS-style look. |
| `src/obsws.rs` | Small obs-websocket 5 client: `Session` (one logged-in connection: `open`, `call` a vendor request, `close`) and the one-shot `call_vendor`. Used for Floppa Studio only. Tests with a fake server: `cargo test obsws` |
| `src/studio.rs` | Working together with Floppa Studio (separate app, each works alone): writes `%LOCALAPPDATA%\FloppaStreamChat\app-path.txt` at start (Windows), reads Floppa Studio's `%APPDATA%\FloppaStudio\streamchat-link.json` (address + password, only `ws://127.0.0.1` / `localhost` is taken) to connect by itself, and one background thread (5 s sleep, repaint only on a state change) keeps one connection and calls the vendor request `streamchat_hello` every 5 s. Fallback: the address and password typed on the Instagram Live page, tried only once a password was typed, 30 s between failed tries. `installed_exe` finds Floppa Studio (its own `%APPDATA%\FloppaStudio\app-path.txt` if a later version writes one, then `%LOCALAPPDATA%\Programs\FloppaStudio`, then `Documents\FloppaStudio`) for "Open Floppa Studio" (Instagram Live page, About, tray); otherwise "Get Floppa Studio" opens floppastudio.pages.dev. Setting `studio_link` (on by default). Floppa Studio's side: docs/STREAMCHAT.md in KianFloppa/floppa-studio. Tests with a fake Floppa Studio: `cargo test studio` |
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
- While a game runs on FloppaOS (`platform::game_runs`) and the window isn't used, the tick is 100 ms and emotes move on every second one. With the tray icon on (X11 inside Wayland) only what is different goes to the screen (`window/src/soft.rs`), as in a Wayland window.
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

## Releasing (cloud, since 0.5.3)

1. Bump `version` in `Cargo.toml`, add the README changelog entry, and write the plain-language patch note (one line) into the `RELEASE` file. The app's "Updated to x" toast reads the same file (`WHATS_NEW = include_str!("../RELEASE")`).
2. Commit and push to `main`. A push that changes `RELEASE` starts `.github/workflows/release.yml`: jobs test, windows (cargo xwin, MSVC), linux (cargo zigbuild, glibc 2.28) and android (cargo-ndk, signed with the secrets `APK_KEYSTORE_B64` / `APK_KEYPASS`) run in parallel with a Rust cache, then `publish` runs `PREBUILT=1 ./release.sh "$(cat RELEASE)"`, commits `updates/` and pushes. Cloudflare Pages deploys that push. About 5 to 6 minutes in total (Windows is the slowest job, about 5 minutes).
3. Check: `https://floppastreamchat.pages.dev/version.json` shows the new version; the SHA-256 of the live exe, Linux file and APK match `updates/`. Installed copies update on their next start (or About, Check for updates).

Local releases (`./release.sh`, or `WINDOWS_FIRST=1` for Windows only) still work but need cargo-xwin and the key on the PC; don't edit `release.sh` or `tools/build_apk.sh` while they run.

Without `APK_KEYSTORE` (the key is on the owner's PC) `release.sh` builds Windows and Linux only: `version.json` then lists no Android file, so Android copies see no update (no download loop), and `updates/android.json` keeps the last APK (version, hash) for the download page. The next release with the key puts Android back.

**The owner approves every release.**

## Website (floppastreamchat.pages.dev)

- **Never move `/version.json` or `/FloppaStreamChat.exe`.**
- Pages: `/`, `/overlay/` (web overlay maker; the overlay itself is `/overlay/chat/`), `/download/`, `/features/`, `/help/`, `/limitations/` (what the platforms don't allow apps to do; keep it up to date when a platform rule changes), `/patch-notes/`, `/stats/`, `/privacy/`, `/legal/`, `/contact/`, `404.html`. Change texts in `tools/build_site.py`, looks in `tools/site/site.css`, then run it.
- Same standards as the other KianFloppa sites: strict security headers in `updates/_headers`, no inline scripts, `tools/seo_check.py` and `tools/csp_check.py` must pass, sitemap `lastmod` only changes when a page changed.
- Search engines (done 2026-12-12): Google Search Console verified with `updates/googlee3e2342532254b80.html` (written by the generator; never remove it) and `sitemap.xml` submitted; Bing Webmaster Tools verified with the `msvalidate.01` meta tag on the home page and `sitemap.xml` submitted; IndexNow pings changed pages on every push (`.github/workflows/indexnow.yml`).
- Cloudflare Pages project `floppastreamchat` (created 2026-12-12 through the API, GitHub source `KianFloppa/floppa-streamchat`, branch `main`, output `updates`, Durable Object binding `PRESENCE` to the `kianfloppa-live` worker's namespace).

## Status (2026-12-17, version 0.5.30; web version public at /web/, docs/WEB.md)

Instagram comments (Kian chose both, 2026-12-16): (1) "Log in with Instagram" is built (0.5.12, docs/INSTAGRAM.md):
Meta app 1966011194812478, Facebook Login for Business config 2150303895601162, Page token through graph.facebook.com
(where live_media is documented). Kian connected @kianfloppa 2026-12-16 (business portfolio route); comments confirmed in a real live 2026-12-16 (13:07 connected, comment shown 13:08). (2) Still open: a fallback that reads the comments from instagram.com/<name>/live in a hidden
WebView2 page like the TikTok page option (needs a second account: the broadcasting account can't watch its own live).

Done and released: Twitch, YouTube, Kick, TikTok (Euler Stream key or the TikTok page on Windows) and Instagram Live chat; OBS overlay (same look as the app) and the web overlay maker; mod tools like the official Twitch chat; sub emotes of your account; full-quality badges and emotes on hover; activity feed window; Twitch style (optional: cheer images, gift bombs as one line, colored notices; only changes those special messages); square platform icons (default since 0.5.4, existing users switched once by `settings_rev`); tray icon; Check for updates on the About page; channel points window; your own channel marked in its split; limitations page.

Released in 0.5.5 (tested on Linux against a fake Floppa Studio, `cargo test studio`): the Floppa Studio link (src/studio.rs: app-path.txt, connect by itself from Floppa Studio's link file, `streamchat_hello` every 5 s, "Open / Get Floppa Studio" on the Instagram Live page, the About page and in the tray). The Windows parts (app-path.txt, tray item) were only compiled by reading, never on Windows: the cloud Windows build is the first real compile. Open on Floppa Studio's side: write its own `%APPDATA%\FloppaStudio\app-path.txt` at start so "Open Floppa Studio" also finds a copy outside the standard folders (StreamChat already reads that file).

0.5.6: late-loading badges are looked up again (src/twitch/mod.rs `lookup_badge`, `Event::BadgesLoaded`), the usercard shows no mod buttons on yourself or the channel owner, Twitch style is on for new installs.

0.5.7: update check overlay (src/toast.rs). Windows code is compile-checked locally with `cargo check --target x86_64-pc-windows-gnu` and zig as C compiler (CC wrapper that drops `--target=`), see the web/ notes below.

Not tested on real hardware or with a real login yet (ask the owner for feedback):
- the update overlay on Windows: confirmed working by the owner (2026-12-16)
- the new tray menu (0.5.8): look, position, closing on a click elsewhere
- the real sub badges on your own messages after 0.5.6 (owner reported "SUB" in 0.5.5)
- the Floppa Studio link on a PC with a real Floppa Studio (bottom bar should say "StreamChat: connected" within 5 s; Go live without a typed password)
- the Windows tray (Show, quiet Check for updates, close to tray)
- everything that needs a Twitch login with the new scopes: sub emotes, mod tools, AutoMod, EventSub follows, the channel points window and redemptions (log out and in once in Settings, Accounts)
- Android on a phone; Kick on the owner's PC

Done 2026-12-16: glib (Dependabot) gone from Cargo.lock: it only came with tray-icon's Linux GTK part, and tray-icon is a Windows-only dependency (now 0.28 without default features). Actions on their Node 24 versions (checkout v7, upload-artifact v7, download-artifact v8).

Open ideas / to do:
- Google Search Console: request indexing for `/overlay/` and `/limitations/` (the quota was used up on 2026-12-13).

Owner's rules for this project: Windows is the most important build; work in short steps with frequent short updates; keep working on other things while a build runs; don't edit a script while it runs; never commit keys (`*.jks`, `*.pass` are in .gitignore; the Android key is on the owner's PC in Documents\CLAUDE AI CONSOLE\keys and in the GitHub secrets); new settings start off unless the owner says otherwise.
