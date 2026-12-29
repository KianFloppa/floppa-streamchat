// The website's /api/... is answered by the bot's server (Worker "floppabot-api", service binding BOT)
export const onRequest = ({ request, env }) => env.BOT.fetch(request);
