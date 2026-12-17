# Log in with YouTube (sending to YouTube live chats)

Reading YouTube chat needs no login (the app reads YouTube's own chat page; the web version goes through
/api/relay/youtube). Sending uses the YouTube Data API: `liveChatMessages.insert` (50 quota units) into the live chat
of the video the reader is on (`videos.list part=liveStreamingDetails`, 1 unit, cached per video). The project's
default quota is 10,000 units a day, so about 200 messages a day for everyone together.

Login: Google OAuth 2.0 with PKCE, scope `https://www.googleapis.com/auth/youtube.force-ssl`, through the site's
functions `functions/api/yt/` (start, callback, pickup, refresh; shared code `functions-lib/yt.js`), the same
pattern as the Kick login (docs/KICK_LOGIN.md). Hand-over entries in KV IG_LOGIN under `yv:` / `ys:`, 10 minutes.
Tokens live in settings.json (app) or localStorage (web version) only.

## Setup (once)

Done 2026-12-17: client created, Client ID in wrangler.toml, secret saved by Kian, audience "In production".


1. Google Cloud project "Default Gemini Project" (gen-lang-client-0549696946, YouTube Data API v3 already on):
   Google Auth Platform, Clients, Create client, type Web application, name "Floppa StreamChat (YouTube login)",
   redirect URI `https://floppastreamchat.pages.dev/api/yt/callback`.
2. Client ID into `wrangler.toml` (`YT_CLIENT_ID`).
3. Client secret as the Pages secret `YT_CLIENT_SECRET` (Cloudflare dashboard, typed in by Kian).
4. While the OAuth app is unverified, Google shows an "unverified app" screen once per login and allows up to 100
   users; publishing status "In production" keeps refresh tokens from running out after 7 days (Testing mode).
