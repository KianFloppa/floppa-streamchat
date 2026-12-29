# FloppaBot

A free chat bot for Twitch, Kick and YouTube: own commands, repeating messages, a spam filter, thanks for subs and raids. It runs on Cloudflare, so no PC has to be on.
Streamers log in on the website and press "Join my channel". MIT license.

- `server/`: the bot (Worker `floppabot-api`). `rules.js` decides, `platforms.js` talks to the official APIs, `channel.js` is one object per streamer, `index.js` takes the calls of Twitch, Kick and the website.
- `site/`: the website, written by `tools/build_site.py`. `functions/` hands `/api/...` on to the server.
- `npm test`: the rules, and the whole server with a pretend Twitch and Kick. `node tools/try.mjs`: website and server on http://localhost:8799, also pretend.

## Setup (once)

1. The bot's own Twitch account; its login name goes into `BOT_LOGIN` in `server/wrangler.jsonc`.
2. dev.twitch.tv: an app, type confidential, redirect `https://floppabot.pages.dev/api/callback/twitch`. Client ID into `TWITCH_CLIENT_ID`.
3. kick.com/settings/developer: an app, redirect `https://floppabot.pages.dev/api/callback/kick`, webhook `https://floppabot-api.eggers-kian.workers.dev/hook/kick`, the scopes in `KICK_SCOPES` (platforms.js). Client ID into `KICK_CLIENT_ID`. Then press Edit on the finished app and "Create a BOT for this app": without it Kick answers "Not found" when the bot writes.
4. The secrets `TWITCH_CLIENT_SECRET` and `KICK_CLIENT_SECRET` in the Cloudflare dashboard (Worker `floppabot-api`, Settings, Variables and Secrets).
5. Open `https://floppabot.pages.dev/api/setup` and log in with the bot's Twitch account.

The site is built by Cloudflare Pages from the branch `floppabot-server` of the floppa-streamchat repo on every push (until there is a repo of its own). The server is uploaded on every push too (Cloudflare Workers Builds, same branch).

6. YouTube: a Google Cloud project of its own (YouTube Data API v3), OAuth client "Web application", redirect `https://floppabot.pages.dev/api/callback/youtube`; Client ID into `YT_CLIENT_ID`, the secret as `YT_CLIENT_SECRET`. The bot's own YouTube channel ID goes into `YT_BOT_ID`; then open `https://floppabot.pages.dev/api/setup/youtube` and choose that channel.

## Launch

Set `LAUNCHED = True` in `tools/build_site.py`, run it, push. That takes noindex away from the start, help and privacy pages and writes `sitemap.xml` (dashboard and 404 stay hidden). Before it, check:

- Twitch: messages of a real chat arrived on 2026-12-29.
- Kick: login, join and the first messages worked on 2026-12-29 at 18:45. Nothing came from Kick after 18:47, when the README got the note about "Create a BOT for this app": join again and see that the bot writes.
- YouTube: login and join worked on 2026-12-29, not tried in a live stream. In the Google Cloud console, Audience: is the app "Testing" (only listed test users) or "In production", and is it verified?

## Limits

YouTube: Google gives 10,000 points a day for all streamers together. Reading costs 5 each time (every 10 to 25 seconds while live), writing 20. That is about one long stream a day; more needs a quota request at Google.


Every chat message is a request, and Cloudflare's free plan has 100,000 a day for all sites of the account together. So at most 30 chats, 15,000 messages a day per streamer and 50,000 for all; then a chat rests until midnight UTC (`server/wrangler.jsonc`).
