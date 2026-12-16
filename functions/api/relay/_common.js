// Shared by the relays: they only ever call fixed YouTube / Kick addresses, never an address from the request,
// and send nothing about the visitor (no cookies, no IP, no login) to those sites.
export const UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

export function json(data, status = 200, maxAge = 0) {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": maxAge ? `public, max-age=${maxAge}` : "no-store",
      "x-content-type-options": "nosniff",
    },
  });
}

// Only the web app's own pages may use the relays: other websites get no answer (browsers mark the request
// as cross-site). Requests without that header (old browsers, tools) are allowed, the answers are public data.
export function crossSite(request) {
  const site = request.headers.get("sec-fetch-site");
  return site && site !== "same-origin" && site !== "none";
}
