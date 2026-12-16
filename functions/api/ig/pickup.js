// The app asks here every 2 seconds after "Log in with Instagram", with the random state it made. The token is handed
// out once and deleted (callback.js keeps it at most 10 minutes).
const STATE = /^[0-9a-f]{64}$/;

const json = (v, status = 200) =>
  new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex" } });

export async function onRequestGet({ request, env }) {
  const state = new URL(request.url).searchParams.get("state") || "";
  if (!STATE.test(state) || !env.IG_LOGIN) return json({ error: "bad request" }, 400);
  const key = "s:" + state;
  const v = await env.IG_LOGIN.get(key);
  if (!v) return json({ pending: true }, 404);
  await env.IG_LOGIN.delete(key);
  return new Response(v, { headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex" } });
}
