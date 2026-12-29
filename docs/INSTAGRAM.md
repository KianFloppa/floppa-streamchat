# Instagram Live in Floppa StreamChat

## Log in with Instagram (set up 2026-12-16)

The easy way: one button in Settings, TikTok & Instagram. Code: `src/ig_login.rs` (app), `functions/api/ig/callback.js`
and `functions/api/ig/pickup.js` (Cloudflare Pages Functions of floppastreamchat.pages.dev), reader in
`src/instagram.rs`.

- Meta app "Floppa StreamChat", App ID 1966011194812478, business portfolio KianFloppa, use case "Manage messaging
  and content on Instagram". New apps can't use "API setup with Instagram login" any more, so the login is
  **Facebook Login for Business**, configuration "StreamChat comments" (ID 2150303895601162): user access token,
  permissions instagram_basic, instagram_manage_comments, pages_show_list, pages_read_engagement, business_management (added under the
  use case's "Permissions and features"). Valid OAuth redirect URI: `https://floppastreamchat.pages.dev/api/ig/callback`.
- The callback swaps the code for a user token (graph.facebook.com/oauth/access_token), makes it long-lived
  (fb_exchange_token), reads `/me/accounts` with `instagram_business_account{id,username}` and hands the app the
  Page token of the Page linked to the Instagram account. Page tokens made from a long-lived user token don't expire.
- If no Page carries the account (Facebook Login for Business keeps the Instagram accounts picked in the login on
  the login itself), the callback reads them from `debug_token` granular_scopes (instagram_basic target_ids) and
  hands the app "<instagram id>|<long-lived user token>". That token lasts 60 days; the app renews it weekly through
  `functions/api/ig/refresh.js` (fb_exchange_token needs the secret). Failed logins are stored as {error} under the
  state so the app shows them at once; a reload of the callback answers "Already done" (key "d:"+state).
- business_management (added 2026-12-16): Kian's Page and Instagram sit in his business portfolio; with "all current
  and future" chosen, /me/accounts gave 0 Pages and debug_token lists no ids, so the callback looks through
  /me/businesses (owned_instagram_accounts, instagram_accounts, owned_pages). On failure the page shows Meta's
  answers (granted permissions, errors) to see the cause.
- Viewers and joins (0.5.16): the **Chrome connector** (`extension/`, MV3; help page #connector; zip built by
  tools/build_site.py into updates/connector/). Meta's API has neither, and Instagram shows live pages only to
  logged-in people. 0.5.15 tried a hidden WebView2 page instead, but that needed a second Instagram login in a bare
  window without saved passwords (Kian 2026-12-16: "this kind of sucks"), so it was replaced: the streamer is logged
  in in their own Chrome anyway. `hook.js` (page world) listens to the page's own answers from
  `/api/v1/live/<id>/...` (heartbeat_and_get_viewer_count: viewer_count, total_unique_viewer_count,
  broadcast_status; get_comment: comments, system_comments = joins), `relay.js` hands them to `bg.js`, which posts
  them to `http://127.0.0.1:17565/instagram` (`src/connector.rs`: needs the header X-Floppa-Connector, refuses web
  page origins, max 256 KB). The app shows viewers for the first Instagram chat, joins as quiet lines (Settings,
  "Show who joined"), and the comments only when Meta's API isn't connected (else instagram.rs has them).
  Since 0.5.17 the app ships the extension's files (include_bytes). Since 0.5.19 every start writes them to
  Documents\Floppa StreamChat Connector (SHGetKnownFolderPath, so also a OneDrive-moved Documents) with a
  "Version x.y.z.txt" (Kian's wish: easy to find, says the version); the 0.5.17/0.5.18 folder
  %LOCALAPPDATA%\FloppaStreamChat\chrome-connector is kept up to date when it exists. Settings, TikTok & Instagram,
  **Install in Chrome** opens chrome://extensions in Chrome (`cmd /C start "" chrome chrome://extensions`), opens the
  folder and copies its path; Chrome allows no silent install outside the Web Store, so Load unpacked stays one click.
  Extension 1.0.3 says hello (`POST /hello`, header X-Floppa-Connector, `{v}`) at start and every minute
  (chrome.alarms), so the app shows "Installed in Chrome (version)" without a live open; the answer has the app's
  bundled version, and an older extension calls chrome.runtime.reload() (unpacked: reads the new files from disk),
  once per version (chrome.storage) and only while no instagram.com tab is open (a reload cuts content scripts off). Confirmed working on Kian's live 2026-12-16 (instagram.com/kianfloppa/live
  tab: joins and viewer count). Chrome Web Store publishing (one-click install) would need Kian's developer account.
- The reader tells tokens apart: "EAA..." (Facebook Login) goes to graph.facebook.com, "IG..." (a pasted Instagram
  Login token) to graph.instagram.com and gets refreshed weekly.
- Cloudflare Pages project `floppastreamchat`: KV `floppastreamchat-ig-login` bound as `IG_LOGIN`, variable
  `IG_APP_ID` (in wrangler.toml, which replaces dashboard variables on every deploy), secret `IG_APP_SECRET` (set by Kian in the dashboard 2026-12-16; secrets survive deploys; never in the repo or chat). Login works (Kian connected @kianfloppa 2026-12-16, through the business portfolio route: token "<ig id>|<user token>").
- Needs: an Instagram creator or business account linked to a Facebook Page. While the Meta app is unpublished
  (development mode), only people with a role in the app (Kian as admin) can log in; other streamers need Meta's App
  Review for the four permissions.

The manual way below stays as the fallback.

Instagram has no open live chat like Twitch or Kick. Floppa StreamChat reads the comments of **your own** Instagram
Live through Instagram's official API, with a token from **your own** free Meta app. Nothing goes through a
Floppa server: the app talks to `graph.instagram.com` directly, and the token stays on your PC
(`settings.json`, field `ig_token`).

## What you need

- An Instagram **professional account** (Business or Creator).
- The ability to go live from a PC: Instagram's **Live Producer** (instagram.com, Create, Live video) gives a
  stream URL and a stream key for every broadcast. Instagram decides who gets it (follower count, account standing).

## One-time setup (about 5 minutes)

1. Open **developers.facebook.com**, log in with Facebook and press **My Apps, Create app**.
2. Use case: **Manage messaging and content on Instagram**. App type: Business. Any name works (for example
   "StreamChat Kian"). No business portfolio is needed.
3. In the app, open **Instagram, API setup with Instagram business login**.
4. Under **Generate access tokens**, press **Add account** and log in with your Instagram account. Allow the
   permissions it asks for (basic profile and comments).
5. Press **Generate token** next to your account and copy it.
6. In Floppa StreamChat: **Settings, TikTok & Instagram, Comments in the chat**, paste the token (**Paste** button).
7. Add your account as a chat: the **+** of a tab or **Add or change chats** (split menu), field **Instagram Live**, `@youraccount`.

The app does not need to be published or reviewed: an app in development mode can read the accounts that were
added in step 4 (Meta calls this Standard Access).

## How it works

| What | How |
|---|---|
| Who am I | `GET /me?fields=user_id,username` once at start |
| Am I live | `GET /{user-id}/live_media?fields=id,comments{...}`: empty when not live |
| Comments | from the same request, every 4 s while live, every 30 s when not live |
| Token | lasts 60 days; renewed with `GET /refresh_access_token?grant_type=ig_refresh_token` once it is 7 days old |
| Errors | not allowed for this token (3, 100): says so and tries again in 10 minutes; token errors (190, 10, 200) show "Not connected" above the chat with a button that opens Settings, TikTok & Instagram; rate limits (4, 17, 32, 613) slow down |

Read-only: the app never comments, deletes or moderates on Instagram.

## Going live with Floppa Studio

Settings, TikTok & Instagram, **Every time**: paste the stream URL and the key from Live Producer and press **Go live**.
StreamChat logs in to Floppa Studio's obs-websocket, sets the server and key of the multistream output named in the
field (default `Instagram`) and starts it. **Stop** stops that output. The key changes with every broadcast, so it is
not saved.

**Connecting (same PC):** nothing to set up. While Floppa Studio's WebSocket server runs with a password, Floppa
Studio keeps its address and password in `%APPDATA%\FloppaStudio\streamchat-link.json` (your own Windows user
folder; the server only takes connections from this PC). StreamChat reads that file ("Connect to Floppa Studio on
this PC by itself", on by default), so there is no password to copy, and it says hello every 5 seconds so Floppa
Studio's bottom bar shows "StreamChat: connected". The Instagram Live page shows the state with a dot. Only an
address on this PC (`ws://127.0.0.1` or `localhost`) is taken from the file.

**Fallback:** with the option off, or when there is no link file, Go live uses the address
(`ws://127.0.0.1:4455`) and password typed under "Address and password" (password from Floppa Studio's Tools,
WebSocket Server Settings).

The two apps stay separate: each one works fully without the other.

## When something is wrong

- "Not connected: Instagram refused the token" or "needs an Instagram access token": paste a new token (step 5). Tokens end after 60 days of not using the app.
- No comments while live: Live Producer broadcasts only show up in the API while they are on air; comments can
  take a few seconds.
- "Instagram doesn't give live comments to this token": Meta's `live_media` page shows only the Facebook Login
  host (`graph.facebook.com`), while its IG User page lists `live_media` for both login types. If a real broadcast
  gives this message, the next step is the Facebook Login way (a Facebook Page linked to the Instagram account).
  Not tested with a real broadcast yet (2026-12-14).
- The Meta app's pages move sometimes. Checked 2026-12-14.

## Meta keeps listing an ended live (0.5.19)

On 2026-12-16 live_media still returned the 13:07 live (id 18163568182511967, 15 comments at 13:43, 0 at 14:19) more
than an hour after it ended, so the chat kept showing "live". The reader now asks for `timestamp` too and counts a
listed live as ended when nothing new happened for 20 minutes (its start, its newest comment, or a comment seen by
the app): status "Offline (your last live is still listed by Instagram, ...)", polled every 30 s; a new comment or a
new live id makes it live again at once. The Chrome connector's viewers still count during such a quiet stretch
(app.rs ignores that status for its "API says offline" check). If Live Producer still shows the live, ending it
there ends it for Meta too.

