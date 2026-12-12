# Twitch login

Reading chat never needs a login. Logging in lets you send messages, reply, and use the moderation buttons in channels you moderate.

## How it works

The app uses Twitch's "implicit grant" OAuth flow, the standard way for desktop apps:

1. The app starts a tiny web server on `http://localhost:17563` (only reachable from your own PC).
2. It opens Twitch's own login page in your browser (`id.twitch.tv/oauth2/authorize`).
3. After you click **Authorize**, Twitch sends the browser back to `http://localhost:17563` with a token. A small page there hands the token to the app and says you can close the tab.
4. The app checks the token with Twitch (`id.twitch.tv/oauth2/validate`), which also returns your name and user id, and saves it in `%APPDATA%\FloppaStreamChat\settings.json`.

The app never sees your password. **Log out** in Settings deletes the token. Scopes requested: `chat:read chat:edit moderator:manage:banned_users moderator:manage:chat_messages user:read:chat`.

## The Client ID

Twitch needs a registered application (a "Client ID") for this flow.

**Official app (one click for everyone, live since 0.1.1):** registered on 2026-12-12 under KianFloppa's Twitch developer console as "Floppa StreamChat" (Client ID `mlrc7ldr84h49lmanwnjdutqdeb5zr`, category Application Integration). To set one up again, the owner registers one application on https://dev.twitch.tv/console/apps/create:
- Name: `Floppa StreamChat`
- OAuth Redirect URL: `http://localhost:17563`
- Category: Chat Bot
- Client Type: **Public**

and puts its Client ID into `BUILTIN_CLIENT_ID` in `src/twitch/auth.rs` (Client IDs are public, there is no secret). After the next release, **Log in with Twitch** works without any setup, and the website's help page switches to the short instructions automatically.

**Until then / own application:** every user can register their own application with the same settings and paste its Client ID in Settings > Accounts. The setting also overrides the built-in ID.

**Paste a token:** an existing user access token can be pasted instead. It is validated the same way; the Client ID comes from Twitch's answer.
