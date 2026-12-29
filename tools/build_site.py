#!/usr/bin/env python3
"""Writes the pages in site/ (head, top bar and footer are the same everywhere). Run after every change here or in site/assets/."""
import hashlib, pathlib
SITE = pathlib.Path(__file__).resolve().parent.parent / "site"
LAUNCHED = False  # True takes noindex away: only when Kian says so
v = lambda f: f"/assets/{f}?v={hashlib.sha256((SITE / 'assets' / f).read_bytes()).hexdigest()[:10]}"
LOGIN = '<a class="btn-dl twitch" href="/api/login/twitch">Log in with Twitch</a><a class="btn-dl kick" href="/api/login/kick">Log in with Kick</a>'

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
<meta name="theme-color" content="#1a1d21">
<link rel="icon" type="image/svg+xml" href="/icon.svg">
<link rel="stylesheet" href="{v('site.css')}">
<link rel="stylesheet" href="{v('kf-footer.css')}">
{f'<script src="{v(script)}" defer></script>' if script else ''}
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="top"><div class="wrap"><a class="brand" href="/"><img src="/icon.svg" alt="" width="32" height="32">FLOPPA<span>BOT</span></a><nav aria-label="Main">{nav}</nav></div></header>
<main id="main">
{body}
</main>
<footer class="foot"><div class="wrap"><div id="kf-footer" data-by="Made by" data-links="Legal imprint|https://mein.online-impressum.de/kianfloppa/;Privacy|/privacy/" data-note="Not affiliated with Twitch or Kick."></div></div></footer>
<script src="{v('kf-footer.js')}" defer></script>
</body>
</html>
"""
    f = SITE / (path.strip("/") if path.endswith(".html") else path.strip("/") + "/index.html").lstrip("/")
    f.write_text(html)

page("/", "FloppaBot: a free chat bot for Twitch and Kick", "A free chat bot for Twitch and Kick: your own commands, repeating messages, a spam filter and thanks for subs and raids.", f"""<div class="wrap">
<div class="hero"><div><h1>A chat bot for Twitch and Kick</h1>
<p class="lede">Your own commands, repeating messages, a spam filter, and thanks for subs and raids. Free, and your PC doesn't need to be on.</p>
<div class="row">{LOGIN}</div></div>
<ul class="chat" aria-label="Example chat"><li><b>Ann:</b> !discord</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Join us, Ann: discord.gg/example</li><li><b>Zoe:</b> !uptime</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Live for 1 h 12 min</li><li class="bot"><span class="tag">BOT</span><b>FloppaBot:</b> Thank you for the raid, Max! Go check them out: twitch.tv/max</li></ul></div>
<div class="three"><div><h3>Commands</h3><p>Make your own on the website or right in the chat. Each can have a waiting time or be for mods only.</p></div>
<div><h3>Spam filter</h3><p>Deletes links, shouting and words you don't want. Mods and VIPs are never touched.</p></div>
<div><h3>One place for both</h3><p>Connect Twitch and Kick, and both chats use the same commands and settings.</p></div></div>
</div>""")

page("/dashboard/", "Dashboard – FloppaBot", "Set up FloppaBot for your channel.", f"""<div class="wrap narrow">
<h1>Dashboard</h1>
<p class="notice" id="problem" role="alert" hidden></p>
<p id="loading">Loading ...</p>
<noscript><p>The dashboard needs JavaScript.</p></noscript>
<div id="login" class="card" hidden><h2>Log in as the streamer</h2><p>You only allow FloppaBot into your chat. On Kick it also gets permission to delete messages and time out spammers.</p><div class="row">{LOGIN}</div></div>
<div id="panel" hidden>
<section class="card"><h2>Your channels</h2><div id="places"></div><p id="modtip" class="small">On Twitch, type <code id="modcmd"></code> in your chat so that the spam filter can delete messages.</p></section>
<section class="card"><h2>Commands</h2><p>The answer can contain {{user}}, {{touser}}, {{args}}, {{count}}, {{channel}}, {{title}}, {{game}} and {{uptime}}. <a href="/help/">What they mean</a></p><div id="commands"></div><button type="button" class="small-btn" id="addcommand">Add command</button>
<label class="check"><input type="checkbox" id="builtIn"><span>Ready-made commands: !uptime !title !game !commands, and for mods !so !permit !addcom !editcom !delcom</span></label></section>
<section class="card"><h2>Repeating messages</h2><p>Only while you're live, and only when somebody wrote since the last one.</p><div id="repeats"></div><button type="button" class="small-btn" id="addrepeat">Add message</button></section>
<section class="card"><h2>Spam filter</h2><p>Never for mods and VIPs.</p>
<label class="check"><input type="checkbox" id="noLinks"><span>No links (a mod can allow one with !permit name)</span></label>
<label class="check"><input type="checkbox" id="noCaps"><span>No messages in capital letters</span></label>
<label class="line"><span>Words that are not allowed, with commas between them</span><input class="field" id="words" maxlength="12000"></label>
<label class="line"><span>What happens with such a message</span><select class="field" id="timeout"><option value="0">Delete it</option><option value="60">Delete it and time out for 1 minute</option><option value="600">Delete it and time out for 10 minutes</option><option value="3600">Delete it and time out for 1 hour</option></select></label></section>
<section class="card"><h2>Thanks</h2><p>Leave a text empty to turn it off.</p>
<label class="line"><span>Subs</span><input class="field" id="subText" maxlength="400"></label>
<label class="line"><span>Gifted subs</span><input class="field" id="giftText" maxlength="400"></label>
<label class="line"><span>Raids (only Twitch tells the bot about them)</span><input class="field" id="raidText" maxlength="400"></label></section>
<div class="row"><button type="button" class="small-btn" id="out" hidden>Log out</button><span id="deletebtn"></span></div>
<div class="savebar" id="save" hidden><span id="savebtn"></span><span id="saved" role="status"></span></div>
</div></div>""", "dashboard.js")

rows = lambda *r: "<table>" + "".join(f"<tr><td><code>{a}</code></td><td>{b}</td></tr>" for a, b in r) + "</table>"
page("/help/", "Help – FloppaBot", "All FloppaBot commands and how to set the bot up.", f"""<div class="wrap narrow prose">
<h1>Help</h1>
<h2>Start</h2><ol><li>Log in with Twitch or Kick on the <a href="/dashboard/">dashboard</a>.</li><li>Press "Join my channel". The bot says hello in your chat.</li><li>On Twitch, type <code>/mod TheFloppaBot</code> in your chat if you want the spam filter.</li></ol>
<h2>Commands for everybody</h2>{rows(("!uptime", "How long the stream is live"), ("!title", "The title of the stream"), ("!game", "The game or category"), ("!commands", "A list of the commands"))}
<h2>Commands for mods</h2>{rows(("!so name", "Tells the chat to check out somebody"), ("!permit name", "That person may post links for 60 seconds"), ("!addcom !name text", "Adds a command"), ("!editcom !name text", "Changes a command"), ("!delcom !name", "Removes a command"))}
<h2>What an answer can contain</h2>{rows(("{user}", "Who used the command"), ("{touser}", "The name behind the command, or who used it"), ("{args}", "Everything behind the command"), ("{count}", "How often the command was used"), ("{channel}", "Your name"), ("{title} {game} {uptime}", "From your stream"), ("{link}", "Only in the raid text: the channel of the raider"))}
<h2>YouTube and TikTok</h2><p>Not possible yet. YouTube allows a bot only very few messages a day, and TikTok has no official way for bots to write.</p>
</div>""")

page("/privacy/", "Privacy – FloppaBot", "What FloppaBot stores and what it doesn't.", """<div class="wrap narrow prose">
<h1>Privacy</h1>
<p>Who is responsible: see the <a href="https://mein.online-impressum.de/kianfloppa/" rel="noopener">legal imprint</a>.</p>
<h2>What is stored when you add the bot</h2><ul><li>Your Twitch or Kick name and user ID, and the title, category and start time of your current stream.</li><li>Your settings: commands and how often they were used, repeating messages, filter words and texts.</li><li>For Kick: the access keys that Kick gives the bot for your channel. For Twitch no key of yours is stored.</li><li>How many chat messages came in today, as a number.</li></ul>
<p>The legal basis is that the bot can't do what you asked for without it (Art. 6(1)(b) GDPR).</p>
<h2>Chat messages</h2><p>Twitch and Kick send every message of your chat to the bot. It looks at it, answers if needed, and forgets it. Messages of viewers are not stored. In its working memory, never on a disk, the bot knows for a short time who it thanked and who may post a link. The legal basis is the streamer's interest in a chat without spam (Art. 6(1)(f) GDPR).</p>
<h2>Cookies</h2><p>Only two, both needed for the login: one for the login itself (10 minutes) and one that keeps you logged in (30 days). No ads, no tracking.</p>
<h2>Where it runs</h2><p>On servers of Cloudflare, Inc. (USA), which processes the data for this site and keeps technical logs with IP addresses for a short time. Cloudflare takes part in the EU-US Data Privacy Framework.</p>
<h2>Delete it</h2><p>"Delete everything" on the dashboard removes all of it right away. You can also take the permission away in the settings of Twitch or Kick; the bot then leaves by itself on Twitch.</p>
<h2>Your rights</h2><p>You can ask what is stored about you, have it corrected or deleted, object, and complain to a data protection authority. My email address is in the imprint.</p>
</div>""")
page("/404.html", "Not found – FloppaBot", "This page does not exist.", '<div class="wrap narrow prose"><h1>This page does not exist</h1><p><a href="/">Back to the start</a></p></div>')
