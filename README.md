# Floppa StreamChat

Twitch, **YouTube, Kick, TikTok and Instagram** live chat in one window, in the style of [Chatterino](https://chatterino.com), written in Rust.

**Download: https://floppastreamchat.pages.dev** (Windows 10/11: one `.exe`, no installer, no admin rights. Linux x86-64: one file built against glibc 2.28, X11 and Wayland, adds itself to the app menu. Android 8+: an APK for 64-bit phones. All of them can update themselves, if you allow it).

## Features

**Chat sources**
- **Twitch**: anonymous reading (no login), or log in to send, reply and moderate. One WebSocket connection serves every channel. The last 200 messages load when a channel opens (recent-messages.robotty.de, like Chatterino; can be switched off).
- **YouTube**: no API key and no quota. Add a channel as `@handle`, channel link or `UC...` id and it connects by itself whenever the channel goes live (checks every minute), or paste a video link. Read-only. Super Chats, Super Stickers, memberships, gifted memberships, member badges, owner/moderator tags, channel emojis, deleted messages.
- **Kick**: no login. Add a channel by name or kick.com link. Reads Kick's realtime chat (the same service kick.com uses: an anonymous connection token, then the channel's chatroom). Kick emotes, 7TV emotes for Kick accounts, subscriber badges with the channel's own images, moderator/VIP/OG/founder badges, name colors, replies, subs, gifted subs, hosts, deleted messages, bans and chat clears. Read-only.
- **TikTok LIVE**: add a user as `@name` or a tiktok.com link. TikTok has no public chat API, so chat is read through [Euler Stream](https://www.eulerstream.com)'s WebSocket service with the user's own free API key (Settings, TikTok & Instagram). Comments with emotes and badges, gifts with their diamond value (one line per finished streak), subscriptions, follows, deleted comments and the viewer count. Read-only.
- **Instagram Live** (Windows and Linux, your own account): comments come through Instagram's official API (Instagram API with Instagram Login) with an access token from your own free Meta app, pasted in Settings, TikTok & Instagram. The app polls your live broadcast's comments every 4 seconds while you are live (every 30 seconds when not), and renews the 60-day token by itself after 7 days. Setup: [docs/INSTAGRAM.md](docs/INSTAGRAM.md). The same page has **Go live** for Floppa Studio: paste Live Producer's stream URL and key, and it sets them on Floppa Studio's vertical Instagram output and starts it through obs-websocket (Aitum's `set_output_target` request). Read-only.
- **OBS chat overlay**: the app serves a transparent chat page on `http://localhost:17564/` (local only) and pushes every new message to it (Server-Sent Events). Add it as an OBS Browser source. Same look and link options as [ChatIS](https://chatis.is2511.com) (`fade`, `size` 1-3, `font` 1-12, `shadow` 0-3), plus `tags=0`, `badges=0`, `bots=0`, `demo=1`. Set up and copy the link in Settings, OBS overlay; it can show every tab or one tab's chats. Deletes, timeouts and clears are removed from the overlay too.
- **Merged splits**: any mix of Twitch, YouTube, Kick, TikTok and Instagram sources in one split, ordered by time, with small `TW` / `YT` / `KK` / `TT` / `IG` tags.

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
- Profiled with 12 busy Twitch channels + one YouTube chat: the app's own code was about 3 % of its CPU time; the rest was drawing (done by the GPU on Windows).
- Linux: the processor draws the window (`window/`), and only the parts that changed. No graphics driver is loaded, which takes more memory than the whole app, and none of the graphics card's memory is used. Settings, Behavior, Renderer: OpenGL switches back to the graphics card.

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
- `%LOCALAPPDATA%\FloppaStreamChat\app-path.txt`: where the app is, so Floppa Studio's "Open Floppa StreamChat" finds it (Windows)

## Changelog

### Web version (2026-12-16, floppastreamchat.pages.dev/web/)
- The app in the browser, nothing to install: Twitch, YouTube, Kick and TikTok chat in tabs and splits, Twitch login, usercards with mod tools (delete, timeouts, ban), highlights with a mention sound, an emote picker and platform icons. Kick comes through a small relay (worker `floppastreamchat-kick`, `relay/kick.js`), because Kick doesn't let other websites read its chat. Details: docs/WEB.md.

### 0.5.32 (2026-12-27)
- Linux: connects to Floppa Studio by itself, like on Windows (`~/.config/FloppaStudio/streamchat-link.json`, needs Floppa Studio 0.8.5), and "Open Floppa Studio" finds it. Studio's bottom bar then says "StreamChat: connected" and can open this app.

### 0.5.31 (2026-12-23)
- Linux: a tray icon with the same black menu as on Windows: Show Floppa StreamChat, Check For Updates, Exit. "Closing the window keeps the app running in the tray" works there too (Settings, Behavior). On KDE Plasma the menu is the app's own (src/linuxtray.rs, src/traymenu_linux.rs, the same code as the Floppa Launcher's); GNOME and other desktops draw tray menus themselves, with the same words. With the tray icon on, the window runs through Xwayland, because a Wayland window can't hide or come back.
- Linux: Check For Updates answers with a desktop notification.

### 0.5.30 (2026-12-17)
- OBS overlay, own look: the example messages (`demo=1`, for placing the overlay) show the platforms' icons and Twitch's real moderator, subscriber and VIP badges instead of text chips. If a platform icon can't load, the text tag takes its place.
- The website's chat overlay (floppastreamchat.pages.dev/overlay/) shows platform icons by default too, with "Text tags instead of icons" as an option (`tagtext=1`).

### 0.5.29 (2026-12-17)
- Fixed: a TikTok LIVE that ended wasn't noticed (Euler Stream sometimes just goes quiet), so the viewer count stayed. While live, the app now asks TikTok once a minute whether the LIVE is still on. When it ended: "TikTok LIVE ended" in the chat, the status says "Stream ended" and the viewer count goes away. If TikTok doesn't answer, 90 seconds without any message reconnects.

### 0.5.28 (2026-12-17)
- Tabs are sorted by **most live viewers** by default (all chats of a tab together; offline tabs keep their order). Right-click a tab, **Sort tabs**: Most viewers first, Custom order, Last edited first or First edited first.
- **Custom order**: drag a tab to move it. Dragging while another sort is on keeps the order you see and switches to the custom order.
- The order is only updated while the mouse isn't on the tab bar, so a tab never jumps away under the cursor. Ctrl+Tab and Ctrl+1 to 9 follow the order you see.

### 0.5.27 (2026-12-17)
- Fixed: sending to Kick from the app failed. The app looked up the channel at Kick first, and Kick refused that (Kick's website blocks direct requests from some PCs, and its official lookup needs a permission the login doesn't ask for). It now uses the channel id the chat reader already has, like the web version does.
- A failed send is now written to the log too.

### 0.5.26 (2026-12-17)
- **Send to** chooser: in a split with chats on several platforms you're logged in to, the button in front of the message box shows where a message goes and opens a list: Twitch, Kick, YouTube, or **All chats at once**. Alt+S switches. Twitch commands like /ban only go to Twitch.
- **Log in with YouTube**: send messages to YouTube live chats (Settings, Accounts). Same in the web version.
- Settings, Accounts redone: one card per platform (Twitch, Kick, YouTube, TikTok, Instagram) with icon, status and its button; the Twitch extras (own application, token) are folded away under "Other ways to log in".

### 0.5.25 (2026-12-17)
- Kick chat works on PCs where Kick's website refuses the app ("Could not reach Kick (HTTP 403)", Kick's bot protection): the app then reads the chat through Floppa StreamChat's own Kick relay, the same one the web version uses. Sending looks up the channel through Kick's official API with your Kick login.

### 0.5.24 (2026-12-17)
- Sending to Kick: Settings, Accounts, "Log in with Kick". Kick chats then get a message box; in a split with Twitch and Kick, the platform icon in front of the message box switches where the message goes, and Reply on a Kick message answers on Kick. Same in the web version (Settings, Kick account). How it works: docs/KICK_LOGIN.md.

### 0.5.23 (2026-12-16)
- Channel points: the right-click menu of a redemption says "Redemption completed" or "Points refunded" once it was handled (here, in another app or on Twitch) instead of offering Complete and Refund again.
- Tray icon library updated (tray-icon 0.28); its old Linux GTK part, which the Windows app never used, is gone from the project (GitHub's security warning about `glib`).

### 0.5.22 (2026-12-16)
- Alerts for Floppa Studio carry the platform's icon too (with "Platform icons" on, the default), so the alert cards in Floppa Studio 0.7.5 show the Twitch / YouTube / TikTok icon instead of TW / YT / TT. The overlay server always hands out the five platform icons.

### 0.5.21 (2026-12-16)
- Platform icons everywhere by default: the chat headers (the row with the channel name), the viewer tooltip, the activity feed, the user card, the OBS overlay and Floppa Studio's native chat show the Twitch, YouTube, Kick, TikTok and Instagram icons instead of TW / YT / KK / TT / IG. Settings, Appearance, "Platform icons" off brings the text tags back everywhere; the text also shows while an icon is still loading. Overlay link option `tagtext=1` keeps text tags in one overlay.

### 0.5.20 (2026-12-16)
- Floppa Studio's new native chat source ("StreamChat chat (native)", Floppa Studio 0.7.3) shows this app's chat without a browser source. The overlay server now also hands it the emote and badge pictures (`/img`: only pictures of messages it sent, from the app's cache, already decoded), so Floppa Studio never fetches them from the internet itself.

### 0.5.19 (2026-12-16)
- Settings: new page **TikTok & Instagram** with everything for both (TikTok's Euler key or page, Instagram's login, connector and joins). Accounts is only Twitch, YouTube and Kick now.
- Chrome connector: always in **Documents\Floppa StreamChat Connector** (with a "Version 1.0.3.txt" that says which version), written at every start. **Install in Chrome** opens Chrome's extensions page and the folder and copies the path; the app shows "Installed in Chrome" with the version. From connector 1.0.3 on it updates itself within a minute (when no Instagram tab is open), no Chrome restart.
- Instagram: no stuck "live" any more. Meta sometimes keeps listing a live long after it ended; a listed live with nothing new for 20 minutes now counts as ended (a new comment or a new live makes it live again at once).

### 0.5.18 (2026-12-16)
- Instagram: the viewer count from the Chrome connector goes away when the connector stops sending for 45 seconds (live ended or its Chrome tab closed), and the chat says when it connects and stops. With Meta's API connected, a live it says is over gets no leftover viewers from an open page.
- Alerts for Floppa Studio: Settings, OBS overlay, "Alerts for Floppa Studio": subs, gifts, raids, bits, follows, Super Chats and TikTok gifts of your own channels go to Floppa Studio's native "Stream alerts" source (coming in the next Floppa Studio beta), with a "Send a test alert" button.

### 0.5.17 (2026-12-16)
- Chrome connector setup from the app: Settings, Instagram Live, **Set up** puts the connector into its own folder, opens it and copies the path, so adding it in Chrome is three clicks. The app keeps it up to date and says when Chrome needs a restart for a new connector.
- Clearer Instagram Live settings: Comments, then Viewers and joins with a status dot.
- The connector only sends what is new (a changed viewer count, new joins and comments).

### 0.5.16 (2026-12-16)
- Instagram Live viewers and joins now come from the free **Floppa StreamChat Connector for Chrome**: it reads them (and the comments) from your live in your own Chrome, where you're logged in already, and sends them to the app on your PC. No extra login and no extra window. Setup: Help page, Instagram Live. The hidden Instagram page from 0.5.15 is gone.

### 0.5.15 (2026-12-16)
- Instagram Live **viewers and joins** (Windows): Meta's API only gives the comments, so the app can now read the viewer count and who joined from Instagram's own live page, opened hidden in the background (no video, no pictures). Turn it on in Settings, Instagram Live; the first time, log in to Instagram once on that page. "Show who joined" can be turned off.

### 0.5.14 (2026-12-16)
- TikTok: while you're not live, the minute-by-minute check no longer flashes "TikTok is not connected yet" above the chat. It stays on "Offline" until the stream starts.
- Instagram: the log (Settings, About) now says which account is read and what Instagram answers, to find problems faster.

### 0.5.13 (2026-12-16)
- Log in with Instagram also finds Instagram accounts that you pick directly in Meta's login (not only ones linked to a Facebook Page). Such a login is renewed by itself every week, so it doesn't run out.
- If the login fails, the app shows why at once instead of waiting. Reloading the login tab afterwards no longer breaks anything.

### 0.5.12 (2026-12-16)
- Settings, Instagram Live: **Log in with Instagram**. One button opens Meta's login in your browser (through Facebook: your Instagram has to be a creator or business account linked to a Facebook Page, and you tick that Page). After the login the comments connect by themselves, no Meta app or token of your own needed. The token from this login doesn't run out.
- Pasting a token from your own Meta app still works (under "Or connect with a token").

### 0.5.11 (2026-12-16)
- Settings, Instagram Live is only about the comments now. Going live happens in Floppa Studio, where the Instagram output takes the stream key, once with a persistent key. So the page has no Go live, no WebSocket address and password, and no setup section any more.
- Connecting the comments: one status line, then steps with buttons that open the right Meta pages (Create a Meta app, Open your apps) and the token field with Paste. The "Log in with Instagram" button follows once Floppa StreamChat's Meta app exists.
- The switch "Connect to Floppa Studio on this PC by itself" moved to the About page.

### 0.5.10 (2026-12-16)
- Settings, Instagram Live: short instead of a wall of text. On top what you do every time (Floppa Studio status, Stream URL and key with Paste, Go live and Stop), then one status line for the comments ("Connected" / "Not connected") with the token folded away, and the one-time setup (output name, connecting by itself, address and password) folded at the bottom.

### 0.5.9 (2026-12-16)
- Fixed for good: the window opened a bit bigger or smaller and a bit shifted on every start when it was on a monitor with other scaling than the main screen. Moving it there made Windows rescale it (WM_DPICHANGED), and that changed size was saved again. Now the saved rectangle is set twice (once the window is on that monitor, the size stays exact), and for 2 seconds after start the window is put back if it moves by itself; nothing is saved during those 2 seconds, and holding the mouse button (moving it yourself) ends them.

### 0.5.8 (2026-12-16)
- Tray menu: the app's own menu (src/traymenu.rs, native popup on its own thread) in Floppa Studio's look: true black, larger bold text, a highlight under the mouse, opens above the mouse inside the screen, closes on a click elsewhere or Escape. Same order and words as Floppa Studio's tray: Show Floppa StreamChat, Open / Get Floppa Studio, line, Check For Updates, Exit.

### 0.5.7 (2026-12-16)
- Check for updates (About page, tray): "up to date" and "couldn't check" show a small overlay in the corner of the screen the mouse is on (src/toast.rs: native Win32 popup on its own thread, no focus, Floppa Studio's OLED look, Windows notification sound, fades out, click closes; works while the app is hidden in the tray) and the small popup in the chat too. An update keeps the update bar, with the update sound.

### 0.5.6 (2026-12-16)
- Badges that load late: a Twitch badge whose image wasn't known when its message came in (the channel's sub badges load a moment after joining; your own messages took their badges at that moment) keeps its key (`Badge::key`) and is looked up again when the message is measured (`twitch::lookup_badge`, channel first, then global). `Event::BadgesLoaded` re-measures after channel or global badges load. Same in the OBS overlay. Unknown badges without an image stay hidden instead of being dropped, so they show once known. Test: `cargo test badge_tests`.
- Usercard: on yourself it says "This is you" (and "the owner of this channel" in your own channel) instead of timeout, ban, warn, shoutout, mod and VIP buttons; on the channel owner, moderators see "can't be moderated".
- Twitch style is on for new installs (existing settings keep their choice).

### 0.5.5 (2026-12-16)
- Floppa Studio link (src/studio.rs): when Floppa Studio runs on the same PC, StreamChat connects by itself with the address and password Floppa Studio leaves in `%APPDATA%\FloppaStudio\streamchat-link.json` (only `ws://127.0.0.1` / `localhost` is taken), so Instagram Go live needs no copied password, and it calls `streamchat_hello` every 5 s so Floppa Studio's bottom bar shows "StreamChat: connected". Settings, Instagram Live: "Connect to Floppa Studio on this PC by itself" (on) with a status dot; the typed address and password stay as the fallback.
- `%LOCALAPPDATA%\FloppaStreamChat\app-path.txt` is written at every start (Windows), so Floppa Studio's "Open Floppa StreamChat" works.
- "Open Floppa Studio" / "Get Floppa Studio" on the Instagram Live page, the About page and in the tray menu.
- Instagram Live page: step 1 points to Settings, Multistream, Output in Floppa Studio.

### 0.5.4 (2026-12-16)
- Channel points (src/twitch/rewards.rs): split menu, Channel points opens a window for your own channel with all rewards (color, cost, paused / off), the queue of waiting redemptions with Complete / Refund, and New reward / Edit / Pause / Turn off / Delete for rewards made in the app. Twitch only lets the app that made a reward change it or complete and refund its redemptions, so dashboard rewards are listed read-only and their chat lines have no Complete / Refund.
- Own channel: accent line and a YOUR CHANNEL tag in the split header; redemptions in the reward's own color with name and cost (12.5K style); EventSub also gets redemption status changes and built-in rewards (emote unlocks, highlight, sub-only message, gigantify, message effects; v2). The IRC copy of a redemption is skipped while EventSub delivers it.
- Other channels: messages with custom-reward-id are marked "Redeemed a reward with channel points"; Gigantify an Emote shows the emote big (112 px); message effects (Simmer, Rainbow Eclipse, Cosmic Abyss) get a colored background.
- Square platform icons are on by default, also for existing users once (settings_rev migration); they can still be turned off.
- Input row: the text box fills the space up to the emote and send buttons (no gap at the right edge); the character counter sits inside the box while typing.
- Site: new /limitations/ page (what Twitch and TikTok don't let apps do: points balance, redeeming, bonus chest, dashboard rewards, drops, voting), linked in the footer, help page and the app's About page.

### 0.5.3 (2026-12-16)
- Send button next to the emote button (drawn arrow, bright when there is text).
- Tray: Check for updates works quietly (tooltip says when you're up to date; the window only comes up for an update).
- Square platform icons: an icon that was still downloading when a message arrived is now drawn once it's there (before, early messages never showed it).
- TikTok page reader: right after each reload (every minute while offline) TikTok's page can look like a login / check page for a moment; that's only believed after 12 seconds, so the "not connected" note no longer flashes.
- Releases build in GitHub's cloud (.github/workflows/release.yml): Windows, Linux and Android at the same time, started by pushing the RELEASE file.

### 0.5.2 (2026-12-16)
- Windows tray icon (tray-icon crate): click shows the window; menu with Show, Check for updates, Quit. Optional (Behavior): closing the window keeps the app in the tray. The window is shown/hidden through its handle (ShowWindow), which works while it's hidden.
- About page: Check for updates, Update now / Restart now, patch notes link. Activity feed window (split menu), full-quality badges and emotes on hover, optional square platform icons (Appearance). Linux and Android builds of 0.5.1's features.

### 0.5.1 (2026-12-16)
- Your own sub emotes (and every other emote your Twitch account owns) work in your own messages, the emote picker ("Your Twitch emotes") and Tab completion: loaded from Helix `chat/emotes/user` (new scope `user:read:emotes`; the app asks for one new login).
- Moderator tools through Helix: typed commands `/timeout name 10m`, `/ban`, `/unban`, `/warn`, `/slow 60`, `/slowoff`, `/followers 30m`, `/subs`, `/emoteonly`, `/uniquechat` (and `...off`), `/clear`, `/shield`, `/announce`, `/raid`, `/unraid`, `/shoutout`, `/mod`, `/unmod`, `/vip`, `/unvip`; a "Moderate #channel" menu in each split; Warn and Shoutout on user cards, mod / VIP in your own channel.
- EventSub (WebSocket): AutoMod held messages (right-click Allow / Deny), messages of restricted suspicious users (only moderators see them), channel point redemptions in your own channel (reward color, name and cost; Complete / Refund for rewards made in the app), built-in reward redemptions, redemption status changes, hype trains. The Channel points window (split menu) manages your rewards and queue. What the platforms don't allow is on https://floppastreamchat.pages.dev/limitations/.
- Optional "Twitch style" (Appearance): animated cheer images with their amounts, gift bombs as one line, colored sub, bits, raid and announcement notices.
- OBS overlay with the plain link: transparent background by default (it used the app's dark background), no alternating lines when transparent.

### 0.5.0 (2026-12-14)
- **Instagram Live** (Windows and Linux): new Settings page **Instagram Live**. Paste the stream URL and key from Instagram's Live Producer and press **Go live**: the app logs in to Floppa Studio's obs-websocket, sets them on its Instagram output (Aitum's `set_output_target`) and starts it; **Stop** stops it. The key is not saved (it changes every broadcast).
- Instagram comments in the chat: add your account in Change channels (field **Instagram Live**, `IG` tag, pink). They are read through Instagram's official API with an access token from your own Meta app (pasted on the same page; renewed by the app after 7 days). Setup: [docs/INSTAGRAM.md](docs/INSTAGRAM.md). Not yet tested with a real broadcast; if Instagram refuses live comments for this token type, the chat says so plainly.
- Small obs-websocket 5 client (login with password, vendor requests), tested against a fake server.

### 0.4.12 (2026-12-14)
- Fix: TikTok chat with the Euler key showed names with empty messages. Euler names the text "comment"; only "content" was read. Gifts and viewer counts read TikTok's own field names too now ("giftDetails", "viewerCount"), and the first message of each kind is written to the log with its fields, so a format change is easy to spot.
- Switching TikTok between the Euler key and TikTok's page says so in every TikTok chat ("switched to your Euler Stream key. TikTok's page is closed.") and closes the old way completely: its reader stops, the hidden page and its WebView2 close, and its old status and viewers are dropped.
- The viewers tooltip says "live" for a live chat without a count yet, and "not connected" for one that needs you, instead of "offline".

### 0.4.11 (2026-12-14)
- Viewers color-coded: every live chat shows its own viewer count in its platform's color right next to its tag ([TW] 2 [YT] 3 [TT] 2), the total at the end. The tooltip lists each chat on its own colored line with its viewers and its title or status.
- TikTok gifts with option 2 (TikTok's page) show in the chat, highlighted in TikTok pink: "Name sent Rose x5". A gift streak shows once, with its final count, 3 seconds after it stops. (TikTok gives gift rows no marker of their own, so rows with a gift picture, "x5" or "sent" count as gifts.)

### 0.4.10 (2026-12-14)
- The version is always in sight: in the window title ("Floppa StreamChat 0.4.10") and next to the gear in the tab bar (click it for what is new).

### 0.4.9 (2026-12-14)
- Fix: TikTok without a key (option 2) could stay at "still loading" and never connect. The reading script could stop at its first line when WebView2 ran it before the page existed, so no chat arrived. The app now asks the page itself every 1.5 seconds for new lines (no page-to-app messages needed), the script waits for the page, and errors go to the log ("tiktok page ...: reading works" once it reads).
- The hidden TikTok page keeps running at full speed while out of sight (Chromium's slow-down for hidden pages is off for it, and the page is told it is visible).

### 0.4.8 (2026-12-14)
- A TikTok chat that is still connecting says so above the chat ("not connected yet: TikTok's page is still loading"), so an empty TikTok chat is never mistaken for a quiet one.
- TikTok's page (option 2) never takes the keyboard any more: typing in Change channels or the chat box could go to the hidden page when it loaded or reloaded. A shown TikTok page also hides when Change channels, Settings or a user card opens, so it can't cover them.
- The shown TikTok page has its own bar (no more text over the tabs) and is zoomed out to fit the window, so the whole page with its chat is visible.
- TikTok names with badges ("Nr. 1", levels) no longer put the badge text in front of the message.

### 0.4.7 (2026-12-14)
- A chat that is not connected says so: its tag in the header is dimmed and outlined, a note above the chat says what is missing, with a button that fixes it (TikTok without a key: **Connect without a key** starts TikTok's own page in the background; a TikTok login or check: **Show the TikTok page**, which hides again by itself once the chat is there; a refused key: **Open Settings, Accounts**). A short note pops up once, and the split menu has **Connect ...** too.
- A TikTok chat that shows offline while the other chats of the split are live gets a note too (it may want a login or a check), with **Hide**.
- The split menu is never cut off at the bottom of the window: it scrolls when the window is short, and only offers the moves and merges that are possible.
- The OBS overlay looks exactly like the app now (**Same as the app**, the new default, plain link `http://localhost:17564/`): it shows the tab that is open in the app, all its chats in one list, with the app's font size, timestamps, badges, platform tags, name colors, highlights, rows and deleted messages, in real pixels like the window. Changing a setting or opening another tab updates the overlay right away; the link never changes. When OBS starts or refreshes, the overlay gets the last messages at once. Option: transparent background. The ChatIS-style look with link options stays as **Own look**.
- One connection for both: the app reads each chat once and feeds the window and the overlay from it (TikTok's page too).
- Window size and place are saved right after every move or resize (before, only on a clean exit, so an update or shutdown could lose them). The window is only moved back to the main screen when its title bar is on no monitor at all; partly off an edge or across two monitors stays as it is.

### 0.4.6 (2026-12-14)
- TikTok viewers with option 2 too (read from the page), counted in the split's viewers and the total.
- A name that is the same on several platforms shows once: **[TW][YT][TT] kianfloppa**, also in tab titles.
- TikTok option 2 is chat only: the live video, pictures, sounds and fonts of the TikTok page are refused before they download (WebView2 request filter, also for the page's workers), everything but the chat is hidden, animations are off and the page runs in low-memory mode. Only TikTok's scripts (cached after the first start) and the chat requests load.

### 0.4.5 (2026-12-14)
- TikTok chat without an Euler Stream key (Windows): **Settings, Accounts, TikTok LIVE, option 2** reads the chat from TikTok's own LIVE page, which the app opens hidden inside its window (WebView2, video paused). Names and messages only (no badges or gift values), and it can break when TikTok changes its page, so the Euler key stays option 1 (recommended). If TikTok asks to log in, **Show the TikTok page** and log in once; the login is kept.
- An empty TikTok chat links to the chat on tiktok.com.
- The Windows exe is now built with MSVC (cargo-xwin), so the WebView2 loader is part of the one exe.

### 0.4.4 (2026-12-14)
- Merge splits: the split menu has **Merge into the split on the left**, **Merge into the split on the right** and **Merge all splits of this tab**. The merged split keeps every message, in time order.
- An empty chat says why it is empty, under "No messages yet": for example "TikTok kianfloppa: Needs a free Euler Stream key" or "Offline (connects when the stream starts)".

### 0.4.3 (2026-12-14)
- The add-channels window is never bigger than the app window: on a small window its fields scroll, the title and OK stay visible.
- TikTok: when the Euler Stream key is missing, the window shows **Get my free key** (opens your Euler Stream dashboard), **Sign up free**, a key field and a **Paste** button. A new key connects TikTok right away. Android stays at 0.4.2 this time (its APK is signed on the owner's PC).

### 0.4.2 (2026-12-13)
- Without a Twitch login, viewer counts (with title and game) and user card profiles (picture, followers, join date) come from the public ivr.fi Twitch API; with a login, from Helix as before.

### 0.4.1 (2026-12-13)
- Free web chat overlay maker on the site (`/overlay/`): Twitch chat straight from the browser (anonymous IRC WebSocket) and TikTok LIVE through Euler Stream, BTTV/FFZ/7TV emotes and badges (ivr.fi), live preview, copy-link. YouTube and Kick need the app (their chat can't be read by other websites).
- Overlay options for app and web: outline (`stroke=1-4`), slide-in (`animate=1`), capital letters (`caps=1`), hide !commands (`commands=0`), hide users (`hide=a,b`), max lines (`max=`). The overlay is now shared files (`src/overlay/`) used by the app and the site.

### 0.4.0 (2026-12-13)
- Viewer counts for every platform: YouTube ("watching now" through `updated_metadata`), Kick (channel info every 2 minutes), TikTok (room viewer count), Twitch (Helix, when logged in). A split with several live chats shows one total (option in Appearance, on by default) with the breakdown in the tooltip.
- Updates found while the app runs are downloaded and checked in the background; the bar then shows **Restart now**, which only swaps the files and restarts.
- Less GPU while gaming: emote animations run at 12.5 fps instead of 25 while the window isn't focused (Behavior, on by default).
- YouTube live detection also reads page variants without the player data block.
- Fixed: one-word Twitch messages (sent without the IRC `:` marker, like `PRIVMSG #chan gg`) showed only the name.
- New: Android APK (arm64, Android 8+): the same Rust app as a NativeActivity (`android_main` in `src/lib.rs`), OpenGL ES renderer, finger scrolling with flick, margins that keep the UI out of rounded screen corners, links through an Android intent, Mozilla root certificates (webpki-roots), "Update now" opens the new APK. Built by `tools/build_apk.sh`.
- The app is now a library (`src/lib.rs`) used by the desktop program (`src/main.rs`) and the Android app.
- New: Linux build (`FloppaStreamChat-linux-x86_64`, glibc 2.28 via cargo-zigbuild, X11 + Wayland), with self-update (`linux` entry in version.json), desktop entry and icon, notification sound through canberra/paplay.
- New: welcome window on first start: new users pick their own chats; KianFloppa's chat is only an optional "try it" link. Existing settings are kept.
- Update bar: one short line ("Update X ready, you have Y") with the buttons always visible and the notes on hover. Settings is a gear icon; the account name moved into its tooltip. "1 viewer" instead of "1 viewers".
- New: OBS chat overlay (Settings, OBS overlay). A local web page (127.0.0.1 only) with the merged chat of every platform, styled like ChatIS (Open Sans 800, size/font/shadow presets with the same numbers, fade-out), larger emote and badge files on the overlay with fallback, zero-width emotes stacked, deletes and bans removed live, optional bot filter, demo mode for placing it.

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

## Support

Floppa StreamChat is free and open source, with no ads and no account. If it helps you, you can support the work on [Patreon](https://www.patreon.com/c/kianfloppa).

More free tools: [Floppa Boost](https://floppaboost.pages.dev) (Windows 11 tuning for THE FINALS), [Floppa Crosshair](https://floppacrosshair.pages.dev) (crosshair overlay), [Floppa Chrome](https://floppachrome.pages.dev) (Chrome privacy and speed switches).

## License

MIT, see [LICENSE](LICENSE). Emoji graphics: [Twemoji](https://github.com/jdecked/twemoji), CC-BY 4.0. Not affiliated with Twitch, YouTube, Google or Chatterino.

## Website
- Website pictures of the app are real screenshots of the real app, never drawn windows, and with a neutral background: no game image at all, also not from his own games (Kian, 2026-12-27). How: `tools/app_ads/README.md` in kianfloppa-socials, "Website screenshots".
