// Step 3 of "Log in with Kick": the app (every 2 seconds) or the web version (once, after coming back) picks up the
// result under its state, once; it is deleted right away.
import { STATE, json } from "../../../functions-lib/kick.js";

export async function onRequestGet({ request, env }) {
  const state = new URL(request.url).searchParams.get("state") || "";
  if (!STATE.test(state) || !env.IG_LOGIN) return json({ error: "bad request" }, 400);
  const v = await env.IG_LOGIN.get("ks:" + state);
  if (!v) return json({ pending: true }, 404);
  await env.IG_LOGIN.delete("ks:" + state);
  return new Response(v, { headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex" } });
}
