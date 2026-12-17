// Step 1 of "Log in with YouTube": the app or the web version asks for a login. This makes the random state and the PKCE
// verifier, keeps the verifier (and where the login came from) 10 minutes, and answers with Google's login address.
//   GET ?from=app|web -> {state, url}
import { REDIRECT, SCOPES, json, ready, hex, b64url } from "../../../functions-lib/yt.js";

export async function onRequestGet({ request, env }) {
  if (!ready(env)) return json({ error: "Log in with YouTube is not set up on the server yet" }, 503);
  const from = new URL(request.url).searchParams.get("from") === "web" ? "web" : "app";
  const state = hex(crypto.getRandomValues(new Uint8Array(32)));
  const verifier = b64url(crypto.getRandomValues(new Uint8Array(48)));
  const challenge = b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
  await env.IG_LOGIN.put("yv:" + state, JSON.stringify({ verifier, from }), { expirationTtl: 600 });
  const url = "https://accounts.google.com/o/oauth2/v2/auth?" + new URLSearchParams({
    response_type: "code", client_id: env.YT_CLIENT_ID, access_type: "offline", prompt: "consent", include_granted_scopes: "true", redirect_uri: REDIRECT, scope: SCOPES,
    code_challenge: challenge, code_challenge_method: "S256", state,
  });
  return json({ state, url });
}
