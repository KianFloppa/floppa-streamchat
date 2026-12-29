# Log in with Kick (sending to Kick chat)

Reading Kick chat needs no login. Sending does: Kick's official API (`POST https://api.kick.com/public/v1/chat`,
scope `chat:write`) takes messages only with a user token.

## How it works

Kick uses OAuth 2.1 with PKCE, and the token swap also needs the app's Client Secret. So the swap happens in the
site's Pages Functions (`functions/api/kick/`), which are the only place that knows the secret:

1. `GET /api/kick/start?from=app|web` makes a random state and a PKCE verifier, keeps the verifier 10 minutes in the
   KV store `IG_LOGIN` (key `kv:<state>`) and answers with Kick's login address.
2. Kick sends the browser to `/api/kick/callback`. It swaps the code (verifier + secret) for tokens, reads the account
   name (`/public/v1/users`) and keeps the result 10 minutes under `ks:<state>`. The app version shows "Connected";
   the web version is sent back to `/web/#kick=<state>`.
3. `GET /api/kick/pickup?state=` hands the result out once and deletes it.
4. `POST /api/kick/refresh` swaps a refresh token for new tokens (Kick's tokens last a few hours).

The tokens are kept only in the app's settings.json, or in the browser's localStorage for the web version. Sending
goes straight from the app or browser to api.kick.com (its CORS is open). Scopes asked: `user:read chat:write`.

Timeouts, bans and deleting messages (0.5.39, app only): the user card's "Allow timeouts and bans" logs in once more with `mod=1`, which adds
`moderation:ban moderation:chat_message:manage`. Kick counts timeouts in minutes (1 to 10,080).

In the app: Settings, Accounts, Kick account. A split with a Kick chat gets a message box; with Twitch and Kick in one
split, the platform icon in front of the message box switches where it sends (replying to a Kick message switches to
Kick by itself). The web version works the same way (Settings, Kick account).

## Setup (once, by Kian)

1. kick.com/settings/developer: create an app (done 2026-12-17: "FloppaStreamChat" on Kian's account; Kick allows no spaces in the name), redirect URL
   `https://floppastreamchat.pages.dev/api/kick/callback`, scopes "Read user information" and "Write to Chat feed". For moderation also the two moderation
   scopes (banning users, deleting messages).
2. Put its Client ID into `wrangler.toml` (`KICK_CLIENT_ID`).
3. Cloudflare dashboard, Pages project floppastreamchat, Settings, Variables and Secrets: add the secret
   `KICK_CLIENT_SECRET` (type it in there yourself; it never goes into the repo or a chat).

Until both are there, the login button answers "not set up yet" and nothing else changes.
