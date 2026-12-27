#!/usr/bin/env python3
"""Builds the Floppa StreamChat website (https://floppastreamchat.pages.dev) into updates/.

Same design system and standards as floppaboost.pages.dev (fonts, header, footer, security headers,
counters, sitemap rules), with a purple accent. Facts on the site come from the project itself:
  - version, date, SHA-256 and size from updates/version.json and updates/FloppaStreamChat.exe
  - the patch notes from updates/changelog.json (written by release.sh)
  - the Twitch login redirect address from src/twitch/auth.rs
It also writes sitemap.xml (lastmod = the day a page really changed, kept in tools/site_lastmod.json),
robots.txt, llms.txt, feed.xml, security.txt, 404.html and the share picture assets/og.png.
Page scripts and the stylesheet are copied from tools/site/ into updates/assets/.

Never moves /version.json or /FloppaStreamChat.exe: every installed copy updates itself from those two addresses.
Usage: python3 tools/build_site.py   (release.sh runs it)
"""
import datetime
import hashlib
import html
import io
import json
import pathlib
import re
import zoneinfo

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "updates"
SRC = ROOT / "tools" / "site"
HOST = "https://floppastreamchat.pages.dev"
STUDIO = "https://floppastudio.pages.dev"   # Kian's streaming app, linked both ways
GITHUB = "https://github.com/KianFloppa/floppa-streamchat"
PATREON = "https://www.patreon.com/c/kianfloppa"
IMPRINT = "https://mein.online-impressum.de/kianfloppa/"
CONTACT = "https://floppaland.com/contact/"
DISCORD = "https://discord.gg/eMkAEEGpPB"
BING = "9A0A752A0233CA00ADC194C65C154B3F"  # same Bing Webmaster code on every KianFloppa site (INDEXING.md)
INDEXNOW_KEY = "8d3f61a2c94b4e7f9a05b2c7e1d84f60"
EXE = "FloppaStreamChat.exe"
TODAY = datetime.datetime.now(zoneinfo.ZoneInfo("Europe/Berlin")).date()
MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

e = html.escape


# Platform icons in the download buttons (2026-12-22, Kian's pick): Windows (Devicon, MIT), Tux (Simple Icons, CC0), the Android robot (Bootstrap Icons, MIT). Styled by svg.osi in site.css.
WIN_SVG = '<svg class="osi" viewBox="0 0 128 128" aria-hidden="true"><path d="M67.328 67.331h60.669V128H67.328zm-67.325 0h60.669V128H.003zM67.328 0h60.669v60.669H67.328zM.003 0h60.669v60.669H.003z"/></svg>'
TUX_SVG = '<svg class="osi" viewBox="0 0 24 24" aria-hidden="true"><path d="M12.504 0c-.155 0-.315.008-.48.021-4.226.333-3.105 4.807-3.17 6.298-.076 1.092-.3 1.953-1.05 3.02-.885 1.051-2.127 2.75-2.716 4.521-.278.832-.41 1.684-.287 2.489a.424.424 0 00-.11.135c-.26.268-.45.6-.663.839-.199.199-.485.267-.797.4-.313.136-.658.269-.864.68-.09.189-.136.394-.132.602 0 .199.027.4.055.536.058.399.116.728.04.97-.249.68-.28 1.145-.106 1.484.174.334.535.47.94.601.81.2 1.91.135 2.774.6.926.466 1.866.67 2.616.47.526-.116.97-.464 1.208-.946.587-.003 1.23-.269 2.26-.334.699-.058 1.574.267 2.577.2.025.134.063.198.114.333l.003.003c.391.778 1.113 1.132 1.884 1.071.771-.06 1.592-.536 2.257-1.306.631-.765 1.683-1.084 2.378-1.503.348-.199.629-.469.649-.853.023-.4-.2-.811-.714-1.376v-.097l-.003-.003c-.17-.2-.25-.535-.338-.926-.085-.401-.182-.786-.492-1.046h-.003c-.059-.054-.123-.067-.188-.135a.357.357 0 00-.19-.064c.431-1.278.264-2.55-.173-3.694-.533-1.41-1.465-2.638-2.175-3.483-.796-1.005-1.576-1.957-1.56-3.368.026-2.152.236-6.133-3.544-6.139zm.529 3.405h.013c.213 0 .396.062.584.198.19.135.33.332.438.533.105.259.158.459.166.724 0-.02.006-.04.006-.06v.105a.086.086 0 01-.004-.021l-.004-.024a1.807 1.807 0 01-.15.706.953.953 0 01-.213.335.71.71 0 00-.088-.042c-.104-.045-.198-.064-.284-.133a1.312 1.312 0 00-.22-.066c.05-.06.146-.133.183-.198.053-.128.082-.264.088-.402v-.02a1.21 1.21 0 00-.061-.4c-.045-.134-.101-.2-.183-.333-.084-.066-.167-.132-.267-.132h-.016c-.093 0-.176.03-.262.132a.8.8 0 00-.205.334 1.18 1.18 0 00-.09.4v.019c.002.089.008.179.02.267-.193-.067-.438-.135-.607-.202a1.635 1.635 0 01-.018-.2v-.02a1.772 1.772 0 01.15-.768c.082-.22.232-.406.43-.533a.985.985 0 01.594-.2zm-2.962.059h.036c.142 0 .27.048.399.135.146.129.264.288.344.465.09.199.14.4.153.667v.004c.007.134.006.2-.002.266v.08c-.03.007-.056.018-.083.024-.152.055-.274.135-.393.2.012-.09.013-.18.003-.267v-.015c-.012-.133-.04-.2-.082-.333a.613.613 0 00-.166-.267.248.248 0 00-.183-.064h-.021c-.071.006-.13.04-.186.132a.552.552 0 00-.12.27.944.944 0 00-.023.33v.015c.012.135.037.2.08.334.046.134.098.2.166.268.01.009.02.018.034.024-.07.057-.117.07-.176.136a.304.304 0 01-.131.068 2.62 2.62 0 01-.275-.402 1.772 1.772 0 01-.155-.667 1.759 1.759 0 01.08-.668 1.43 1.43 0 01.283-.535c.128-.133.26-.2.418-.2zm1.37 1.706c.332 0 .733.065 1.216.399.293.2.523.269 1.052.468h.003c.255.136.405.266.478.399v-.131a.571.571 0 01.016.47c-.123.31-.516.643-1.063.842v.002c-.268.135-.501.333-.775.465-.276.135-.588.292-1.012.267a1.139 1.139 0 01-.448-.067 3.566 3.566 0 01-.322-.198c-.195-.135-.363-.332-.612-.465v-.005h-.005c-.4-.246-.616-.512-.686-.71-.07-.268-.005-.47.193-.6.224-.135.38-.271.483-.336.104-.074.143-.102.176-.131h.002v-.003c.169-.202.436-.47.839-.601.139-.036.294-.065.466-.065zm2.8 2.142c.358 1.417 1.196 3.475 1.735 4.473.286.534.855 1.659 1.102 3.024.156-.005.33.018.513.064.646-1.671-.546-3.467-1.089-3.966-.22-.2-.232-.335-.123-.335.59.534 1.365 1.572 1.646 2.757.13.535.16 1.104.021 1.67.067.028.135.06.205.067 1.032.534 1.413.938 1.23 1.537v-.043c-.06-.003-.12 0-.18 0h-.016c.151-.467-.182-.825-1.065-1.224-.915-.4-1.646-.336-1.77.465-.008.043-.013.066-.018.135-.068.023-.139.053-.209.064-.43.268-.662.669-.793 1.187-.13.533-.17 1.156-.205 1.869v.003c-.02.334-.17.838-.319 1.35-1.5 1.072-3.58 1.538-5.348.334a2.645 2.645 0 00-.402-.533 1.45 1.45 0 00-.275-.333c.182 0 .338-.03.465-.067a.615.615 0 00.314-.334c.108-.267 0-.697-.345-1.163-.345-.467-.931-.995-1.788-1.521-.63-.4-.986-.87-1.15-1.396-.165-.534-.143-1.085-.015-1.645.245-1.07.873-2.11 1.274-2.763.107-.065.037.135-.408.974-.396.751-1.14 2.497-.122 3.854a8.123 8.123 0 01.647-2.876c.564-1.278 1.743-3.504 1.836-5.268.048.036.217.135.289.202.218.133.38.333.59.465.21.201.477.335.876.335.039.003.075.006.11.006.412 0 .73-.134.997-.268.29-.134.52-.334.74-.4h.005c.467-.135.835-.402 1.044-.7zm2.185 8.958c.037.6.343 1.245.882 1.377.588.134 1.434-.333 1.791-.765l.211-.01c.315-.007.577.01.847.268l.003.003c.208.199.305.53.391.876.085.4.154.78.409 1.066.486.527.645.906.636 1.14l.003-.007v.018l-.003-.012c-.015.262-.185.396-.498.595-.63.401-1.746.712-2.457 1.57-.618.737-1.37 1.14-2.036 1.191-.664.053-1.237-.2-1.574-.898l-.005-.003c-.21-.4-.12-1.025.056-1.69.176-.668.428-1.344.463-1.897.037-.714.076-1.335.195-1.814.12-.465.308-.797.641-.984l.045-.022zm-10.814.049h.01c.053 0 .105.005.157.014.376.055.706.333 1.023.752l.91 1.664.003.003c.243.533.754 1.064 1.189 1.637.434.598.77 1.131.729 1.57v.006c-.057.744-.48 1.148-1.125 1.294-.645.135-1.52.002-2.395-.464-.968-.536-2.118-.469-2.857-.602-.369-.066-.61-.2-.723-.4-.11-.2-.113-.602.123-1.23v-.004l.002-.003c.117-.334.03-.752-.027-1.118-.055-.401-.083-.71.043-.94.16-.334.396-.4.69-.533.294-.135.64-.202.915-.47h.002v-.002c.256-.268.445-.601.668-.838.19-.201.38-.336.663-.336zm7.159-9.074c-.435.201-.945.535-1.488.535-.542 0-.97-.267-1.28-.466-.154-.134-.28-.268-.373-.335-.164-.134-.144-.333-.074-.333.109.016.129.134.199.2.096.066.215.2.36.333.292.2.68.467 1.167.467.485 0 1.053-.267 1.398-.466.195-.135.445-.334.648-.467.156-.136.149-.267.279-.267.128.016.034.134-.147.332a8.097 8.097 0 01-.69.468zm-1.082-1.583V5.64c-.006-.02.013-.042.029-.05.074-.043.18-.027.26.004.063 0 .16.067.15.135-.006.049-.085.066-.135.066-.055 0-.092-.043-.141-.068-.052-.018-.146-.008-.163-.065zm-.551 0c-.02.058-.113.049-.166.066-.047.025-.086.068-.14.068-.05 0-.13-.02-.136-.068-.01-.066.088-.133.15-.133.08-.031.184-.047.259-.005.019.009.036.03.03.05v.02h.003z"/></svg>'
AND_SVG = '<svg class="osi droid" viewBox="0 0 16 16" aria-hidden="true"><path d="m10.213 1.471.691-1.26q.069-.124-.048-.192-.128-.057-.195.058l-.7 1.27A4.8 4.8 0 0 0 8.005.941q-1.032 0-1.956.404l-.7-1.27Q5.281-.037 5.154.02q-.117.069-.049.193l.691 1.259a4.25 4.25 0 0 0-1.673 1.476A3.7 3.7 0 0 0 3.5 5.02h9q0-1.125-.623-2.072a4.27 4.27 0 0 0-1.664-1.476ZM6.22 3.303a.37.37 0 0 1-.267.11.35.35 0 0 1-.263-.11.37.37 0 0 1-.107-.264.37.37 0 0 1 .107-.265.35.35 0 0 1 .263-.11q.155 0 .267.11a.36.36 0 0 1 .112.265.36.36 0 0 1-.112.264m4.101 0a.35.35 0 0 1-.262.11.37.37 0 0 1-.268-.11.36.36 0 0 1-.112-.264q0-.154.112-.265a.37.37 0 0 1 .268-.11q.155 0 .262.11a.37.37 0 0 1 .107.265q0 .153-.107.264M3.5 11.77q0 .441.311.75.311.306.76.307h.758l.01 2.182q0 .414.292.703a.96.96 0 0 0 .7.288.97.97 0 0 0 .71-.288.95.95 0 0 0 .292-.703v-2.182h1.343v2.182q0 .414.292.703a.97.97 0 0 0 .71.288.97.97 0 0 0 .71-.288.95.95 0 0 0 .292-.703v-2.182h.76q.436 0 .749-.308.31-.307.311-.75V5.365h-9zm10.495-6.587a.98.98 0 0 0-.702.278.9.9 0 0 0-.293.685v4.063q0 .406.293.69a.97.97 0 0 0 .702.284q.42 0 .712-.284a.92.92 0 0 0 .293-.69V6.146a.9.9 0 0 0-.293-.685 1 1 0 0 0-.712-.278m-12.702.283a1 1 0 0 1 .712-.283q.41 0 .702.283a.9.9 0 0 1 .293.68v4.063a.93.93 0 0 1-.288.69.97.97 0 0 1-.707.284 1 1 0 0 1-.712-.284.92.92 0 0 1-.293-.69V6.146q0-.396.293-.68"/></svg>'

def nice_date(iso):
    y, m, d = (int(x) for x in iso.split("-"))
    return f"{d} {MONTHS[m - 1]} {y}"


VERSION = json.loads((OUT / "version.json").read_text(encoding="utf-8"))
LOG = json.loads((OUT / "changelog.json").read_text(encoding="utf-8"))
EXE_MB = (OUT / EXE).stat().st_size / 1_000_000
VER = VERSION["version"]
UPDATED = nice_date(VERSION.get("date") or LOG[0]["date"])
SIZE = f"{EXE_MB:.1f} MB"
# a Windows-first release keeps the last Linux file in linux.json until the new one is built
LINUX = VERSION.get("linux") or (json.loads((OUT / "linux.json").read_text(encoding="utf-8")) if (OUT / "linux.json").exists() else {})
LINUX_FILE = LINUX.get("file", "")
# a release without a new APK keeps the last one in android.json (older apps on Android see no update then)
ANDROID = VERSION.get("android") or (json.loads((OUT / "android.json").read_text(encoding="utf-8")) if (OUT / "android.json").exists() else {})
APK_VER = ANDROID.get("version") or VER
APK = ANDROID.get("file", "")
APK_SIZE = f"{(OUT / APK).stat().st_size / 1_000_000:.1f} MB" if APK and (OUT / APK).exists() else ""
LINUX_SIZE = f"{(OUT / LINUX_FILE).stat().st_size / 1_000_000:.1f} MB" if LINUX_FILE and (OUT / LINUX_FILE).exists() else ""
AUTH_RS = (ROOT / "src" / "twitch" / "auth.rs").read_text(encoding="utf-8")
REDIRECT = re.search(r'REDIRECT_URI: &str = "([^"]+)"', AUTH_RS).group(1)
BUILTIN_LOGIN = bool(re.search(r'BUILTIN_CLIENT_ID: &str = "[^"]+"', AUTH_RS))


def asset_v(name):
    """cache-busting ?v= from the file's content"""
    return hashlib.sha256((OUT / "assets" / name).read_bytes()).hexdigest()[:10]


# ---------------------------------------------------------------- page frame

NAV = [("/web/", "Web version"), ("/overlay/", "Chat overlay"), ("/features/", "Features"), ("/help/", "Help"), ("/patch-notes/", "Patch notes"), ("/stats/", "Stats")]


def header(path):
    links = "".join(f'<a href="{h}"{" aria-current=\"page\"" if path == h else ""}>{t}</a>' for h, t in NAV)
    dl_cur = ' aria-current="page"' if path == "/download/" else ""
    return f"""<header class="top"><div class="wrap">
<a class="brand" href="/"><img src="/icon.png" alt="" width="32" height="32">FLOPPA <span>STREAMCHAT</span></a>
<nav aria-label="Main">{links}</nav>
<a class="top-dl" href="/download/"{dl_cur}>Download</a>
</div></header>"""


FOOTER = f"""<footer class="foot"><div class="wrap">
<div id="kf-footer" data-by="Made by" data-links="Legal imprint|{IMPRINT};Privacy|/privacy/;Terms|/legal/;Limitations|/limitations/;Floppa Studio|{STUDIO};Source code|{GITHUB}" data-note="Only official download: floppastreamchat.pages.dev. Not affiliated with Twitch, YouTube, Kick or TikTok."></div>
</div></footer>
<script src="/assets/kf-footer.js?v={asset_v('kf-footer.js')}" defer></script>"""   # 2026-12-14 (Kian): the short shared footer; the other sites are one click away through @KianFloppa


def breadcrumbs(path, name):
    return {"@context": "https://schema.org", "@type": "BreadcrumbList", "itemListElement": [
        {"@type": "ListItem", "position": 1, "name": "Floppa StreamChat", "item": HOST + "/"},
        {"@type": "ListItem", "position": 2, "name": name, "item": HOST + path}]}


PAGES = {}  # path -> html


def page(path, title, desc, main, crumb=None, ld=None, scripts=(), noindex=False, extra_head=""):
    assert len(title) <= 70, title
    assert 50 <= len(desc) <= 160, (path, len(desc))
    canonical = HOST + path
    lds = list(ld or [])
    if crumb:
        lds.append(breadcrumbs(path, crumb))
    ld_html = "".join(f'<script type="application/ld+json">{json.dumps(x, ensure_ascii=False)}</script>\n' for x in lds)
    js = "".join(f'<script src="/assets/{s}?v={asset_v(s)}" defer></script>\n' for s in scripts)
    robots = '<meta name="robots" content="noindex">\n' if noindex else ""
    PAGES[path] = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(title)}</title>
<meta name="description" content="{e(desc)}">
{robots}<link rel="canonical" href="{canonical}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Floppa StreamChat">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(desc)}">
<meta property="og:url" content="{canonical}">
<meta property="og:image" content="{HOST}/assets/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Floppa StreamChat: Twitch, YouTube, Kick and TikTok chat in one window">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#1a1d21">
<link rel="icon" type="image/png" href="/favicon.png">
<link rel="alternate" type="application/rss+xml" title="Floppa StreamChat patch notes" href="/feed.xml">
<link rel="preload" href="/fonts/chakra-petch-latin-700-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/atkinson-hyperlegible-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/site.css?v={asset_v('site.css')}">
<link rel="stylesheet" href="/assets/kf-footer.css?v={asset_v('kf-footer.css')}">
{extra_head}{ld_html}<script src="/assets/live.js?v={asset_v('live.js')}" defer></script>
{js}</head>
<body>
<a class="skip" href="#main">Skip to content</a>
{header(path)}
<main id="main">
{main}
</main>
{FOOTER}
</body>
</html>
"""


# ---------------------------------------------------------------- pages

AUTHOR = {"@type": "Person", "name": "KianFloppa", "url": "https://kianfloppa.pages.dev/"}
SHORT = "Free, open-source app for Windows, Linux and Android: Twitch, YouTube, Kick and TikTok live chat in one window, Chatterino style, with every emote."
APP_LD = {
    "@context": "https://schema.org", "@type": "SoftwareApplication", "name": "Floppa StreamChat",
    "description": SHORT, "applicationCategory": "CommunicationApplication", "operatingSystem": "Windows 10, Windows 11, Linux, Android 8+",
    "softwareVersion": VER, "datePublished": "2026-12-12", "dateModified": VERSION.get("date", ""),
    "downloadUrl": HOST + "/download/", "fileSize": SIZE, "license": "https://opensource.org/license/mit",
    "isAccessibleForFree": True, "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"}, "author": AUTHOR,
    "url": HOST + "/", "image": HOST + "/assets/og.png", "sameAs": [GITHUB],
}
SITE_LD = {"@context": "https://schema.org", "@type": "WebSite", "name": "Floppa StreamChat", "url": HOST + "/", "author": AUTHOR}

# (platform, color class, name, text, extra row class, line above)
PREVIEW = [
    ("tw", "c1", "crate_digger", "evening chat", "", ""),
    ("yt", "c7", "Jonas K", "hi from YouTube", "", ""),
    ("tw", "c4", "minty_lynx", "that last round was so close", "", ""),
    ("tw", "c2", "pixel_otter", "@KianFloppa when is the next stream?", "hl", ""),
    ("yt", "c5", "Mara Lindqvist", "keep it up!", "sc", "Super Chat 5.00 EUR"),
    ("kk", "c3", "sleepyfrog_", "gg from kick", "", ""),
    ("tt", "c6", "nightowl88", "all chats in one window is so clean", "", ""),
    ("yt", "c8", "Ana Ruiz", "what game is next?", "", ""),
    ("tw", "c5", "lowkey_lava", "one more round", "", ""),
]


# Platform icons for the site (the glyphs are from Simple Icons, CC0), on the platform's color like the app's icons
PLATFORM_SVG = {
 "tw": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"5\" fill=\"#9146ff\"/><path transform=\"translate(4.5 4.5) scale(.625)\" fill=\"#ffffff\" d=\"M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z\"/></svg>",
 "yt": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"5\" fill=\"#ff0033\"/><path transform=\"translate(4.5 4.5) scale(.625)\" fill=\"#ffffff\" d=\"M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z\"/></svg>",
 "kk": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"5\" fill=\"#53fc18\"/><path transform=\"translate(4.5 4.5) scale(.625)\" fill=\"#0b0e0f\" d=\"M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z\"/></svg>",
 "tt": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"5\" fill=\"#000000\"/><path transform=\"translate(4.5 4.5) scale(.625)\" fill=\"#ffffff\" d=\"M12.525.02c1.31-.02 2.61-.01 3.91-.02.08 1.53.63 3.09 1.75 4.17 1.12 1.11 2.7 1.62 4.24 1.79v4.03c-1.44-.05-2.89-.35-4.2-.97-.57-.26-1.1-.59-1.62-.93-.01 2.92.01 5.84-.02 8.75-.08 1.4-.54 2.79-1.35 3.94-1.31 1.92-3.58 3.17-5.91 3.21-1.43.08-2.86-.31-4.08-1.03-2.02-1.19-3.44-3.37-3.65-5.71-.02-.5-.03-1-.01-1.49.18-1.9 1.12-3.72 2.58-4.96 1.66-1.44 3.98-2.13 6.15-1.72.02 1.48-.04 2.96-.04 4.44-.99-.32-2.15-.23-3.02.37-.63.41-1.11 1.04-1.36 1.75-.21.51-.15 1.07-.14 1.61.24 1.64 1.82 3.02 3.5 2.87 1.12-.01 2.19-.66 2.77-1.61.19-.33.4-.67.41-1.06.1-1.79.06-3.57.07-5.36.01-4.03-.01-8.05.02-12.07z\"/></svg>",
 "ig": "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"5\" fill=\"#e4405f\"/><path transform=\"translate(4.5 4.5) scale(.625)\" fill=\"#ffffff\" d=\"M7.0301.084c-1.2768.0602-2.1487.264-2.911.5634-.7888.3075-1.4575.72-2.1228 1.3877-.6652.6677-1.075 1.3368-1.3802 2.127-.2954.7638-.4956 1.6365-.552 2.914-.0564 1.2775-.0689 1.6882-.0626 4.947.0062 3.2586.0206 3.6671.0825 4.9473.061 1.2765.264 2.1482.5635 2.9107.308.7889.72 1.4573 1.388 2.1228.6679.6655 1.3365 1.0743 2.1285 1.38.7632.295 1.6361.4961 2.9134.552 1.2773.056 1.6884.069 4.9462.0627 3.2578-.0062 3.668-.0207 4.9478-.0814 1.28-.0607 2.147-.2652 2.9098-.5633.7889-.3086 1.4578-.72 2.1228-1.3881.665-.6682 1.0745-1.3378 1.3795-2.1284.2957-.7632.4966-1.636.552-2.9124.056-1.2809.0692-1.6898.063-4.948-.0063-3.2583-.021-3.6668-.0817-4.9465-.0607-1.2797-.264-2.1487-.5633-2.9117-.3084-.7889-.72-1.4568-1.3876-2.1228C21.2982 1.33 20.628.9208 19.8378.6165 19.074.321 18.2017.1197 16.9244.0645 15.6471.0093 15.236-.005 11.977.0014 8.718.0076 8.31.0215 7.0301.0839m.1402 21.6932c-1.17-.0509-1.8053-.2453-2.2287-.408-.5606-.216-.96-.4771-1.3819-.895-.422-.4178-.6811-.8186-.9-1.378-.1644-.4234-.3624-1.058-.4171-2.228-.0595-1.2645-.072-1.6442-.079-4.848-.007-3.2037.0053-3.583.0607-4.848.05-1.169.2456-1.805.408-2.2282.216-.5613.4762-.96.895-1.3816.4188-.4217.8184-.6814 1.3783-.9003.423-.1651 1.0575-.3614 2.227-.4171 1.2655-.06 1.6447-.072 4.848-.079 3.2033-.007 3.5835.005 4.8495.0608 1.169.0508 1.8053.2445 2.228.408.5608.216.96.4754 1.3816.895.4217.4194.6816.8176.9005 1.3787.1653.4217.3617 1.056.4169 2.2263.0602 1.2655.0739 1.645.0796 4.848.0058 3.203-.0055 3.5834-.061 4.848-.051 1.17-.245 1.8055-.408 2.2294-.216.5604-.4763.96-.8954 1.3814-.419.4215-.8181.6811-1.3783.9-.4224.1649-1.0577.3617-2.2262.4174-1.2656.0595-1.6448.072-4.8493.079-3.2045.007-3.5825-.006-4.848-.0608M16.953 5.5864A1.44 1.44 0 1 0 18.39 4.144a1.44 1.44 0 0 0-1.437 1.4424M5.8385 12.012c.0067 3.4032 2.7706 6.1557 6.173 6.1493 3.4026-.0065 6.157-2.7701 6.1506-6.1733-.0065-3.4032-2.771-6.1565-6.174-6.1498-3.403.0067-6.156 2.771-6.1496 6.1738M8 12.0077a4 4 0 1 1 4.008 3.9921A3.9996 3.9996 0 0 1 8 12.0077\"/></svg>"
}
PLATFORM_NAME = {"tw": "Twitch", "yt": "YouTube", "kk": "Kick", "tt": "TikTok", "ig": "Instagram"}


def picon(p):
    return f'<img class="pi" src="/assets/platforms/{p}.svg" alt="{PLATFORM_NAME[p]}" title="{PLATFORM_NAME[p]}" width="16" height="16">'


def preview_rows():
    out = []
    for i, (p, c, name, text, cls, above) in enumerate(PREVIEW):
        sys = f'<span class="sys">{e(above)}</span>' if above else ""
        out.append(f'<li{f" class=\"{cls}\"" if cls else ""}>{sys}<time>20:{i + 3:02d}</time>{picon(p)}'
                   f'<b class="{c}">{e(name)}:</b> {e(text)}</li>')
    return "".join(out)


def home():
    main = f"""<div class="wrap hero">
<div class="hero-text">
<h1>All your stream chats. One&nbsp;window.</h1>
<p class="lede">Floppa StreamChat shows your Twitch, YouTube, Kick and TikTok live chats together, the way Chatterino shows Twitch: every emote from Twitch, BetterTTV, FrankerFaceZ and 7TV, badges, replies, highlights and mod tools. Written in Rust, so it stays light next to your game and your stream.</p>
<div class="hero-cta"><a class="btn-dl" href="/download/">{WIN_SVG}Download for Windows</a></div>
<ul class="alts four"><li><a href="/download/#linux">{TUX_SVG}Linux</a></li><li><a href="/download/#android">{AND_SVG}Android</a></li><li><a href="/web/"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 0a8 8 0 100 16A8 8 0 008 0zm5.9 7.2h-2.5a11.6 11.6 0 00-1.2-4.9 6.4 6.4 0 013.7 4.9zM8 1.7c.8.9 1.7 2.9 1.8 5.5H6.2C6.300 4.600 7.200 2.600 8 1.700zM5.800 2.300a11.600 11.600 0 00-1.200 4.900H2.100a6.400 6.400 0 013.700-4.900zM2.100 8.800h2.500c.1 2 .6 3.700 1.200 4.900a6.400 6.400 0 01-3.700-4.900zM8 14.300c-.8-.9-1.700-2.900-1.800-5.500h3.600c-.1 2.600-1 4.600-1.800 5.500zm2.200-.6c.6-1.200 1.100-2.900 1.200-4.900h2.500a6.400 6.400 0 01-3.700 4.900z"/></svg>Browser</a></li><li><a href="{GITHUB}" rel="noopener"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z"/></svg>Code</a></li></ul>
<div class="open"><span>Open source, MIT license</span><span>No ads</span><span>Reading chat needs no login</span></div>
<p class="meta">Version {VER}, updated {UPDATED}. Log in to Twitch only to send messages.</p>
</div>
<picture class="shot"><source media="(max-width: 560px)" srcset="/assets/app-phone.png" width="800" height="1000"><img src="/assets/app.png" width="1240" height="1240" alt="Floppa StreamChat with a sample chat: Twitch, YouTube, Kick, TikTok and Instagram messages in one window" fetchpriority="high"></picture>
</div>
<div class="wrap"><div class="facts">
<a class="fact" href="/features/#both"><b>All chats in one</b><span>Put Twitch, YouTube, Kick and TikTok chats in one split. The platform's icon (or a TW, YT, KK or TT tag, if you like text) shows where each message came from.</span></a>
<a class="fact" href="/features/#emotes"><b>Every emote</b><span>Twitch, BetterTTV, FrankerFaceZ and 7TV, animated and overlay emotes included, plus YouTube, Kick and TikTok emotes.</span></a>
<a class="fact" href="/features/#overlay"><b>Chat overlay for OBS</b><span>Show the merged chat of every platform on your stream. Same look and link options as ChatIS, built in.</span></a>
<a class="fact" href="/features/#light"><b>Light on your PC</b><span>It only redraws when chat changes, at most 25 times a second, and only emotes you can see move.</span></a>
</div></div>
<div class="wrap"><div class="support">
<p><b>Free, no ads, no account.</b> Made by KianFloppa. Support on Patreon means more time for Floppa StreamChat and my other game projects and content.</p>
<a class="btn-line" href="{PATREON}" rel="noopener">Support on Patreon</a>
</div></div>"""
    page("/", "Floppa StreamChat: Twitch, YouTube, Kick and TikTok chat in one window",
         SHORT, main, ld=[SITE_LD, APP_LD],
         extra_head=f'<meta name="msvalidate.01" content="{BING}">\n')


def linux_block():
    if not LINUX_FILE:
        return ""
    return f"""<h2 class="sub" id="linux">Linux</h2>
<div class="dl-card">
<a class="btn-line" href="/{LINUX_FILE}" download>{TUX_SVG}Download for Linux (x86-64)</a>
<p class="meta">Version {VER}, {LINUX_SIZE}. One file for Ubuntu 20.04 and newer, Debian 10 and newer, Fedora, Arch, Linux Mint, SteamOS and other 64-bit distributions, on X11 and Wayland. It updates itself too.</p>
</div>
<ol class="steps">
<li>Make the file runnable: right-click it, Properties, Permissions, allow running it as a program. Or in a terminal: <code>chmod +x {LINUX_FILE}</code></li>
<li>Start it. The first start adds Floppa StreamChat to your app menu.</li>
<li>Settings are saved in <code>~/.config/FloppaStreamChat</code>. Check the file with <code>sha256sum {LINUX_FILE}</code>: <code class="hash">{LINUX.get("sha256", "")}</code></li>
</ol>"""


def android_block():
    if not APK:
        return ""
    return f"""<h2 class="sub" id="android">Android</h2>
<div class="dl-card">
<a class="btn-line" href="/{APK}" download>{AND_SVG}Download for Android (APK)</a>
<p class="meta">Version {APK_VER}, {APK_SIZE}. For Android 8 and newer on 64-bit phones and tablets. Reading chat works like on the PC; the OBS overlay is a PC feature.</p>
</div>
<ol class="steps">
<li>Open the downloaded file. Android asks whether your browser may install apps: allow it for this once.</li>
<li>Tap <b>Install</b>. Google Play Protect may say it doesn't know the app because it isn't on the Play Store; choose <b>Install anyway</b>.</li>
<li>When a new version is out, the app shows <b>Update now</b>: it downloads the new APK and Android installs it over the old one. Your chats and settings stay.</li>
</ol>
<p class="small">Check the file: SHA-256 <code class="hash">{ANDROID.get("sha256", "")}</code></p>"""


def download():
    main = f"""<div class="wrap narrow">
<h1>Download Floppa StreamChat</h1>
<div class="dl-card">
<a class="btn-dl" href="/{EXE}" download>{WIN_SVG}Download {EXE}</a>
<p class="meta">Version {VER}, {SIZE}, updated {UPDATED}. For Windows 10 and 11 (64-bit). One file, no installer and no administrator rights: start it and it updates itself.</p>
</div>
<div class="warn">
<h2>Windows will probably warn you once</h2>
<p>Floppa StreamChat is new and isn't code-signed yet, because a signing certificate costs money every year. So your browser and Windows SmartScreen may say they don't know it. It's a false alarm, and all of the code is <a href="{GITHUB}" rel="noopener">public on GitHub</a>.</p>
<ol class="steps">
<li>Your browser says the file isn't commonly downloaded: choose <b>Keep</b>.</li>
<li>Windows says <b>Windows protected your PC</b>: click <b>More info</b>, then <b>Run anyway</b>.</li>
<li>Put the file in a folder of your choice (for example Documents) and start it from there. Updates replace it in place.</li>
</ol>
</div>
{linux_block()}
{android_block()}
<h2 class="sub">Stuck? Pick what you see</h2>
<details><summary>Your browser blocked the download</summary>
<p><b>Chrome</b> ("suspicious" or "not commonly downloaded"): press Ctrl+J to open your downloads, open the menu next to {EXE}, choose <b>Keep</b> (it may say <b>Download suspicious file</b>) and confirm.</p>
<p><b>Edge</b>: open the downloads (Ctrl+J), open the menu next to the file, choose <b>Keep</b>, then <b>Show more</b> and <b>Keep anyway</b>.</p>
<p><b>Firefox</b>: open the downloads list at the top right, right-click the file and choose <b>Allow Download</b>.</p>
<p>Only keep the file if you downloaded it from floppastreamchat.pages.dev.</p>
</details>
<details><summary>Windows blocked it</summary>
<p><b>Windows protected your PC</b> (SmartScreen): click <b>More info</b>, then <b>Run anyway</b>. It shows because the app is new and not signed yet.</p>
<p><b>Smart App Control</b> blocked it: the app can't start while Smart App Control is on. Please don't switch Smart App Control off just for this: Windows can't switch it back on later without a reset.</p>
</details>
<details><summary>Your antivirus removed it</summary>
<p><b>Microsoft Defender</b>: open Windows Security, go to <b>Virus &amp; threat protection</b>, then <b>Protection history</b>, open the entry for {EXE} and choose <b>Restore</b> or <b>Allow on device</b>.</p>
<p>Other antivirus programs have a quarantine list with a restore button. Restore the file and add it as an exception there.</p>
</details>
<details><summary>The window stays empty or chat doesn't load</summary>
<p>The app needs to reach the chat services directly. A firewall, VPN or school or work network that blocks them also blocks the app. Each split shows its connection state when you hover over its title bar.</p>
<p>YouTube and TikTok chats only exist while the stream is live; the app checks regularly and connects by itself. Kick chat works live and offline.</p>
</details>
<details id="check"><summary>Check that you got the real file</summary>
<p>Open a command window in your Downloads folder and run <code>certutil -hashfile {EXE} SHA256</code>. The result must be exactly this (version {VER}):</p>
<p><code class="hash">{VERSION["sha256"]}</code></p>
<p>The app's own updater checks the same value before it installs an update.</p>
</details>
<p class="small">How to log in to Twitch, add YouTube, Kick and TikTok chat and use the shortcuts is on the <a href="/help/">help page</a>. Every version is in the <a href="/patch-notes/">patch notes</a>.</p>
<p class="small">Floppa StreamChat is free. If it helps you, you can <a href="{PATREON}" rel="noopener">support it on Patreon</a>.</p>
</div>"""
    page("/download/", "Download – Floppa StreamChat",
         f"Download Floppa StreamChat {VER} for Windows, free and open source, and what to click when your browser or SmartScreen warns you.",
         main, crumb="Download")


def features():
    main = f"""<div class="wrap narrow">
<h1>Everything Floppa StreamChat does</h1>
<p class="lede">The look and feel of Chatterino, plus YouTube, Kick and TikTok. Chat is read without logging in; logging in to Twitch lets you send messages, reply and moderate.</p>
<h2 class="sub" id="both">Every platform together</h2>
<ul class="ticks">
<li><b>Merged splits</b><span>A split can hold any mix of Twitch, YouTube, Kick, TikTok and Instagram chats. Messages come in one list in the order they were sent, each with its platform's icon (or a TW, YT, KK, TT or IG text tag).</span></li>
<li><b>Viewers of every platform</b><span>The split header shows the viewers of each live chat, or one total for Twitch, YouTube, Kick and TikTok together, with the breakdown when you hover.</span></li>
<li><b>YouTube without an API key</b><span>Add a channel as @handle, a channel link or a video link. A channel connects by itself whenever it goes live and waits again when the stream ends. YouTube chat is read-only.</span></li>
<li><b>YouTube extras</b><span>Super Chats and Super Stickers with their color and amount, new members, gifted memberships, member badges, moderator and owner tags, and channel emojis.</span></li>
<li><b>Kick chat</b><span>Add a Kick channel by name or link. No login needed. Kick emotes, 7TV emotes, subscriber and moderator badges, name colors, replies, subs, gifted subs and hosts. Deleted messages and bans are shown like on Twitch. Read-only.</span></li>
<li><b>TikTok LIVE chat</b><span>Add a TikTok user as @name. Comments with their emotes and badges, gifts with their diamond value (one line per gift streak), subscriptions, follows and the viewer count. TikTok has no public chat access, so it is read through Euler Stream with your own free key (Settings, TikTok &amp; Instagram). Read-only.</span></li>
<li id="instagram"><b>Instagram Live (Windows and Linux)</b><span>Comments of your own Instagram Live through Meta's official API: one Log in with Instagram, and it renews itself. Viewer count and who joined come from the free <a href="/help/#connector">Chrome connector</a>, with no extra login. Read-only. Going live happens in <a href="{STUDIO}" rel="noopener">Floppa Studio</a>'s Instagram output.</span></li>
<li><b>Twitch without logging in</b><span>Join any channel anonymously. The last 200 messages load when you open a channel, so a split never starts empty.</span></li>
</ul>
<h2 class="sub" id="emotes">Emotes and looks</h2>
<ul class="ticks">
<li><b>Every emote source</b><span>Twitch, BetterTTV, FrankerFaceZ and 7TV, global and channel emotes, animated ones and overlay (zero-width) emotes stacked on the emote before them.</span></li>
<li><b>Emoji that look the same everywhere</b><span>Emoji are drawn as Twemoji images instead of your system font.</span></li>
<li><b>Badges and colors</b><span>Broadcaster, moderator, VIP and more, plus subscriber and channel badges when you're logged in. Name colors that are too dark get brightened so you can read them.</span></li>
<li><b>Hover and click</b><span>Hover an emote to see it big with its name and source. Click a name for its usercard, a link to open it, an @mention for that person.</span></li>
<li><b>Your style</b><span>Font size, zoom, timestamps (12 or 24 hours, with seconds), badges on or off, bold names, alternating rows, lines between messages, always on top.</span></li>
</ul>
<h2 class="sub">Like Chatterino</h2>
<ul class="ticks">
<li><b>Tabs and splits</b><span>As many tabs as you want, each with chats side by side that you resize by dragging the line between them. New messages light up a tab, mentions turn it red.</span></li>
<li><b>Zoom like Chatterino</b><span>Hold Ctrl and turn the mouse wheel to make everything bigger or smaller in 10 % steps. Ctrl+0 goes back to 100 %.</span></li>
<li><b>Live notifications</b><span>A notice, a sound and a flashing taskbar button when a channel in your splits goes live.</span></li>
<li><b>Usercards</b><span>A person's messages in that chat at a glance, with buttons to open their channel, copy their name or mention them.</span></li>
<li><b>Highlights</b><span>Messages with your name or your own words get a red background, a sound and a flashing taskbar button.</span></li>
<li><b>Typing</b><span>Tab completes names and emotes, the emote picker (Ctrl+E) shows every emote of the channel, the arrow keys bring back what you sent before, a counter shows Twitch's 500 character limit, and the send button sends.</span></li>
<li><b>Replies and search</b><span>Reply to a message (right-click it), see what a reply answers above it, and search a split with Ctrl+F.</span></li>
<li><b>Scrolling that stays put</b><span>Scroll up and the chat holds still while new messages arrive; click the bar at the bottom to catch up. Optional: pause while the mouse is over the chat.</span></li>
<li><b>Deleted messages</b><span>Timeouts, bans and deleted messages are greyed out instead of vanishing, like in Chatterino.</span></li>
</ul>
<h2 class="sub" id="overlay">Chat overlay for OBS</h2>
<ul class="ticks">
<li><b>Every platform on stream</b><span>The app runs a transparent chat page on your own PC. Add it to OBS as a Browser source and your viewers see Twitch, YouTube, Kick and TikTok chat together, with emotes, badges and the platforms' icons (or text tags). In Floppa Studio the same chat is built in as a native source, no browser source needed.</span></li>
<li><b>ChatIS look</b><span>Bold text, a soft shadow, messages that fade out after a set time. Size, font and shadow use the same link options as ChatIS, so a link like <code>?fade=30&amp;size=3&amp;font=11&amp;shadow=1</code> looks the same.</span></li>
<li><b>Set up in Settings</b><span>Pick the look and which tab's chats to show, then copy the link. Deleted messages and timeouts disappear from the overlay too. Common bots can be hidden.</span></li>
<li><b>Made for Floppa Studio</b><span>Works in any streaming app with a Browser source. <a href="{STUDIO}" rel="noopener">Floppa Studio</a>, the lean streaming app built from OBS Studio, has no chat of its own and leaves that to StreamChat, and it starts Instagram Live straight from StreamChat.</span></li>
</ul>
<h2 class="sub">Moderation</h2>
<ul class="ticks">
<li><b>From the usercard</b><span>Timeouts of 1 minute, 10 minutes, 1 hour or 1 day, ban and unban, in channels where you are a moderator.</span></li>
<li><b>From the message</b><span>Right-click a message to delete it.</span></li>
<li><b>Every moderator tool</b><span>Chat modes (slow, followers, subs, emote only, unique chat), Shield Mode, clear chat, warnings, raids, shoutouts and announcements, from a menu or typed like /timeout name 10m. AutoMod held messages can be allowed or denied, and messages from restricted users show for mods.</span></li>
<li><b>Your sub emotes</b><span>Every emote your Twitch account owns works in your messages, the emote picker and Tab completion.</span></li>
<li><b>Your channel</b><span>Your own channel is marked in its split. Channel point redemptions show in chat in the reward's color with its name and cost, hype trains are announced, and you can add moderators and VIPs from a user card.</span></li>
<li><b>Channel points</b><span>A window with all your rewards and the redemption queue. Make rewards in the app, then pause, edit, delete, complete or refund them there. Built-in rewards like emote unlocks show up too. In other channels, redemptions, giant emotes and message effects are marked. Some things Twitch doesn't allow apps to do: see <a href="/limitations/">limitations</a>.</span></li>
<li><b>Twitch style</b><span>Animated cheer images, gift bombs as one line and colored sub, bits and raid notices, like on Twitch. On for new installs; switch it off in Settings, Behavior for the plain look.</span></li>
</ul>
<h2 class="sub" id="light">Light on your PC</h2>
<ul class="ticks">
<li><b>Redraws only on change</b><span>A quiet chat costs nothing. A busy one redraws at most 25 times a second, with every new message and emote frame on the same beat.</span></li>
<li><b>Only what you see</b><span>Messages are measured once and only the visible ones are drawn. Emotes animate only while they're on screen.</span></li>
<li><b>Small and native</b><span>One {SIZE} exe written in Rust, no browser inside. Emotes are cached on disk, so the next start is instant, and images nobody looked at for 5 minutes are freed.</span></li>
<li><b>Updates itself</b><span>New versions install when the app starts. While it runs, it never restarts on its own in the middle of your stream.</span></li>
</ul>
<p class="small">The full technical list is in the <a href="{GITHUB}#readme" rel="noopener">README on GitHub</a>.</p>
</div>"""
    page("/features/", "Features – Floppa StreamChat",
         "Twitch, YouTube, Kick and TikTok chat merged in one split, every emote source, usercards, highlights and mod tools, in a light Rust app.",
         main, crumb="Features")


def help_page():
    if BUILTIN_LOGIN:
        login = """<ol class="steps">
<li>Open <b>Settings</b> (top right, or Ctrl+P) and go to <b>Accounts</b>.</li>
<li>Click <b>Log in with Twitch</b>. Your browser opens Twitch's own login page.</li>
<li>Log in and click <b>Authorize</b>. The browser tab says you can close it, and the app is logged in.</li>
</ol>"""
    else:
        login = f"""<ol class="steps">
<li>Open <a href="https://dev.twitch.tv/console/apps/create" rel="noopener">dev.twitch.tv</a> and register an application: any name, OAuth Redirect URL <code>{REDIRECT}</code>, category <b>Chat Bot</b>, client type <b>Public</b>.</li>
<li>Copy its <b>Client ID</b>.</li>
<li>In the app, open <b>Settings</b> (Ctrl+P), go to <b>Accounts</b>, paste the Client ID and click <b>Log in with Twitch</b>.</li>
<li>Log in on Twitch's own page and click <b>Authorize</b>.</li>
</ol>"""
    keys = [("Ctrl+T", "New tab"), ("Ctrl+W", "Close the selected split"), ("Ctrl+F", "Search in the selected split"),
            ("Ctrl+P", "Settings"), ("Ctrl+E", "Emote picker"), ("Ctrl+Tab", "Next tab (with Shift: previous)"), ("Ctrl+1 to 9", "Go to a tab"),
            ("Ctrl + mouse wheel", "Zoom in and out (also Ctrl + and Ctrl -; Ctrl+0 resets)"),
            ("Drag the line between splits", "Resize them; double-click it to make all splits equal"),
            ("Double-click a tab", "Rename it"), ("Tab", "Complete a name or emote (again for the next one)"),
            ("Up and Down", "Messages you sent before"), ("Esc", "Cancel a reply")]
    rows = "".join(f"<li><b>{e(k)}</b><span>{e(v)}</span></li>" for k, v in keys)
    main = f"""<div class="wrap narrow">
<h1>Help</h1>
<p class="lede">Getting set up takes a minute: add your channels, and log in to Twitch if you want to write.</p>
<h2 class="sub">Add your chats</h2>
<p>Click the <b>+</b> next to the tabs for a new tab, or the <b>+</b> in a split's title bar for a split next to it. Enter a Twitch channel, a YouTube channel, a Kick channel, a TikTok user, or any mix: they're merged into one chat. Double-click a split's title to change its channels; separate several channels with commas.</p>
<p>For YouTube, use your @handle (like @KianFloppa), your channel link, or the link of one live video. With a channel, the app waits until you go live and then connects by itself.</p>
<p>For Kick, use the channel name (like kianfloppa) or its kick.com link. No login needed.</p>
<p>For TikTok, use the @name or the tiktok.com link. TikTok chat needs a free Euler Stream key: create an account on eulerstream.com, copy your API key, and paste it in Settings, TikTok &amp; Instagram. The key stays on your PC.</p>
<h2 class="sub" id="instagram">Instagram Live</h2>
<p>Open Settings, TikTok &amp; Instagram and click <b>Log in with Instagram</b> (Meta's login opens in your browser; your Instagram has to be a creator or business account linked to a Facebook Page). Then add your Instagram name as a chat with the <b>+</b> of a tab. The comments of your lives show up by themselves, whatever stream key you use.</p>
<h3 id="connector">Viewers and joins: the Chrome connector</h3>
<p>Meta's API has no viewer count and no joins. The free <b>Floppa StreamChat Connector</b> reads them from your live in your own Chrome (or Edge), where you are logged in to Instagram already, and sends them to the app on your PC (127.0.0.1 only, nothing goes anywhere else). It sends while your live is open in Chrome: Live Producer, or instagram.com/yourname/live. It never sends a request to Instagram of its own.</p>
<ol class="steps">
<li>In the app, open Settings, TikTok &amp; Instagram and click <b>Install in Chrome</b>. Chrome shows its extensions page, the connector's folder opens (Documents\\Floppa StreamChat Connector) and its path is copied.</li>
<li>In Chrome switch on <b>Developer mode</b> (top right). If an older Floppa StreamChat Connector is listed, remove it. (Edge: <code>edge://extensions</code>.)</li>
<li>Click <b>Load unpacked</b>, paste the path with Ctrl+V and choose <b>Select Folder</b>. Tabs that were already open need a reload.</li>
</ol>
<p>Chrome doesn't let apps add extensions by themselves, so these clicks are needed once. After that the app shows "Installed in Chrome" with the version, writes every new version into the same folder (the file "Version ....txt" there says which one), and the connector switches to it by itself within a minute when no Instagram tab is open. Without the app you can also use <a href="/connector/floppa-streamchat-connector.zip">the zip</a>. Source code: <a href="https://github.com/KianFloppa/floppa-streamchat/tree/main/extension" rel="noopener">extension/</a>.</p>
<h2 class="sub" id="overlay">Chat overlay in OBS</h2>
<p>Open Settings, OBS overlay. Choose the size, font, shadow and fade time, then click <b>Copy</b>. In OBS add a <b>Browser</b> source, paste the link as its URL, and set the width and height (for example 600 by 1000). The background is transparent. The overlay works while the app is open.</p>
<p>When you change the look, copy the link again and paste it into the browser source. <b>Open preview in browser</b> shows sample messages so you can place it.</p>
<h2 class="sub">Log in to Twitch</h2>
<p>Only needed to send messages, reply and use the moderation buttons. The login happens on Twitch's own website; the app never sees your password.</p>
{login}
<p class="small">Twitch's login gives the app a token that is saved on your PC in <code>%APPDATA%\\FloppaStreamChat\\settings.json</code>. <b>Log out</b> in Settings removes it.</p>
<h2 class="sub">Shortcuts</h2>
<ul class="ticks">{rows}</ul>
<h2 class="sub">More</h2>
<details><summary>Where are my settings?</summary>
<p>Tabs, channels and settings are in <code>%APPDATA%\\FloppaStreamChat\\settings.json</code>, a log of starts, updates and errors in <code>log.txt</code> next to it, the emote cache in <code>%LOCALAPPDATA%\\FloppaStreamChat\\images</code> (files are deleted after 30 days). Settings has a button to open the folder under <b>About</b>.</p>
</details>
<details><summary>Copying messages</summary>
<p>Right-click a message: copy the message, the name or the whole line, reply, or open the usercard.</p>
</details>
<details><summary>The window stays white or looks wrong</summary>
<p>Open <b>Settings</b>, <b>Appearance</b> and set <b>Renderer</b> to the other option, then restart the app. If it won't open at all, the file <code>%APPDATA%\\FloppaStreamChat\\log.txt</code> says what happened; please send it with a bug report.</p>
</details>
<details><summary>A TikTok chat says it needs a key or the key is not accepted</summary>
<p>Paste your Euler Stream API key in Settings, TikTok &amp; Instagram, then click somewhere else so the field saves. The free plan allows a limited number of TikTok chats at once.</p>
</details>
<details><summary>A Kick chat says it could not reach Kick</summary>
<p>Kick is checked again by itself. If it stays that way, open the log file (Settings, About) and send it along with your report.</p>
</details>
<details><summary>A YouTube chat says offline</summary>
<p>The channel isn't live right now, or YouTube shows its stream under a different channel. The app checks every minute. A link to the live video always works.</p>
</details>
<details><summary>Emotes are missing</summary>
<p>BetterTTV, FrankerFaceZ and 7TV emotes load when you open a channel. If a channel added new emotes while the app was open, choose <b>Reload emotes</b> in the split's menu (the three lines in its title bar).</p>
</details>
<p class="small">Wondering why the app can't show your channel points balance or claim the bonus chest? The <a href="/limitations/">limitations page</a> lists what the platforms don't allow. Something else? See the <a href="/contact/">contact page</a>.</p>
</div>"""
    page("/help/", "Help – Floppa StreamChat",
         "How to add Twitch, YouTube, Kick and TikTok chats to Floppa StreamChat, log in to Twitch to write, the keyboard shortcuts, and where settings are saved.",
         main, crumb="Help")


LIMITS = [
    ("Twitch: channel points", [
        ("See your channel points balance",
         "Twitch's public API has no way for apps to read how many points a viewer has. Only Twitch's own website and app show it.",
         "It shows your own channel's rewards, costs and redemptions."),
        ("Redeem a reward as a viewer",
         "Apps can't spend a viewer's points. Redeeming only works on twitch.tv or in Twitch's own app.",
         "Redemptions by others show in chat as soon as they happen."),
        ("Claim the bonus chest",
         "The public API has no way to claim it. Tools that do it use Twitch's private website interface with your login, which puts your account at risk, so we don't.",
         "Nothing, sorry. Claim it on twitch.tv."),
        ("Change, complete or refund rewards made on the Twitch dashboard",
         "Twitch only lets the app that made a reward change it or complete and refund its redemptions. Rewards you made on twitch.tv belong to Twitch's website.",
         "Make rewards in the app (split menu, Channel points): those can be paused, edited, completed and refunded right from the app. Dashboard rewards still show in chat with their name, cost and color."),
        ("Show which reward someone redeemed in another channel",
         "In channels that aren't yours, Twitch's chat only says that a reward with a text was redeemed, not which one. Rewards without a text aren't sent to apps at all.",
         "Those messages are marked as redeemed with channel points."),
    ]),
    ("Twitch: other things", [
        ("Drops progress and claiming",
         "Drop progress and claiming are only on twitch.tv. The public API gives drop info only to the game companies that run them.",
         "None yet."),
        ("Vote in polls and predictions",
         "The public API lets streamers start and end them, but viewers can't vote through an app.",
         "None yet."),
        ("Follows of any channel",
         "Twitch only tells moderators and the streamer who followed.",
         "Follows show in the Activity feed in channels where you are a moderator or the streamer."),
        ("Messages of restricted users for everyone",
         "Twitch sends messages of users that a channel restricted only to its moderators.",
         "Moderators see them in the app, marked as restricted."),
    ]),
    ("TikTok", [
        ("TikTok LIVE chat without a key",
         "TikTok has no public way for apps to read LIVE chat.",
         "It is read through Euler Stream with your own free key, or on Windows through TikTok's own LIVE page."),
        ("Write in TikTok chat",
         "TikTok has no public way for apps to send LIVE comments.",
         "TikTok chat is read-only."),
    ]),
    ("Instagram Live", [
        ("Comments of other people's lives",
         "Meta's official API only gives the live comments of the account that logged in.",
         "It reads the comments of your own lives, every few seconds, whatever stream key you use."),
        ("Instagram accounts without a Facebook Page",
         "For new apps Meta only offers its API through Facebook login, and that needs a creator or business account linked to a Facebook Page.",
         "Log in with Instagram says what is missing. Link the Page in the Instagram app (Edit profile, Page) and log in again."),
        ("Log in with Instagram for every streamer",
         "Until Meta reviews and approves the app, its login only works for accounts added to the app.",
         "Anyone can paste a token from their own free Meta app instead (Settings, TikTok &amp; Instagram)."),
        ("Viewer count and who joined",
         "Meta's API gives the comments of a live, but not how many people watch or who joined.",
         "The free Chrome connector reads both from your live in your own Chrome and sends them to the app, with no extra login."),
        ("Badges (paid hearts)",
         "Meta's API doesn't say which comments come with a badge.",
         "Badge comments show as normal comments."),
        ("Instant comments",
         "Meta has no live push for live comments, apps have to ask again and again.",
         "It asks every 4 seconds while you are live (well inside Instagram's limits)."),
    ]),
]


def limitations():
    parts = []
    for head, items in LIMITS:
        rows = "".join(f'<li><b>{e(what)}</b><span>{e(why)} <i>What the app does instead:</i> {e(instead)}</span></li>' for what, why, instead in items)
        parts.append(f'<h2 class="sub">{e(head)}</h2>\n<ul class="ticks">{rows}</ul>')
    main = f"""<div class="wrap narrow">
<h1>What the platforms don't allow</h1>
<p class="lede">Things we would like Floppa StreamChat to do, but that Twitch, TikTok, Instagram and the other sites don't let apps do. These are their rules, not missing work: as soon as a platform opens something up, it goes into the app.</p>
{"".join(parts)}
<p class="small">Something here changed, or you know a safe official way? Tell us on the <a href="/contact/">contact page</a>. Everything the app does is on the <a href="/features/">features page</a>.</p>
</div>"""
    page("/limitations/", "What the platforms don't allow – Floppa StreamChat",
         "Channel points, bonus chest, drops, Instagram Live viewers and more: what Twitch, TikTok and Instagram don't let chat apps do, and what we do instead.",
         main, crumb="Limitations")


def patch_notes():
    def item(x, first):
        vid = "v" + x["version"].replace(".", "-")
        return (f'<li id="{vid}"{" class=\"newest\"" if first else ""}><div class="ver">Version {e(x["version"])}'
                f'<small>{nice_date(x["date"]) if x.get("date") else ""}</small></div><p>{e(x["notes"])}</p></li>')
    newest = "".join(item(x, i == 0) for i, x in enumerate(LOG[:10]))
    older = "".join(item(x, False) for x in LOG[10:])
    older_html = f'<details class="older"><summary>Older versions ({len(LOG) - 10})</summary><ul class="notes">{older}</ul></details>' if older else ""
    main = f"""<div class="wrap narrow">
<h1>Patch notes</h1>
<p class="lede">The app installs new versions when it starts and checks every 30 minutes while it runs. The technical changelog is on <a href="{GITHUB}#changelog" rel="noopener">GitHub</a>.</p>
<ul class="notes">{newest}</ul>
{older_html}
</div>"""
    page("/patch-notes/", "Patch notes – Floppa StreamChat",
         f"Every Floppa StreamChat version in plain language, newest first. The latest is version {VER} from {UPDATED}; the app updates itself.",
         main, crumb="Patch notes")


def stats():
    main = """<div class="wrap">
<h1>Live stats</h1>
<p class="lede">Who is on this site right now, and how often Floppa StreamChat was downloaded. Only totals are kept.</p>
<div class="st-grid">
<section class="card st-now"><h2><span class="dot" id="dot"></span>On this site right now</h2><p class="big" id="total">…</p><p class="muted" id="sub">connecting…</p></section>
<section class="card"><h2>Downloads from this site</h2><p class="big" id="dl-30">…</p><p class="muted">past 30 days, <b id="dl-all">…</b> all time</p></section>
<section class="card"><h2>Updates installed by the app</h2><p class="big" id="up-30">…</p><p class="muted">past 30 days, <b id="up-all">…</b> all time</p></section>
<section class="card"><h2>Visitors, past 30 days</h2><p class="big" id="m-u">…</p><p class="muted"><b id="m-v">…</b> visits, including refreshes</p></section>
<section class="card"><h2>Most online at once</h2><p class="big" id="r-m">…</p><p class="muted">past 30 days, <b id="r-a">…</b> all time</p></section>
<section class="card"><h2>Countries right now</h2><div id="countries" class="rows"><p class="muted">…</p></div></section>
<section class="card"><h2>Pages open right now</h2><div id="pages" class="rows"><p class="muted">…</p></div></section>
<section class="card wide"><h2>Top countries, past 30 days</h2><div id="rank" class="rows"><p class="muted">…</p></div></section>
</div>
<p class="small">Downloads and updates count each device once per day. Visitors are counted the same way, by a one-way code made from the IP address, the browser and a random daily code, which is deleted every day. No IP addresses and no cookies are stored. Details in the <a href="/privacy/">privacy policy</a>.</p>
</div>"""
    page("/stats/", "Live stats – Floppa StreamChat",
         "Live stats for Floppa StreamChat: people on the site right now, downloads, app updates and visitors over the past 30 days. Only totals are kept.",
         main, crumb="Live stats", scripts=["stats.js"])


def privacy():
    main = f"""<div class="wrap narrow prose">
<h1>Privacy policy</h1>
<p class="lede">No cookies, no tracking, no ads, no accounts, and the app sends no telemetry. Last updated 12 December 2026.</p>
<h2>1. Who is responsible</h2>
<p>KianFloppa, with address and email in the <a href="{IMPRINT}" rel="noopener">legal imprint</a>. You can also write through the <a href="/contact/">contact page</a>.</p>
<h2>2. Hosting</h2>
<p>This website and the app's update files are hosted by Cloudflare, Inc. (San Francisco, USA) with Cloudflare Pages. To deliver a page or a file, Cloudflare processes your IP address, the date and time, the requested address and your browser or app name. Legal basis: Art. 6(1)(f) GDPR (a working, secure website). Transfers to the USA rely on the EU-US Data Privacy Framework and standard contractual clauses.</p>
<h2>3. Live visitor counter</h2>
<p>While a page is open, it keeps a connection to the counter that shows how many people are on the site (the <a href="/stats/">live stats</a>). The counter holds your country (as Cloudflare reports it) and the page you're on, only in memory while the page is open. To count each device once per day, it makes a one-way code from your IP address, your browser name and a random code that changes every day; those codes are deleted every day at midnight UTC. Daily totals per country are kept for 30 days, and the record of most people online at once is kept. No IP address, cookie or identifier is stored. Legal basis: Art. 6(1)(f) GDPR; you can object under Art. 21 GDPR.</p>
<h2>4. Download and update counter</h2>
<p>When you download {EXE} from this site, or when the app downloads an update of itself, a counter adds one, once per device per day, using the same daily one-way code as above. Only the totals are kept (past 30 days and all time). Legal basis: Art. 6(1)(f) GDPR.</p>
<h2>5. The app</h2>
<p>Floppa StreamChat runs on your PC and saves your tabs, channels, settings and a small log of starts, updates and errors (no chat content) in <code>%APPDATA%\\FloppaStreamChat</code> and an image cache in <code>%LOCALAPPDATA%\\FloppaStreamChat</code>. If you log in to Twitch, the token Twitch gives the app is saved there too, on your PC only.</p>
<p>To show chat, the app connects directly from your PC to the services the chats come from: Twitch (chat, emotes and badges, and Twitch's API when you're logged in), YouTube (the live chat of the channels you added), Kick (channel info and chat of the Kick channels you added), Euler Stream at eulerstream.com (only if you add a TikTok chat: it receives the TikTok user name and your own Euler API key and passes the TikTok LIVE chat back), Instagram at graph.instagram.com (only if you add an Instagram chat: it receives your own Instagram access token and returns your account and the comments of your live broadcast; the token is saved only on your PC), BetterTTV, FrankerFaceZ and 7TV (emotes), recent-messages.robotty.de (the last messages of a Twitch channel when you open it; can be switched off in Settings) and cdn.jsdelivr.net (the Twemoji emoji images). These services receive your IP address and the app's requests, like a browser would, and their own privacy policies apply. Messages you send go to Twitch. The Instagram Live page talks only to Floppa Studio on your own PC (obs-websocket) and hands it the stream URL and key you paste; the key is not saved. If Floppa Studio runs on the same PC, the app reads the local address and password Floppa Studio leaves for it in your Windows user folder, so you don't have to copy them, and tells Floppa Studio every few seconds that it is connected; it also writes its own location to <code>%LOCALAPPDATA%\\FloppaStreamChat\\app-path.txt</code> so Floppa Studio can open it. All of that stays on your PC and can be switched off on the Instagram Live page. Nothing of this passes through me.</p>
<p>The OBS chat overlay is a page served by the app on your own PC (127.0.0.1); nothing else on your network or the internet can open it. When it shows a web font (like Open Sans), the page that OBS opens loads that font from Google Fonts, and the emote and badge images from the services above.</p>
<p>The app also reads <code>/version.json</code> on this website when it starts and every 30 minutes, and downloads updates from here (sections 2 and 4). It sends no telemetry, no crash reports and nothing about your PC or your chats.</p>
<h2>6. Links to other sites</h2>
<p>Links to GitHub, Patreon, Discord, Twitch, floppaland.com and the imprint provider send nothing until you click them. Then their own privacy policies apply.</p>
<h2>7. Email</h2>
<p>If you email me, I use your address and message only to answer you (Art. 6(1)(b) or (f) GDPR) and delete them when they're no longer needed.</p>
<h2>8. Your rights</h2>
<p>You have the right to access (Art. 15 GDPR), rectification (Art. 16), erasure (Art. 17), restriction (Art. 18), data portability (Art. 20) and to object (Art. 21). Write to the email address in the legal imprint. You can also complain to a data protection supervisory authority (Art. 77 GDPR).</p>
</div>"""
    page("/privacy/", "Privacy policy – Floppa StreamChat",
         "Privacy policy of Floppa StreamChat and its website: no cookies, no tracking, no telemetry; which services the app talks to and what stays on your PC.",
         main, crumb="Privacy policy")


def legal():
    main = f"""<div class="wrap narrow prose">
<h1>Terms and license</h1>
<h2>Legal imprint</h2>
<p>The legal imprint (Impressum) of KianFloppa is at <a href="{IMPRINT}" rel="noopener">mein.online-impressum.de/kianfloppa</a>.</p>
<h2>License</h2>
<p>The Android robot is work created and shared by Google, used under <a href="https://creativecommons.org/licenses/by/3.0/" rel="noopener">CC BY 3.0</a>, shown in one colour. The Windows, Linux and Android icons come from Devicon, Simple Icons and Bootstrap Icons; the names and logos belong to their owners.</p>
<p>Floppa StreamChat is free and open source under the <a href="{GITHUB}/blob/main/LICENSE" rel="noopener">MIT license</a>. You may use, copy, change and share it; the license text has to stay with it. The fonts on this site are under the SIL Open Font License (<a href="/fonts/OFL-chakra-petch.txt">Chakra Petch</a>, <a href="/fonts/OFL-atkinson-hyperlegible.txt">Atkinson Hyperlegible</a>). The app shows emoji with Twemoji graphics by Twitter, Inc. and other contributors, licensed under <a href="https://creativecommons.org/licenses/by/4.0/" rel="noopener">CC-BY 4.0</a>.</p>
<h2>Chat content</h2>
<p>Messages, names and emotes shown in the app come from Twitch, YouTube, Kick, TikTok, Instagram, BetterTTV, FrankerFaceZ and 7TV and belong to the people who made them. Their terms apply to what you send and to your accounts there.</p>
<h2>Use at your own risk</h2>
<p>Floppa StreamChat is given away for free; liability is limited as far as the law allows, which for a free gift under German law means intent and gross negligence (&sect; 521 BGB). Nothing here limits liability where the law doesn't allow it.</p>
<h2>Trademarks</h2>
<p>Floppa StreamChat is not affiliated with, endorsed by or connected to Twitch, YouTube, Google, Kick, TikTok, ByteDance, Instagram, Meta, Euler Stream or Chatterino. Twitch is a trademark of Twitch Interactive, Inc. YouTube is a trademark of Google LLC. TikTok is a trademark of ByteDance Ltd. Instagram is a trademark of Meta Platforms, Inc. Kick is a trademark of its owner. Windows is a trademark of Microsoft Corporation. Other names belong to their owners.</p>
<h2>Downloads</h2>
<p>The only official download is on this site. A file from anywhere else may be changed: check it with the SHA-256 value on the <a href="/download/#check">download page</a>.</p>
</div>"""
    page("/legal/", "Terms and license – Floppa StreamChat",
         "Legal imprint, MIT license, Twemoji credit, chat content and trademark notes for Floppa StreamChat, the free Twitch, YouTube, Kick and TikTok chat app.",
         main, crumb="Terms and license")


def contact():
    main = f"""<div class="wrap narrow prose">
<h1>Contact</h1>
<p class="lede">For problems, questions, press and business.</p>
<div class="two">
<section><h2>Email</h2><p>My email address is on my <a href="{CONTACT}" rel="noopener">main contact page</a> and in the <a href="{IMPRINT}" rel="noopener">legal imprint</a>. It's for problems, questions, press and business; I usually reply within a few days.</p></section>
<section><h2>Bugs and ideas</h2><p>Public bug reports and ideas are welcome as <a href="{GITHUB}/issues" rel="noopener">issues on GitHub</a>. For quick questions there's the <a href="{DISCORD}" rel="noopener">Floppa Discord</a>.</p></section>
</div>
<h2>A good bug report has</h2>
<ul class="ticks"><li><b>The Floppa StreamChat version</b><span>It's in Settings under About and on the <a href="/patch-notes/">patch notes</a>.</span></li>
<li><b>Your system</b><span>Windows: press Windows+R, type winver, press Enter. Linux: your distribution and whether you use X11 or Wayland.</span></li>
<li><b>Which channel</b><span>The channels of the split (Twitch, YouTube, Kick or TikTok), and what its title bar says when you hover over it.</span></li>
<li><b>What you saw</b><span>A screenshot helps most.</span></li></ul>
<p class="small">Security problems: please report them privately by email first. What happens with your email is in the <a href="/privacy/">privacy policy</a>.</p>
</div>"""
    page("/contact/", "Contact – Floppa StreamChat",
         "Contact KianFloppa about Floppa StreamChat: email for problems, press and business, GitHub issues for bug reports, and what a good report needs.",
         main, crumb="Contact")


def not_found():
    main = """<div class="wrap narrow"><h1>Page not found</h1>
<p class="lede">This address doesn't exist (any more). The site has a <a href="/download/">download page</a>, the <a href="/features/">features</a> and the <a href="/help/">help page</a>.</p></div>"""
    page("/404/", "Page not found – Floppa StreamChat",
         "This page of the Floppa StreamChat website doesn't exist. Go to the download page, the features or the help page.",
         main, noindex=True)


# ---------------------------------------------------------------- files around the pages

def write(rel, text):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    if not p.exists() or p.read_text(encoding="utf-8") != text:
        p.write_text(text, encoding="utf-8")


def og_image():
    """1200 x 630 share picture, drawn with the site's own fonts and icon"""
    from fontTools.ttLib import TTFont
    from PIL import Image, ImageDraw, ImageFont

    def font(name, size):
        f = TTFont(str(OUT / "fonts" / name))
        f.flavor = None
        b = io.BytesIO()
        f.save(b)
        b.seek(0)
        return ImageFont.truetype(b, size)
    img = Image.new("RGB", (1200, 630), "#1a1d21")
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, 1200, 8], fill="#a970ff")
    icon = Image.open(OUT / "icon.png").convert("RGBA").resize((96, 96), Image.LANCZOS)
    img.paste(icon, (80, 92), icon)
    big = font("chakra-petch-latin-700-normal.woff2", 64)
    d.text((196, 104), "FLOPPA", font=big, fill="#eceef0")
    d.text((196 + d.textlength("FLOPPA ", font=big), 104), "STREAMCHAT", font=big, fill="#a970ff")
    head = font("chakra-petch-latin-700-normal.woff2", 76)
    d.text((80, 250), "All stream chats, one window.", font=head, fill="#eceef0")
    d.text((80, 336), "One window.", font=head, fill="#eceef0")
    body = font("atkinson-hyperlegible-latin-400-normal.woff2", 34)
    d.text((80, 470), "Every emote, Chatterino style. Free and open source.", font=body, fill="#a3abb4")
    d.text((80, 520), "floppastreamchat.pages.dev", font=font("atkinson-hyperlegible-latin-700-normal.woff2", 34), fill="#c9a8ff")
    buf = io.BytesIO()
    img.save(buf, "PNG")
    p = OUT / "assets" / "og.png"
    if not p.exists() or p.read_bytes() != buf.getvalue():
        p.write_bytes(buf.getvalue())


def icons():
    """site icon and favicon from the app's own icon"""
    from PIL import Image
    src = Image.open(ROOT / "assets" / "icon_1024.png").convert("RGBA")
    for name, size in (("icon.png", 128), ("favicon.png", 48)):
        buf = io.BytesIO()
        src.resize((size, size), Image.LANCZOS).save(buf, "PNG")
        p = OUT / name
        if not p.exists() or p.read_bytes() != buf.getvalue():
            p.write_bytes(buf.getvalue())


def overlay_maker():
    fonts = ["Baloo Tammudu", "Segoe UI", "Roboto", "Lato", "Noto Sans", "Source Code Pro", "Impact", "Comfortaa",
             "Dancing Script", "Indie Flower", "Open Sans", "Alsina"]
    font_opts = "".join(f'<option value="{i}"{" selected" if i == 11 else ""}>{f}</option>' for i, f in enumerate(fonts, 1))
    faq = [
        ("How do I add the chat overlay to OBS?", "Make your link here, click Copy, then in OBS add a Browser source, paste the link as its URL and set the width and height, for example 600 by 1000. The background is transparent."),
        ("Is it free?", "Yes. The overlay and the Floppa StreamChat app are free and open source (MIT license), with no account, no watermark and no limits."),
        ("Does it show BetterTTV, FrankerFaceZ and 7TV emotes?", "Yes, all three plus Twitch emotes and badges, in the sharpest size each service has, including animated and zero-width emotes."),
        ("Can it show TikTok LIVE chat?", "Yes. Add your TikTok name and a free Euler Stream key: TikTok comments and gifts appear in the same overlay as Twitch chat."),
        ("What about YouTube and Kick chat?", "YouTube and Kick don't let other websites read their chat. The free Floppa StreamChat app can: it shows Twitch, YouTube, Kick and TikTok in one overlay with this same look."),
        ("Do deleted messages and timeouts disappear?", "Yes. When a moderator deletes a message, times out or bans someone, it is removed from the overlay right away."),
    ]
    faq_ld = {"@context": "https://schema.org", "@type": "FAQPage", "mainEntity": [
        {"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": a}} for q, a in faq]}
    tool_ld = {"@context": "https://schema.org", "@type": "WebApplication", "name": "Floppa StreamChat chat overlay maker",
               "url": HOST + "/overlay/", "applicationCategory": "MultimediaApplication", "operatingSystem": "Any (OBS browser source)",
               "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"},
               "description": "Free chat overlay for OBS: Twitch and TikTok LIVE chat with BTTV, FFZ and 7TV emotes, fonts, outline, shadow, fade and animations."}
    faq_html = "".join(f"<details><summary>{e(q)}</summary><p>{e(a)}</p></details>\n" for q, a in faq)
    main = f"""<section class="hero"><div class="wrap">
<h1>Free chat overlay for OBS</h1>
<p class="lede">Put your Twitch chat, and TikTok LIVE chat too, on your stream. Pick the look, copy the link, paste it into OBS as a Browser source. No account, no watermark.</p>
</div></section>
<section class="sec"><div class="wrap om">
<form id="om" class="om-form" autocomplete="off">
<div class="om-row"><label for="om-twitch">Twitch channel</label><input id="om-twitch" name="twitch" maxlength="25" placeholder="your channel name"></div>
<div class="om-row"><label for="om-tiktok">TikTok user (optional)</label><input id="om-tiktok" name="tiktok" maxlength="31" placeholder="@name"></div>
<div class="om-row"><label for="om-key">Euler Stream key, for TikTok</label><input id="om-key" name="key" maxlength="200" type="password" placeholder="free key from eulerstream.com"></div>
<div class="om-grid">
<label>Size <select name="size"><option value="1">Small</option><option value="2">Medium</option><option value="3" selected>Large</option></select></label>
<label>Font <select name="font">{font_opts}</select></label>
<label>Outline <select name="stroke"><option value="0">Off</option><option value="1">Thin</option><option value="2">Medium</option><option value="3">Thick</option><option value="4">Thicker</option></select></label>
<label>Shadow <select name="shadow"><option value="0">Off</option><option value="1" selected>Small</option><option value="2">Medium</option><option value="3">Large</option></select></label>
<label>Fade after <select name="fade"><option value="0">Never</option><option value="15">15 s</option><option value="30" selected>30 s</option><option value="60">60 s</option><option value="120">2 min</option></select></label>
</div>
<div class="om-checks">
<label><input type="checkbox" name="animate"> Slide in new messages</label>
<label><input type="checkbox" name="caps"> Capital letters</label>
<label><input type="checkbox" name="commands"> Hide !commands</label>
<label><input type="checkbox" name="bots"> Hide bots (Nightbot, StreamElements, ...)</label>
<label><input type="checkbox" name="badges"> Hide badges</label>
<label><input type="checkbox" name="tagtext"> Text tags (TW, TT) instead of icons</label>
<label><input type="checkbox" name="tags"> Hide platform icons</label>
</div>
</form>
<div class="om-side">
<p class="small">Preview</p>
<div class="om-pv" id="om-pv"><iframe id="om-preview" class="om-preview" title="Overlay preview" src="/overlay/chat/?demo=1&amp;size=3&amp;font=11&amp;shadow=1&amp;fade=30"></iframe></div>
<p class="small">Shown at the size it has in OBS (600 x 720), scaled to fit.</p>
<label class="small" for="om-url">Your link for OBS</label>
<input id="om-url" class="om-url" readonly value="">
<p><button type="button" id="om-copy" class="btn-dl">Copy link</button> <a id="om-open" class="btn-line" href="/overlay/chat/" rel="noopener">Open</a></p>
<p class="small" id="om-msg" role="status"></p>
</div>
</div></section>
<section class="sec"><div class="wrap">
<h2 class="sub">Better than the usual chat overlays</h2>
<ul class="ticks">
<li><b>Twitch and TikTok in one overlay</b><span>Both chats in one list, with the platform's icon in front of each name (or a TW or TT text tag).</span></li>
<li><b>Every emote, sharp</b><span>Twitch, BetterTTV, FrankerFaceZ and 7TV emotes and badges, loaded in their largest size so they stay crisp on big text. Animated and zero-width emotes work.</span></li>
<li><b>Moderation shows</b><span>Deleted messages, timeouts and bans disappear from the overlay at once.</span></li>
<li><b>Your look</b><span>12 fonts, three sizes, outline, shadow, fade-out, slide-in animation, capital letters, hidden commands and bots.</span></li>
<li><b>All four platforms with the app</b><span>The free <a href="/download/">Floppa StreamChat app</a> has the same overlay built in and adds YouTube and Kick chat, so Twitch, YouTube, Kick and TikTok are on screen together.</span></li>
<li><b>Even lighter in Floppa Studio</b><span>Streaming with <a href="https://floppastudio.pages.dev/features/#native" rel="noopener">Floppa Studio</a>? Its native StreamChat chat source shows the app's chat without a browser source, so no hidden browser runs for it.</span></li>
</ul>
<h2 class="sub">Questions</h2>
{faq_html}</div></section>"""
    page("/overlay/", "Free OBS Chat Overlay Maker for Twitch and TikTok – Floppa StreamChat",
         "Make a free chat overlay for OBS: Twitch and TikTok LIVE chat with 7TV, BTTV and FFZ emotes, fonts, outline, shadow and fade. Copy the link, done.",
         main, crumb="Chat overlay", ld=[tool_ld, faq_ld], scripts=["overlay-maker.js"])


def sitemap_and_more():
    state_p = ROOT / "tools" / "site_lastmod.json"
    state = json.loads(state_p.read_text()) if state_p.exists() else {}
    urls = []
    for path, doc in PAGES.items():
        if path == "/404/":
            continue
        h = hashlib.sha256(doc.encode()).hexdigest()
        if state.get(path, {}).get("hash") != h:
            state[path] = {"hash": h, "lastmod": TODAY.isoformat()}
        img = f"<image:image><image:loc>{HOST}/assets/og.png</image:loc></image:image>" if path == "/" else ""
        urls.append(f"<url><loc>{HOST}{path}</loc><lastmod>{state[path]['lastmod']}</lastmod>{img}</url>")
    # the browser version (its own page, not built by page()): listed too, dated by its files
    web_hash = hashlib.sha256(b"".join((ROOT / "src" / "web" / n).read_bytes() for n in ("index.html", "web.css", "web.js"))).hexdigest()
    if state.get("/web/", {}).get("hash") != web_hash:
        state["/web/"] = {"hash": web_hash, "lastmod": TODAY.isoformat()}
    urls.append(f"<url><loc>{HOST}/web/</loc><lastmod>{state['/web/']['lastmod']}</lastmod></url>")
    state_p.write_text(json.dumps(state, indent=1, sort_keys=True) + "\n")
    write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" '
          'xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">\n' + "\n".join(urls) + "\n</urlset>\n")
    write("robots.txt", f"User-agent: *\nAllow: /\nDisallow: /api/\nSitemap: {HOST}/sitemap.xml\n")
    write(f"{INDEXNOW_KEY}.txt", INDEXNOW_KEY)
    write("googlee3e2342532254b80.html", "google-site-verification: googlee3e2342532254b80.html")  # Search Console ownership: never remove
    write(".well-known/security.txt", f"# Security contact for floppastreamchat.pages.dev (RFC 9116). Please report problems privately first.\n"
          f"Contact: {CONTACT}\nExpires: 2027-11-14T00:00:00.000Z\nPreferred-Languages: en, de\n"
          f"Canonical: {HOST}/.well-known/security.txt\n")
    write("llms.txt", f"""# Floppa StreamChat

> Floppa StreamChat is a free, open-source (MIT) chat app for Windows, Linux and Android by the indie developer KianFloppa. It shows Twitch, YouTube, Kick and TikTok live chat together in one window, in the style of Chatterino: tabs and splits, merged splits with platform icons, Twitch, BetterTTV, FrankerFaceZ and 7TV emotes (animated and zero-width), Twemoji, badges, replies, highlights, usercards and moderation. YouTube and Kick chat need no API key or login; TikTok LIVE chat is read through Euler Stream with the user's own free key; Twitch chat can be read anonymously and written after logging in. Written in Rust (egui). Newest version: {VER} ({UPDATED}). It updates itself. Not affiliated with Twitch, YouTube, Google, Kick, TikTok or Chatterino.

## Pages
- [Home]({HOST}/): what Floppa StreamChat does
- [Download]({HOST}/download/): the download, SHA-256, and what to do about SmartScreen warnings
- [Web version]({HOST}/web/): the app in the browser, nothing to install: Twitch, YouTube, Kick and TikTok chat in tabs and splits, Twitch login, usercards with mod tools, highlights, emote picker
- [Features]({HOST}/features/): everything the app does
- [Help]({HOST}/help/): adding chats, logging in to Twitch, shortcuts
- [Limitations]({HOST}/limitations/): what Twitch and TikTok don't let chat apps do (channel points balance, redeeming, bonus chest, drops)
- [Patch notes]({HOST}/patch-notes/): every version in plain language
- [Live stats]({HOST}/stats/): visitors, downloads and app updates (totals only)
- [Privacy policy]({HOST}/privacy/), [Terms and license]({HOST}/legal/), [Contact]({HOST}/contact/)

## Elsewhere
- Source code and changelog: {GITHUB}
- Official download address: {HOST}/download/ (anything else is not official)
- All KianFloppa sites: https://kianfloppa.pages.dev/
""")
    items = []
    for x in LOG[:30]:
        pub = ""
        if x.get("date"):
            dt = datetime.datetime.combine(datetime.date.fromisoformat(x["date"]), datetime.time(12), zoneinfo.ZoneInfo("Europe/Berlin"))
            pub = dt.strftime("%a, %d %b %Y %H:%M:%S %z")
        vid = "v" + x["version"].replace(".", "-")
        items.append(f"<item><title>Floppa StreamChat {e(x['version'])}</title><link>{HOST}/patch-notes/#{vid}</link>"
                     f"<guid isPermaLink=\"false\">floppastreamchat-{e(x['version'])}</guid><pubDate>{pub}</pubDate><description>{e(x['notes'])}</description></item>")
    write("feed.xml", f"""<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Floppa StreamChat patch notes</title><link>{HOST}/patch-notes/</link>
<description>Every Floppa StreamChat version in plain language.</description><language>en</language>
{"".join(items)}
</channel></rss>
""")


def connector_zip():
    """The Chrome connector (extension/) as a zip for the help page; fixed dates so it only changes when a file does."""
    import zipfile
    src = ROOT / "extension"
    out = OUT / "connector" / "floppa-streamchat-connector.zip"
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(src.iterdir()):
            if f.is_file():
                info = zipfile.ZipInfo(f"floppa-streamchat-connector/{f.name}", date_time=(2026, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                z.writestr(info, f.read_bytes())


def main():
    (OUT / "assets").mkdir(exist_ok=True)
    for f in sorted(SRC.iterdir()):  # site.css and the scripts
        target = OUT / "assets" / f.name
        data = f.read_bytes()
        if not target.exists() or target.read_bytes() != data:
            target.write_bytes(data)
    icons()
    og_image()
    connector_zip()
    for build in (home, overlay_maker, download, features, help_page, limitations, patch_notes, stats, privacy, legal, contact, not_found):
        build()
    for path, doc in PAGES.items():
        write("404.html" if path == "/404/" else ("index.html" if path == "/" else path.strip("/") + "/index.html"), doc)
    # The overlay page itself (what OBS loads): same files as the app's built-in overlay.
    for k, svg in PLATFORM_SVG.items():
        write(f"assets/platforms/{k}.svg", svg)
    for name in ("index.html", "overlay.css", "overlay.js"):
        write("overlay/chat/" + name, (ROOT / "src" / "overlay" / name).read_text())
    # The browser version of the app (src/web/, docs/WEB.md): its own files, its own rules in _headers (/web/*).
    for name in ("index.html", "web.css", "web.js"):
        write("web/" + name, (ROOT / "src" / "web" / name).read_text())
    # the mention sound (Android notification sound "Ariel", Apache 2.0, the same as FINALS DATA's and Floppa Studio's)
    (OUT / "web" / "ping.ogg").write_bytes((ROOT / "src" / "web" / "ping.ogg").read_bytes())
    sitemap_and_more()
    print(f"site built: {len(PAGES)} pages, version {VER}")


if __name__ == "__main__":
    main()
