#!/usr/bin/env python3
"""Writes the pages in site/ (head, top bar and footer are the same everywhere). Run after every change here or in site/assets/."""
import hashlib, pathlib
SITE = pathlib.Path(__file__).resolve().parent.parent / "site"
LAUNCHED = True  # True takes noindex away (Kian said go on 2026-12-29)
TESTING = True  # Kick and YouTube are marked "in testing": False once both are proven (README, Launch)
v = lambda f: f"/assets/{f}?v={hashlib.sha256((SITE / 'assets' / f).read_bytes()).hexdigest()[:10]}"
LOGIN = '<a class="btn-dl twitch" href="/api/login/twitch">Log in with Twitch</a><a class="btn-dl kick" href="/api/login/kick">Log in with Kick</a><a class="btn-dl youtube" href="/api/login/youtube">Log in with YouTube</a>'
ALL = "Twitch" if TESTING else "Twitch, Kick and YouTube"
HOME_LOGIN = '<a class="btn-dl twitch" href="/api/login/twitch">Log in with Twitch</a>' if TESTING else LOGIN
SOON = '<p class="small">Kick and YouTube are still in testing. You can already try them on the <a href="/dashboard/">dashboard</a>, but something may not work yet.</p>' if TESTING else ""

def page(path, title, text, body, script=""):
    nav = "".join(f'<a href="{p}"{" aria-current=page" if p == path else ""}>{n}</a>' for p, n in (("/dashboard/", "Dashboard"), ("/help/", "Help")))
    html = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{text}">
{'' if LAUNCHED and path not in ('/dashboard/', '/404.html') else '<meta name="robots" content="noindex">'}
<link rel="canonical" href="https://floppabot.pages.dev{path}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="FloppaBot">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{text}">
<meta property="og:url" content="https://floppabot.pages.dev{path}">
<meta name="theme-color" content="#1a1d21">
<link rel="icon" type="image/svg+xml" href="/icon.svg?v=2">
<link rel="stylesheet" href="{v('site.css')}">
<link rel="stylesheet" href="{v('kf-footer.css')}">
{f'<script src="{v(script)}" defer></script>' if script else ''}
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="top"><div class="wrap"><a class="brand" href="/"><img src="/icon.svg?v=2" alt="" width="32" height="32">FLOPPA<span>BOT</span></a><nav aria-label="Main">{nav}</nav></div></header>
<main id="main">
{body}
</main>
<footer class="foot"><div class="wrap"><div id="kf-footer" data-by="Made by" data-links="Legal imprint|https://mein.online-impressum.de/kianfloppa/;Privacy|/privacy/" data-note="Not affiliated with Twitch, Kick or YouTube."></div></div></footer>
<script src="{v('kf-footer.js')}" defer></script>
</body>
</html>
"""
    f = SITE / (path.strip("/") if path.endswith(".html") else path.strip("/") + "/index.html").lstrip("/")
    f.write_text(html)

page("/", f"FloppaBot: a free chat bot for {ALL}", f"A free chat bot for {ALL}: your own commands, repeating messages, a spam filter and thanks for subs and raids.", f"""<div class="wrap">
<div class="hero"><div><h1>A chat bot for {ALL}</h1>
<p class="lede">Your own commands, repeating messages, a spam filter, and thanks for subs and raids. Free, and your PC doesn't need to be on.</p>
<div class="row">{HOME_LOGIN}</div>{SOON}</div>
<ul class="chat" aria-label="Example chat"><li><b>Ann:</b> !discord</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Join us, Ann: discord.gg/example</li><li><b>Zoe:</b> !uptime</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Live for 1 h 12 min</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Thank you for the raid, Max! Go check them out: twitch.tv/max</li></ul></div>
<div class="three"><div><h3>Commands</h3><p>Make your own on the website or right in the chat. Each can have a waiting time or be for mods only.</p></div>
<div><h3>Spam filter</h3><p>Deletes links, shouting and words you don't want. Mods and VIPs are never touched.</p></div>
<div><h3>One place for all</h3><p>{"Kick and YouTube are in testing. Connect" if TESTING else "Connect"} them next to Twitch, and all your chats use the same commands and settings.</p></div></div>
</div>""")

page("/dashboard/", "Dashboard – FloppaBot", "Set up FloppaBot for your channel.", f"""<div class="wrap narrow">
<h1>Dashboard</h1>
<p class="notice" id="problem" role="alert" hidden></p>
<p id="loading">Loading ...</p>
<noscript><p>The dashboard needs JavaScript.</p></noscript>
<div id="login" class="card" hidden><h2>Log in as the streamer</h2><p>You only allow FloppaBot into your chat. On Twitch it also gets permission to read your follower and sub numbers and to change your title and game when a mod asks for it, on Kick to delete messages and time out spammers. On YouTube it can only read.</p><div class="row">{LOGIN}</div>{'<p class="small">Kick and YouTube are still in testing: something may not work yet.</p>' if TESTING else ""}</div>
<div id="panel" hidden>
<section class="card"><h2>Your channels</h2><div id="places"></div><p id="modtip" class="small">On Twitch, type <code id="modcmd"></code> in your chat so that the spam filter can delete messages.</p></section>
<section class="card"><h2>Commands</h2><p>The answer can contain {{user}}, {{touser}}, {{args}}, {{count}}, {{channel}}, {{title}}, {{game}}, {{uptime}}, {{followers}} and {{subs}}. <a href="/help/">What they mean</a></p><div id="commands"></div><button type="button" class="small-btn" id="addcommand">Add command</button>
<label class="check"><input type="checkbox" id="builtIn"><span>Ready-made commands: !uptime !title !game !commands !followage !accountage !vanish, and for mods !so !permit !addcom !editcom !delcom !setgame !settitle</span></label>
<label class="check"><input type="checkbox" id="watch"><span>!watchtime on Twitch: count how long everybody watches (stores their Twitch ID and minutes)</span></label></section>
<section class="card"><h2>Repeating messages</h2><p>Only while you're live, and only when somebody wrote since the last one.</p><div id="repeats"></div><button type="button" class="small-btn" id="addrepeat">Add message</button></section>
<section class="card"><h2>Spam filter</h2><p>Never for mods and VIPs. Works on Twitch and Kick.</p>
<label class="check"><input type="checkbox" id="noLinks"><span>No links (a mod can allow one with !permit name)</span></label>
<label class="check"><input type="checkbox" id="noCaps"><span>No messages in capital letters</span></label>
<label class="line"><span>Words that are not allowed, with commas between them</span><input class="field" id="words" maxlength="12000"></label>
<label class="line"><span>What happens with such a message</span><select class="field" id="timeout"><option value="0">Delete it</option><option value="60">Delete it and time out for 1 minute</option><option value="600">Delete it and time out for 10 minutes</option><option value="3600">Delete it and time out for 1 hour</option></select></label></section>
<section class="card"><h2>Thanks and news</h2><p>Leave a text empty to turn it off.</p>
<label class="line"><span>When you go live: {{user}}, {{title}}, {{game}}</span><input class="field" id="liveText" maxlength="400"></label>
<label class="line"><span>New followers (Twitch and Kick): {{user}}</span><input class="field" id="followText" maxlength="400"></label>
<label class="line"><span>New subs and members: {{user}}</span><input class="field" id="subText" maxlength="400"></label>
<label class="line"><span>Subs who stay: {{user}}, {{months}}</span><input class="field" id="resubText" maxlength="400"></label>
<label class="line"><span>Gifted subs: {{user}}, {{amount}}</span><input class="field" id="giftText" maxlength="400"></label>
<label class="line"><span>Bits, KICKs and Super Chats: {{user}}, {{amount}}</span><input class="field" id="cheerText" maxlength="400"></label>
<label class="line"><span>Raids (only Twitch tells the bot about them): {{user}}, {{amount}}, {{link}}</span><input class="field" id="raidText" maxlength="400"></label>
<label class="check"><input type="checkbox" id="hype"><span>Say when a hype train begins and ends (Twitch)</span></label>
<label class="check"><input type="checkbox" id="polls"><span>Say when a poll begins and who won (Twitch)</span></label>
<label class="line"><span>Emote combos: tell when this many messages in a row were the same emote (0 = off)</span><input class="field num" id="combo" type="number" min="0" max="100"></label></section>
<div class="row"><button type="button" class="small-btn" id="out" hidden>Log out</button><span id="deletebtn"></span></div>
<div class="savebar" id="save" hidden><span id="savebtn"></span><span id="saved" role="status"></span></div>
</div></div>""", "dashboard.js")

rows = lambda *r: "<table>" + "".join(f"<tr><td><code>{a}</code></td><td>{b}</td></tr>" for a, b in r) + "</table>"
page("/help/", "Help – FloppaBot", "All FloppaBot commands and how to set the bot up.", f"""<div class="wrap narrow prose">
<h1>Help</h1>
<h2>Start</h2><ol><li>Log in with Twitch, Kick or YouTube on the <a href="/dashboard/">dashboard</a>.</li><li>Press "Join my channel". On Twitch and Kick the bot says hello in your chat right away, on YouTube it comes when you go live.</li><li>On Twitch, type <code>/mod TheFloppaBot</code> in your chat if you want the spam filter.</li></ol>
<h2>Commands for everybody</h2>{rows(("!uptime", "How long the stream is live"), ("!title", "The title of the stream"), ("!game", "The game or category"), ("!commands", "A list of the commands"), ("!followage", "How long you follow (Twitch)"), ("!accountage", "How old your account is (Twitch)"), ("!watchtime", "How long you watched (Twitch, if the streamer turned it on)"), ("!vanish or !v", "Makes your own last messages disappear (Twitch and Kick)"))}
<h2>Commands for mods</h2>{rows(("!so name", "Tells the chat to check out somebody"), ("!permit name", "That person may post links for 60 seconds"), ("!addcom !name text", "Adds a command"), ("!editcom !name text", "Changes a command"), ("!delcom !name", "Removes a command"), ("!settitle text", "Changes the title of the stream (Twitch)"), ("!setgame name", "Changes the game (Twitch)"))}
<h2>What an answer can contain</h2>{rows(("{user}", "Who used the command"), ("{touser}", "The name behind the command, or who used it"), ("{args}", "Everything behind the command"), ("{count}", "How often the command was used"), ("{channel}", "Your name"), ("{title} {game} {uptime}", "From your stream"), ("{followers} {subs}", "How many you have (Twitch)"))}
{"<h2>Kick and YouTube</h2><p>Both are still in testing: something may not work yet.</p>" if TESTING else ""}
<h2>YouTube</h2><p>The bot comes when you go live; it can take a few minutes until it notices. It answers within about 10 to 25 seconds, because YouTube only allows a bot to look into the chat now and then. The spam filter does not work there.</p>
<h2>TikTok</h2><p>Not possible: TikTok has no official way for bots to write.</p>
</div>""")

page("/privacy/", "Privacy – FloppaBot", "What FloppaBot stores and what it doesn't.", """<div class="wrap narrow prose">
<h1>Privacy</h1>
<p>Who is responsible: see the <a href="https://mein.online-impressum.de/kianfloppa/" rel="noopener">legal imprint</a>.</p>
<h2>What is stored when you add the bot</h2><ul><li>Your Twitch, Kick or YouTube name and user ID, and the title, category and start time of your current stream.</li><li>Your settings: commands and how often they were used, repeating messages, filter words and texts.</li><li>The access keys that Twitch, Kick and Google give the bot for your channel. They never leave the server.</li><li>Only if you turn on !watchtime: the Twitch IDs of the people in your chat and how many minutes they watched. Turning it off deletes them.</li><li>How many chat messages came in today, as a number.</li></ul>
<p>The legal basis is that the bot can't do what you asked for without it (Art. 6(1)(b) GDPR).</p>
<h2>Chat messages</h2><p>The bot gets every message of your chat from Twitch, Kick and YouTube. It looks at it, answers if needed, and forgets it. Messages of viewers are not stored. In its working memory, never on a disk, the bot knows for a short time who it thanked and who may post a link. The legal basis is the streamer's interest in a chat without spam (Art. 6(1)(f) GDPR).</p>
<h2>YouTube</h2><p>For YouTube the bot uses YouTube API Services. With your permission (read only) it asks whether you are live and reads the chat of your live stream. The information from Google is used only for the functions of the bot, never sold, never used for ads or for training AI, and seen by no human. The use of information received from Google APIs follows the <a href="https://developers.google.com/terms/api-services-user-data-policy" rel="noopener">Google API Services User Data Policy</a>, including the Limited Use requirements. <a href="https://www.youtube.com/t/terms" rel="noopener">YouTube Terms of Service</a>, <a href="https://policies.google.com/privacy" rel="noopener">Google Privacy Policy</a>. You can take the permission away at <a href="https://myaccount.google.com/connections" rel="noopener">myaccount.google.com/connections</a>.</p>
<h2>Cookies</h2><p>Only two, both needed for the login: one for the login itself (10 minutes) and one that keeps you logged in (30 days). No ads, no tracking.</p>
<h2>Where it runs</h2><p>On servers of Cloudflare, Inc. (USA), which processes the data for this site and keeps technical logs with IP addresses for a short time. Cloudflare takes part in the EU-US Data Privacy Framework.</p>
<h2>Delete it</h2><p>"Delete everything" on the dashboard removes all of it right away. You can also take the permission away in the settings of Twitch, Kick or Google; the bot then leaves by itself on Twitch.</p>
<h2>Your rights</h2><p>You can ask what is stored about you, have it corrected or deleted, object, and complain to a data protection authority. My email address is in the imprint.</p>
</div>""")
page("/404.html", "Not found – FloppaBot", "This page does not exist.", '<div class="wrap narrow prose"><h1>This page does not exist</h1><p><a href="/">Back to the start</a></p></div>')

# Google gets the list of pages only after the launch
urls = "".join(f"<url><loc>https://floppabot.pages.dev{p}</loc></url>" for p in ("/", "/help/", "/privacy/"))
sitemap = SITE / "sitemap.xml"
if LAUNCHED: sitemap.write_text(f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{urls}</urlset>\n')
else: sitemap.unlink(missing_ok=True)
(SITE / "robots.txt").write_text("User-agent: *\nAllow: /\nDisallow: /api/\n" + ("Sitemap: https://floppabot.pages.dev/sitemap.xml\n" if LAUNCHED else ""))
