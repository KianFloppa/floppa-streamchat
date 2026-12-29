// Step 1 of "Log in with Kick": the app or the web version asks for a login. This makes the random state and the PKCE
// verifier, keeps the verifier (and where the login came from) 10 minutes, and answers with Kick's login address.
//   GET ?from=app|web[&mod=1] -> {state, url}
import { REDIRECT, SCOPES, MOD_SCOPES, json, ready, hex, b64url } from "../../../functions-lib/kick.js";

export async function onRequestGet({ request, env }) {
  if (!ready(env)) return json({ error: "Log in with Kick is not set up on the server yet" }, 503);
  const from = new URL(request.url).searchParams.get("from") === "web" ? "web" : "app";
  const mod = new URL(request.url).searchParams.get("mod") === "1";
  const state = hex(crypto.getRandomValues(new Uint8Array(32)));
  const verifier = b64url(crypto.getRandomValues(new Uint8Array(48)));
  const challenge = b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
  await env.IG_LOGIN.put("kv:" + state, JSON.stringify({ verifier, from }), { expirationTtl: 600 });
  const url = "https://id.kick.com/oauth/authorize?" + new URLSearchParams({
    response_type: "code", client_id: env.KICK_CLIENT_ID, redirect_uri: REDIRECT, scope: mod ? MOD_SCOPES : SCOPES,
    code_challenge: challenge, code_challenge_method: "S256", state,
  });
  return json({ state, url });
}
