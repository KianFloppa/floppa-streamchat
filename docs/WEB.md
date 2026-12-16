# Floppa StreamChat in the browser (work in progress, branch `web`)

Owner's decision (2026-12-16): a real web app (normal page with the app's look, reusing the overlay's chat drawing),
not the Rust app as WebAssembly. YouTube and Kick are included when the relay works.

## Tested 2026-12-16 (preview of branch `web`, Cloudflare Pages)

| What | Result |
|---|---|
| Twitch chat (IRC over WebSocket), BTTV/FFZ/7TV, recent-messages | works straight from the browser (the overlay already does it) |
| Twitch login | implicit grant (`response_type=token`) back to the web page; token only in the browser. Needs the web address as a second OAuth Redirect URL in the Twitch app (client id `mlrc7ldr84h49lmanwnjdutqdeb5zr`, dev.twitch.tv console): the owner adds it |
| YouTube | `functions/api/relay/youtube.js` from Cloudflare works: `?find=@LofiGirl` found the live, `?open=` gave key, client version, continuation and 49 chat actions, POST poll works |
| Kick channel info + chat login | `functions/api/relay/kick.js` works from Cloudflare (channel, chatroom id, sub badges, anonymous token, socket address) |
| Kick chat socket from the browser | refused (close 1006): Kick checks the Origin. Next: a Durable Object per chatroom holds one socket to Kick (Origin kick.com) and fans the messages out to every web viewer of that channel. Durable Objects get a fresh CPU budget per incoming message, so this fits the free plan; the account already runs one (kianfloppa-live) |
| TikTok (Euler key), Instagram (own token) | straight from the browser, like the overlay / app |

Not possible in a browser: tray, TikTok page option (no key), local OBS overlay (the web overlay maker covers it).

## Notes

- The site's CSP (`updates/_headers`) only allows a few `connect-src` hosts: the web app's path needs its own list
  (Twitch IRC and API, Euler Stream, emote services, own relays).
- Cloudflare Pages project `floppastreamchat`: branch previews were off; set to "custom" with only branch `web`
  (2026-12-16), so the test branch gets its own preview address and the live site is untouched.
- The relays only call fixed YouTube / Kick addresses, never one from the request, and send nothing about the
  visitor. `crossSite()` refuses requests that browsers mark as coming from other websites.

## Status (2026-12-16, branch `web`, hidden page /web/ with noindex)

Step 1 is up on the preview https://web.floppastreamchat.pages.dev/web/ and was checked in Chrome:

- Works: tabs and splits saved in the browser, Twitch chat (anonymous) with badges from ivr.fi, BTTV/FFZ/7TV emotes,
  Twitch emotes, the last 100 messages from recent-messages, deleted and timed-out messages, YouTube chat through
  `/api/relay/youtube`, status line per split, settings (font size, timestamps, badges, platform tags, Euler key).
- YouTube: the relay's `/live` page gets "confirm you're not a bot" for the player data from Cloudflare, so `find`
  reads `ytInitialData.currentVideoEndpoint` instead (fixed and tested with @LofiGirl).
- Written, not tested yet: Twitch login (implicit grant, state check, validate, revoke on log out) and sending with
  local echo; TikTok with an Euler key.
- Usercards (2026-12-16, tested in Chrome on xqc): click a name: avatar, account age, followers and bio (ivr.fi
  user), following since and sub tier/months (ivr.fi subage), the user's messages in this chat, Open channel, Copy
  name, Mention (when logged in). One-word Twitch messages without ':' are parsed now.
- Not built yet: Kick (needs a Durable Object relay, the browser socket is refused), mod tools, Instagram,
  highlights/sounds, emote picker, the link from the main site.
- Files: `src/web/` (index.html, web.css, web.js), copied to `updates/web/` by `tools/build_site.py`; CSP for
  `/web/*` in `updates/_headers`.

## Finished (2026-12-16, Floppa StreamChat 0.5.24): public at /web/

- Kick: the worker `floppastreamchat-kick` (source `relay/kick.js`, deployed with the Cloudflare API: script upload with
  a Durable Object binding ROOMS, class KickRoom, migration v1 new_sqlite_classes; workers.dev
  floppastreamchat-kick.eggers-kian.workers.dev). One Durable Object per channel holds one Centrifugo socket to Kick
  (Origin kick.com, like src/kick.rs) and sends `{info}`, `{status}` and `{ev, data}` to every web tab watching that
  channel; it disconnects from Kick when the last tab leaves, refreshes live state and viewers every 2 minutes, and
  only accepts the web app's own pages (Origin floppastreamchat.pages.dev or a preview). Tested 2026-12-16 with a live
  channel (joaoferreira, 108k viewers) in headless Chrome: Twitch xqc and Kick merged in one split.
- Platform icons by default (like the app 0.5.21), text tags as the option and while an icon fails.
- Usercards (the other session's, above) plus mod tools for channels you moderate: Delete message, Timeout 1 min /
  10 min / 1 hour, Ban, Unban through Helix (scopes moderator:manage:chat_messages and moderator:manage:banned_users;
  logins from before need to log in again for them).
- Highlights: own words (Settings), the mention sound (src/web/ping.ogg: Android notification sound "Ariel", Apache 2.0,
  the same as FINALS DATA's and Floppa Studio's), at most every 2 seconds, never for history.
- Emote picker (Emotes button, Ctrl+E): your Twitch emotes (Helix /chat/emotes/user, user:read:emotes), the channel's and
  the global BTTV / FFZ / 7TV emotes, with search.
- Public: no more noindex, canonical and OG tags, in the sitemap and llms.txt, "Web version" in the site menu and
  "Use it in your browser" on the home page.
- Kian to check once: the Twitch app (client id mlrc7ldr84h49lmanwnjdutqdeb5zr, dev.twitch.tv console) needs
  https://floppastreamchat.pages.dev/web/ as an OAuth Redirect URL, or Log in with Twitch stops on Twitch's page.
- Not in the web version (the app has them): Instagram, channel points, tray, OBS overlay server, Kick sending.

