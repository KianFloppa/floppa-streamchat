# Claude instructions for floppabot
Read README.md first.
- `npm test` must pass before every deploy. New behavior in `rules.js` gets a test.
- Never store chat messages of viewers, never send a token to the browser, never ask Kian for a secret in chat. Privacy page (tools/build_site.py) must stay true.
- Only official APIs. The limits in server/wrangler.jsonc protect Kian's other sites and games (same Cloudflare free plan).
- The site is launched (Google may list it). Kick and YouTube stay marked "in testing" (`TESTING` in tools/build_site.py) until both are proven, see README, Launch. No emoji or symbol glyphs in texts.
