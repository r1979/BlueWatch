#!/usr/bin/env python3
"""Generate static HTML mockups of the planned Leptos UI and render 1920x1080 PNG images.

Run: python3 docs/mockups/build.py
Needs Google Chrome (headless) for the PNG step.
"""
import math
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "png")
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
os.makedirs(OUT, exist_ok=True)

NAV = [
    ("dashboard", "Dashboard", "▦"),
    ("devices", "Devices", "☰"),
    ("radar", "Radar", "◎"),
    ("drone", "Drone warning", "✈"),
    ("crowd", "Crowd", "⁂"),
    ("rf", "RF log", "∿"),
    ("mesh", "Mesh", "⬡"),
    ("ears", "Ears", "◉"),
    ("settings", "Settings", "⚙"),
]


def rng(seed):
    return random.Random(seed)


def shell(active, title, crumb, body, grid="1fr", rows="1fr", drone_alert=False, extra_chip=""):
    nav = ""
    for key, label, icon in NAV:
        badge = '<span class="badge">1</span>' if key == "drone" and drone_alert else ""
        on = " on" if key == active else ""
        nav += f'<a class="{on}"><i style="font-style:normal;text-align:center">{icon}</i>{label}{badge}</a>'
    return f"""<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="style.css"></head><body>
<div class="app">
<aside class="side">
  <div class="logo"><svg viewBox="0 0 24 24" fill="none" stroke="#5b8cff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7l10 10-5 5V2l5 5L7 17"/></svg><div><b>Blue</b><span>Watch</span></div></div>
  <div class="nav">{nav}<div class="sec">Site</div>
    <a style="color:var(--text)"><i class="dot" style="margin:0 4px"></i>Cabin<span class="mute" style="margin-left:auto;font-size:11px">23 today</span></a>
    <a><i class="dot a" style="margin:0 4px"></i>Harbour<span class="mute" style="margin-left:auto;font-size:11px">lagging</span></a>
  </div>
  <div class="sidefoot">
    <div class="row"><span><i class="dot"></i>daemon</span><span>v3.0.0-rc2</span></div>
    <div class="row"><span>uptime</span><span>12d 04h</span></div>
    <div class="row"><span>chain</span><span class="gr">verified</span></div>
  </div>
</aside>
<div class="main">
  <header class="top"><h1>{title}</h1><span class="crumb">{crumb}</span>
    <div class="search"><span>⌕</span>Search devices, MAC, vendor, name…<kbd>⌘K</kbd></div>
    {extra_chip}<span class="chip live"><i class="dot" style="margin-right:5px"></i>SSE live</span>
    <span class="chip on">ICE</span><span class="chip">CYBER</span><div class="avatar">RM</div></header>
  <div class="content" style="grid-template-columns:{grid};grid-template-rows:{rows}">{body}</div>
</div></div></body></html>"""


# ---------- svg helpers ----------
def spark(vals, w, h, color="#22d3ee", fill=True, mn=None, mx=None, sw=1.6):
    mn = min(vals) if mn is None else mn
    mx = max(vals) if mx is None else mx
    pts = []
    for i, v in enumerate(vals):
        x = i * w / (len(vals) - 1)
        y = h - (v - mn) / ((mx - mn) or 1) * (h - 4) - 2
        pts.append((x, y))
    d = "M" + " L".join(f"{x:.1f},{y:.1f}" for x, y in pts)
    area = f'<path d="{d} L{w},{h} L0,{h} Z" fill="{color}" opacity=".13"/>' if fill else ""
    return f'<svg width="100%" height="{h}" viewBox="0 0 {w} {h}" preserveAspectRatio="none">{area}<path d="{d}" fill="none" stroke="{color}" stroke-width="{sw}" vector-effect="non-scaling-stroke"/></svg>'


def bars(vals, w, h, color="#5b8cff", gap=2, mx=None):
    mx = mx or max(vals)
    bw = (w - gap * (len(vals) - 1)) / len(vals)
    s = ""
    for i, v in enumerate(vals):
        bh = max(1, v / mx * h)
        s += f'<rect x="{i * (bw + gap):.1f}" y="{h - bh:.1f}" width="{bw:.1f}" height="{bh:.1f}" rx="1" fill="{color}"/>'
    return f'<svg width="100%" height="{h}" viewBox="0 0 {w} {h}" preserveAspectRatio="none">{s}</svg>'


def wedge(cx, cy, r0, r1, a0, a1):
    def p(r, a):
        a = math.radians(a - 90)
        return cx + r * math.cos(a), cy + r * math.sin(a)
    x0, y0 = p(r1, a0)
    x1, y1 = p(r1, a1)
    x2, y2 = p(r0, a1)
    x3, y3 = p(r0, a0)
    return f"M{x0:.1f},{y0:.1f} A{r1},{r1} 0 0 1 {x1:.1f},{y1:.1f} L{x2:.1f},{y2:.1f} A{r0},{r0} 0 0 0 {x3:.1f},{y3:.1f}Z"


def polar_clock(size, now_h=1.08, seed=3, label="01:05"):
    r = rng(seed)
    c = size / 2
    r0, rmax = size * 0.19, size * 0.41
    s = f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}">'
    for rr in (r0, (r0 + rmax) / 2, rmax):
        s += f'<circle cx="{c}" cy="{c}" r="{rr:.0f}" fill="none" stroke="#1a2736" stroke-dasharray="2 4"/>'
    base = [0.18, 0.12, 0.1, 0.1, 0.12, 0.2, 0.4, 0.6, 0.7, 0.62, 0.55, 0.6, 0.65, 0.6, 0.55, 0.6, 0.7, 0.85, 0.8, 0.7, 0.55, 0.4, 0.3, 0.22]
    for h in range(24):
        a0, a1 = h * 15 + 1.2, h * 15 + 13.8
        if h > now_h + 1:
            v = base[h] * 0.0
        else:
            v = base[h] * (0.8 + r.random() * 0.4)
        s += f'<path d="{wedge(c, c, r0, rmax, a0, a1)}" fill="#0f1a28"/>'
        if v:
            rr = r0 + v * (rmax - r0)
            col = "#22d3ee" if h == int(now_h) else "#2b7a95"
            s += f'<path d="{wedge(c, c, r0, rr, a0, a1)}" fill="{col}" opacity="{1 if h == int(now_h) else .75}"/>'
        u = base[h]
        ru = r0 + u * (rmax - r0)
        ang = math.radians(h * 15 + 7.5 - 90)
        s += f'<circle cx="{c + ru * math.cos(ang):.1f}" cy="{c + ru * math.sin(ang):.1f}" r="2" fill="#e2e8f0" opacity=".6"/>'
    ang = math.radians(now_h * 15 - 90)
    s += f'<line x1="{c}" y1="{c}" x2="{c + (rmax + 6) * math.cos(ang):.1f}" y2="{c + (rmax + 6) * math.sin(ang):.1f}" stroke="#fbbf24" stroke-width="2"/>'
    for h, t in ((0, "00"), (6, "06"), (12, "12"), (18, "18")):
        a = math.radians(h * 15 - 90)
        s += f'<text x="{c + (rmax + 16) * math.cos(a):.0f}" y="{c + (rmax + 16) * math.sin(a) + 4:.0f}" fill="#6a7e93" font-size="11" text-anchor="middle">{t}</text>'
    s += f'<text x="{c}" y="{c + 6}" text-anchor="middle" fill="#e6f1f8" font-size="{size * 0.075:.0f}" font-weight="700">{label}</text>'
    s += f'<text x="{c}" y="{c + 24}" text-anchor="middle" fill="#6a7e93" font-size="10">now</text></svg>'
    return s


def land(w, h, seed=1, water="#07101a", land_c="#0e1a27", edge="#16283a", n=6):
    r = rng(seed)
    s = f'<rect width="{w}" height="{h}" fill="{water}"/>'
    for gx in range(0, w, 60):
        s += f'<line x1="{gx}" y1="0" x2="{gx}" y2="{h}" stroke="#0b1622" />'
    for gy in range(0, h, 60):
        s += f'<line x1="0" y1="{gy}" x2="{w}" y2="{gy}" stroke="#0b1622" />'
    for _ in range(n):
        cx, cy = r.random() * w, r.random() * h
        rad = 60 + r.random() * 150
        pts = []
        for k in range(14):
            a = k / 14 * 2 * math.pi
            rr = rad * (0.55 + r.random() * 0.6)
            pts.append((cx + rr * math.cos(a) * 1.4, cy + rr * math.sin(a)))
        d = "M" + " L".join(f"{x:.0f},{y:.0f}" for x, y in pts) + "Z"
        s += f'<path d="{d}" fill="{land_c}" stroke="{edge}" stroke-width="1.5" stroke-linejoin="round"/>'
    return s


def radar(size, seed=5, blips=None, sweep=-35, labels=True, rings=(0.25, 0.5, 0.75, 1.0), unit="m", rmax_label=("50", "100", "150", "200")):
    c = size / 2
    R = size / 2 - 22
    s = f'<svg width="{size}" height="{size}" viewBox="0 0 {size} {size}"><defs><linearGradient id="sw{seed}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#22d3ee" stop-opacity="0"/><stop offset="1" stop-color="#22d3ee" stop-opacity=".55"/></linearGradient></defs>'
    s += f'<circle cx="{c}" cy="{c}" r="{R}" fill="#071019"/>'
    for i, f in enumerate(rings):
        s += f'<circle cx="{c}" cy="{c}" r="{R * f:.0f}" fill="none" stroke="#1c2c3d" stroke-dasharray="3 5"/>'
        s += f'<text x="{c + 4}" y="{c - R * f + 12:.0f}" fill="#41546a" font-size="10">{rmax_label[i]}{unit}</text>'
    for a in range(0, 360, 30):
        t = math.radians(a - 90)
        s += f'<line x1="{c}" y1="{c}" x2="{c + R * math.cos(t):.0f}" y2="{c + R * math.sin(t):.0f}" stroke="#122030"/>'
    for a, t in ((0, "N"), (90, "E"), (180, "S"), (270, "W")):
        tt = math.radians(a - 90)
        s += f'<text x="{c + (R + 12) * math.cos(tt):.0f}" y="{c + (R + 12) * math.sin(tt) + 4:.0f}" fill="#6a7e93" font-size="11" text-anchor="middle">{t}</text>'
    a0, a1 = sweep - 55, sweep
    s += f'<path d="{wedge(c, c, 0, R, a0, a1)}" fill="url(#sw{seed})" opacity=".8"/>'
    t = math.radians(a1 - 90)
    s += f'<line x1="{c}" y1="{c}" x2="{c + R * math.cos(t):.0f}" y2="{c + R * math.sin(t):.0f}" stroke="#22d3ee" stroke-width="1.5"/>'
    r = rng(seed)
    pts = blips or []
    for (ang, dist, col, name, big) in pts:
        t = math.radians(ang - 90)
        x, y = c + R * dist * math.cos(t), c + R * dist * math.sin(t)
        rr = 6 if big else 4
        s += f'<circle cx="{x:.0f}" cy="{y:.0f}" r="{rr + 5}" fill="{col}" opacity=".15"/><circle cx="{x:.0f}" cy="{y:.0f}" r="{rr}" fill="{col}"/>'
        if labels and name:
            s += f'<text x="{x + 10:.0f}" y="{y + 4:.0f}" fill="#cbd7e3" font-size="11">{name}</text>'
    s += f'<circle cx="{c}" cy="{c}" r="6" fill="#071019" stroke="#22d3ee" stroke-width="2"/></svg>'
    return s


def tag(cls, text):
    return f'<span class="tag {cls}">{text}</span>'


# ---------- pages ----------
def page_dashboard():
    r = rng(11)
    cats = [("Smart TV", 8, "#5b8cff", 0), ("Kitchen Speaker", 11, "#5b8cff", 1), ("Wireless Headset", 36, "#5b8cff", 1),
            ("Car Bluetooth", 126, "#5b8cff", 0), ("Robot Vacuum", 16, "#5b8cff", 1), ("Smart Watch", 23, "#5b8cff", 1),
            ("Guest Phone", 5, "#5b8cff", 1), ("Fitness Tracker", 7, "#5b8cff", 0), ("Doorbell Camera", 5, "#5b8cff", 1),
            ("Smart Plug", 1, "#5b8cff", 0), ("E-bike Lock", 1, "#5b8cff", 0), ("Tablet", 1, "#5b8cff", 1)]
    mx = 126
    catrows = ""
    for n, v, col, fl in cats:
        w = max(3, v / mx * 120)
        flag = f'<i class="dot" style="margin:0;width:6px;height:6px"></i>' if fl else '<i style="width:6px"></i>'
        catrows += f'<div class="it" style="padding:5px 0"><span class="grow">{n}</span><span class="bar" style="width:{w:.0f}px"></span><span style="width:30px;text-align:right">{v}</span>{flag}</div>'
    col1 = f"""<div class="card"><div class="h">Categories<span class="r">+ new</span></div><div class="list">{catrows}</div></div>"""

    devs = [
        ("t-tv", "TV/Display", "Living-room TV", "A4:77:33:••:••:1C", "Samsung", -58, 69714, "now"),
        ("t-spk", "Speaker", "Kitchen Speaker", "F0:D2:F1:••:••:90", "Amazon", -64, 70005, "now"),
        ("t-ph", "Phone", "Guest Phone", "6E:3A:••:••:••:B1", "— (RPA)", -71, 14122, "now"),
        ("t-pc", "Computer", "Smart Plug", "50:02:91:••:••:7E", "Espressif", -77, 69277, "now"),
        ("t-iot", "IoT", "Fitness Tracker", "E4:5F:01:••:••:22", "Garmin", -82, 66631, "now"),
        ("t-prt", "Printer", "Wireless Headset", "00:1B:66:••:••:4A", "Sennheiser", -69, 43790, "now"),
        ("t-ph", "Phone", "Pixel 8", "DA:A1:19:••:••:03", "Google", -60, 2216, "12 s"),
        ("t-unk", "Unknown", "Unknown", "42:11:••:••:••:5F", "—", -91, 3, "41 s"),
        ("t-iot", "IoT", "Doorbell Camera", "B8:27:EB:••:••:19", "Raspberry Pi", -73, 8142, "1 m"),
        ("t-spk", "Speaker", "Kitchen Speaker", "F0:D2:F1:••:••:91", "Amazon", -66, 5120, "2 m"),
    ]
    rows = ""
    for cls, c, nm, mac, ven, rssi, sig, ls in devs:
        pct = max(5, min(100, (rssi + 100) * 1.6))
        col = "#34d399" if rssi > -65 else "#fbbf24" if rssi > -80 else "#f87171"
        rows += f'<tr><td>{tag(cls, c)}</td><td>{nm}</td><td class="mute">{mac}</td><td class="mute">{ven}</td><td><span class="bar" style="width:{pct * .5:.0f}px;background:{col}"></span> <span class="mute">{rssi}</span></td><td class="num am">{sig:,}</td><td class="pk">{ls}</td></tr>'
    kpis = ''.join(f'<div class="kpi" style="--c:{c}"><div class="n">{n}</div><div class="l">{l}</div><div class="s">{s}</div></div>' for n, l, s, c in [
        ("53", "Active now", "usual 181 · −70 %", "#5b8cff"), ("92,692", "All known devices", "across 3 radios", "#34d399"),
        ("162", "New today", "incl. MAC changes", "#fbbf24"), ("0", "Alerts", "last 24 h: none", "#f472b6")])
    lora = """<div class="it" style="display:block"><div class="row"><span class="tag t-mt">MT</span><span>Nordlys Base</span><span class="dim">LongFast</span><span class="dim" style="margin-left:auto">now</span></div><div style="margin-top:3px">Loud and clear, 3 hops</div></div>
<div class="it" style="display:block"><div class="row"><span class="tag t-mt">MT</span><span>Fjellrev</span><span class="dim">LongFast</span><span class="dim" style="margin-left:auto">2 min</span></div><div style="margin-top:3px">Morning! Anyone on the north side hearing me?</div></div>
<div class="it" style="display:block"><div class="row"><span class="tag t-mc">MC</span><span>Hiker-07</span><span class="dim">Public</span><span class="dim" style="margin-left:auto">14 min</span></div><div style="margin-top:3px">Repeater on the ridge is up again</div></div>"""
    watch = """<div class="it"><div class="grow"><b>veh</b><div class="dim">Wi-Fi · veh204</div></div><span class="gr">here now</span></div>
<div class="it"><div class="grow"><b>MyCar</b><div class="dim">BT · MyCar</div></div><span class="mute">2 h</span></div>
<div class="it"><div class="grow"><b>Pixel*</b><div class="dim">wildcard</div></div><span class="dim">not seen</span></div>"""
    activity = [r.randint(20, 90) for _ in range(48)]
    usual = [60 + 50 * math.sin(i / 48 * 6.28 - 1.2) + 20 for i in range(48)]
    mid = f"""<div style="display:grid;grid-template-rows:auto 1fr;gap:14px;min-height:0">
<div class="card" style="display:grid;grid-template-columns:330px 1fr;gap:18px;padding-bottom:10px">
<div><div class="h">The day around you · today vs usual</div>{polar_clock(318)}</div>
<div style="display:flex;flex-direction:column;gap:12px"><div style="display:grid;grid-template-columns:repeat(4,1fr);gap:12px">{kpis}</div>
<div class="row" style="margin-top:2px"><b style="font-size:17px">01:00–02:00</b><span class="mute">(now)</span><span class="seg" style="margin-left:auto"><span>1 h</span><span class="on">24 h</span><span>7 d</span></span></div>
<div style="background:var(--panel2);border-radius:6px;padding:10px 12px"><div class="h" style="margin-bottom:4px">Devices seen · 24 h<span class="r"><span class="cy">━</span> today &nbsp;<span style="color:#e2e8f0">┅</span> usual</span></div>
<div style="position:relative;height:100px">{spark([u for u in usual], 600, 100, "#64748b", fill=False, sw=1.2).replace("<svg","<svg style='position:absolute;inset:0'")}{spark(activity, 600, 100, "#22d3ee").replace("<svg","<svg style='position:absolute;inset:0'")}</div></div>
<div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
<div><div class="h" style="margin-bottom:4px">Most seen this hour</div>
<div class="list"><div class="it" style="padding:4px 0"><i class="dot" style="background:#5b8cff;box-shadow:none"></i>Guest Phone<span class="dim" style="margin-left:auto">here</span></div><div class="it" style="padding:4px 0"><i class="dot" style="background:#34d399;box-shadow:none"></i>Kitchen Speaker<span class="dim" style="margin-left:auto">here</span></div><div class="it" style="padding:4px 0"><i class="dot" style="background:#f472b6;box-shadow:none"></i>Wireless Headset<span class="dim" style="margin-left:auto">here</span></div></div></div>
<div><div class="h am" style="margin-bottom:4px">★ Priority · this hour</div><div class="dim" style="padding:6px 0">no alerts this hour</div></div></div>
</div></div>
<div class="card" style="padding-bottom:4px"><div class="h">All devices · 44,666<span class="r">Hide classified ☐ &nbsp; Hide grouped ☐ &nbsp; Hide unknowns ☐ &nbsp; Seen within 24 h &nbsp;|&nbsp; RSSI ≥ −100 dBm</span></div>
<table><tr><th>Class</th><th>Identifier</th><th>Address</th><th>Vendor</th><th>RSSI</th><th class="num">Sightings</th><th>Last seen ▾</th></tr>{rows}</table></div></div>"""
    col3 = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0">
<div class="card"><div class="h">Sites</div><div class="row"><i class="dot"></i><b>Cabin</b><span class="gr" style="margin-left:auto">online</span></div><div class="dim" style="margin:2px 0 8px 13px">23 today · 0 alerts · <span class="cy">open</span></div>
<div class="row"><i class="dot a"></i><b>Harbour</b><span class="am" style="margin-left:auto">last seen 6 min ago</span></div></div>
<div class="card"><div class="h">Names to watch for<span class="r">+ new</span></div><div class="list">{watch}</div></div>
<div class="card" style="flex:1"><div class="h">LoRa · public channels</div><div class="list">{lora}</div></div></div>"""
    return shell("dashboard", "Dashboard", "Cabin · demo data", col1 + mid + col3, grid="300px 1fr 350px")


def page_device():
    r = rng(21)
    rssi = [-62 + 8 * math.sin(i / 6) + r.randint(-6, 6) for i in range(120)]
    heat = ""
    for d in range(7):
        for h in range(24):
            v = max(0, (math.sin((h - 7) / 24 * 6.28) + 1) / 2 * (1 if d < 5 else .6) + r.random() * .25 - .1)
            op = min(1, v)
            heat += f'<rect x="{h * 22}" y="{d * 22}" width="19" height="19" rx="3" fill="#22d3ee" opacity="{op:.2f}"/>'
    days = "".join(f'<text x="-8" y="{i * 22 + 14}" fill="#6a7e93" font-size="10" text-anchor="end">{d}</text>' for i, d in enumerate(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]))
    log = ""
    for i, (t, rs, ear, ch) in enumerate([("01:05:12", -58, "Cabin hub", "37"), ("01:05:07", -61, "Cabin hub", "38"), ("01:04:59", -57, "Garage ear", "37"), ("01:04:44", -66, "Cabin hub", "39"), ("01:04:31", -72, "Garage ear", "37"), ("01:04:20", -59, "Cabin hub", "38")]):
        log += f'<tr><td class="mute">{t}</td><td>ADV_IND</td><td>{ear}</td><td class="num">{ch}</td><td class="num">{rs} dBm</td><td class="dim">02 01 1A 0B FF 4C 00 10 05 …</td></tr>'
    left = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0">
<div class="card"><div class="row" style="gap:16px"><div style="width:62px;height:62px;border-radius:12px;background:#0a1330;border:1px solid #27408f;display:flex;align-items:center;justify-content:center;font-size:30px">☎</div>
<div class="grow"><div style="font-size:22px;font-weight:700;color:#e6f1f8">Pixel 8 <span class="mute" style="font-size:14px;font-weight:400">· Guest Phone</span></div>
<div class="row" style="margin-top:6px">{tag("t-ph", "Phone")}{tag("t-unk", "BLE 5.2")}<span class="tag" style="color:#34d399;border-color:#14532d">classified 94 %</span><span class="mute">first seen 14 Nov · last seen <b class="pk">now</b></span></div></div>
<div class="row"><span class="btn">★ Watch</span><span class="btn">Rename</span><span class="btn">Group…</span><span class="btn d">Forget</span></div></div></div>
<div style="display:grid;grid-template-columns:repeat(4,1fr);gap:14px">
{''.join(f'<div class="card"><div class="h">{l}</div><div style="font-size:26px;font-weight:700;color:{c}">{v}</div><div class="dim">{s}</div></div>' for l, v, s, c in [("RSSI now", "−58 dBm", "~1.8 m (log-distance)", "#34d399"), ("Sightings", "2,216", "412 today", "#fbbf24"), ("Rotation", "RPA · 15 min", "3 addresses merged by IRK", "#a78bfa"), ("Seen by", "2 ears", "Cabin hub · Garage ear", "#22d3ee")])}</div>
<div class="card" style="flex:1;display:flex;flex-direction:column"><div class="h">Signal strength · last 60 min<span class="r"><span class="seg"><span>5 m</span><span class="on">1 h</span><span>24 h</span></span></span></div>
<svg width="100%" height="190" viewBox="0 0 1020 190">
{''.join(f'<line x1="0" x2="1020" y1="{y}" y2="{y}" stroke="#14202d"/><text x="0" y="{y - 3}" fill="#41546a" font-size="10">{v} dBm</text>' for y, v in ((20, -40), (70, -60), (120, -80), (170, -100)))}
<g transform="translate(34,0)">{spark([v for v in rssi], 986, 180, "#22d3ee", mn=-100, mx=-40)}</g></svg>
<div class="h" style="margin-top:10px">Recent sightings</div>
<table><tr><th>Time</th><th>PDU</th><th>Receiver</th><th class="num">Ch</th><th class="num">RSSI</th><th>Payload</th></tr>{log}</table></div></div>"""
    right = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0">
<div class="card"><div class="h">Advertisement decode</div><div class="kv">
<div>Address</div><div>6E:3A:41:••:••:B1 <span class="tag t-unk">random resolvable</span></div>
<div>Company</div><div>Google LLC <span class="dim">(0x00E0)</span></div>
<div>Services</div><div>0xFE2C Fast Pair · 0x180F Battery</div>
<div>Fast Pair</div><div>Model <b>Pixel Buds Pro</b> · id 0xCD8256</div>
<div>TX power</div><div>−12 dBm</div>
<div>Appearance</div><div>0x0040 Generic Phone</div>
<div>Local name</div><div class="dim">not advertised</div></div></div>
<div class="card"><div class="h">Raw manufacturer data</div><div style="background:#070c14;border:1px solid var(--line);border-radius:6px;padding:10px;color:#7dd3fc;line-height:1.7;word-break:break-all">E0 00 02 15 AB 12 4F 9E 7C 03 55 A0 1B C4 D2 8E 19 07 36 F2 00 01 00 02 C5</div></div>
<div class="card"><div class="h">Pattern · typical presence (7 d)</div><svg width="560" height="170" viewBox="-36 0 560 170">{days}{heat}</svg>
<div class="row dim" style="margin:4px 0 0 0"><span>00</span><span style="margin-left:128px">06</span><span style="margin-left:132px">12</span><span style="margin-left:132px">18</span></div></div>
<div class="card" style="flex:1"><div class="h">Notes &amp; links</div><div class="dim">Linked to name <b>Pixel*</b> (watch rule). Appears with <span class="cy">Smart Watch</span> 91 % of sessions.</div></div></div>"""
    return shell("devices", "Device", "Devices › Pixel 8", left + right, grid="1fr 590px")


def page_radar():
    blips = [(20, .35, "#5b8cff", "Guest Phone", True), (70, .62, "#34d399", "Kitchen Speaker", False), (110, .28, "#f472b6", "Wireless Headset", False),
             (160, .74, "#fbbf24", "Smart Watch", False), (205, .5, "#5b8cff", "Pixel 8", False), (250, .86, "#94a3b8", "Unknown", False),
             (300, .4, "#a78bfa", "Tablet", False), (330, .68, "#fbbf24", "Doorbell Camera", False), (45, .9, "#94a3b8", "", False), (130, .8, "#94a3b8", "", False), (185, .2, "#5b8cff", "", False)]
    rr = ""
    for i, (nm, cls, d, a, rs, ago, col) in enumerate([("Guest Phone", "t-ph", "1.8 m", "NNE 20°", -58, "now", "#34d399"), ("Wireless Headset", "t-prt", "1.1 m", "SE 110°", -52, "now", "#34d399"),
            ("Pixel 8", "t-ph", "5.2 m", "SSW 205°", -66, "now", "#34d399"), ("Tablet", "t-pc", "7.9 m", "WNW 300°", -69, "3 s", "#fbbf24"), ("Kitchen Speaker", "t-spk", "9.4 m", "ENE 70°", -72, "now", "#fbbf24"),
            ("Smart Watch", "t-iot", "12 m", "SSE 160°", -78, "8 s", "#fbbf24"), ("Doorbell Camera", "t-iot", "14 m", "NNW 330°", -80, "1 m", "#f87171"), ("Unknown", "t-unk", "21 m", "WSW 250°", -91, "41 s", "#f87171")]):
        rr += f'<tr><td>{tag(cls, "●")}</td><td>{nm}</td><td class="num">{d}</td><td>{a}</td><td class="num" style="color:{col}">{rs}</td><td class="pk">{ago}</td></tr>'
    main = f"""<div class="card" style="display:flex;flex-direction:column;align-items:center"><div class="h" style="align-self:stretch">Proximity radar · Cabin hub<span class="r"><span class="seg"><span>25 m</span><span class="on">50 m</span><span>100 m</span></span></span></div>
{radar(880, blips=blips, sweep=48, rmax_label=("12", "25", "38", "50"))}
<div class="row dim" style="margin-top:2px"><span class="tag t-ph">● phone</span><span class="tag t-iot">● iot</span><span class="tag t-spk">● audio</span><span class="tag t-unk">● unknown</span><span>distance estimated from RSSI · ±40 %</span></div></div>"""
    side = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div class="card"><div class="h">Nearest · 8 in range</div><table><tr><th></th><th>Device</th><th class="num">Dist</th><th>Bearing</th><th class="num">RSSI</th><th>Seen</th></tr>{rr}</table></div>
<div class="card"><div class="h">Receivers</div><div class="list"><div class="it"><i class="dot"></i>Cabin hub<span class="mute">hci0 · LE</span><span class="mute" style="margin-left:auto">53 dev/min</span></div><div class="it"><i class="dot"></i>Garage ear<span class="mute">remote · Pi Zero 2</span><span class="mute" style="margin-left:auto">19 dev/min</span></div><div class="it"><i class="dot a"></i>Loft ear<span class="mute">remote · ESP32</span><span class="am" style="margin-left:auto">lagging 4 s</span></div></div></div>
<div class="card" style="flex:1"><div class="h">Approach &amp; leave · 60 min</div><div style="margin:6px 0">{bars([r for r in [3, 5, 4, 8, 12, 9, 6, 11, 14, 10, 7, 5, 9, 13, 16, 12, 8, 6, 4, 7, 9, 12, 10, 8]], 520, 120, "#22d3ee")}</div><div class="row"><span class="gr">▲ 14 arrived</span><span class="rd">▼ 9 left</span><span class="dim" style="margin-left:auto">net +5</span></div></div></div>"""
    return shell("radar", "Radar", "Proximity · live", main + side, grid="980px 1fr")


def page_drone():
    track = [(120, 470), (190, 430), (260, 380), (340, 350), (420, 300), (500, 280), (580, 230), (650, 210), (720, 160)]
    path = "M" + " L".join(f"{x},{y}" for x, y in track)
    dots = "".join(f'<circle cx="{x}" cy="{y}" r="3" fill="#ef4444" opacity="{.25 + i * .09:.2f}"/>' for i, (x, y) in enumerate(track))
    mapsvg = f"""<svg style="position:absolute;inset:0" width="100%" height="100%" viewBox="0 0 1120 910" preserveAspectRatio="xMidYMid slice">{land(1120, 910, seed=14, n=12)}<g transform="translate(60,170)">
<circle cx="430" cy="360" r="190" fill="none" stroke="#7f1d1d" stroke-dasharray="6 6"/><circle cx="430" cy="360" r="95" fill="none" stroke="#4a1313" stroke-dasharray="3 6"/>
<text x="436" y="362" fill="#6a7e93" font-size="10"></text><text x="445" y="175" fill="#7f1d1d" font-size="11">500 m</text><text x="445" y="270" fill="#7f1d1d" font-size="11">250 m</text>
<g transform="translate(250,120)"><path d="{path}" transform="translate(-100,0)" fill="none" stroke="#ef4444" stroke-width="2" stroke-dasharray="5 4"/></g>
<g transform="translate(150,120)">{dots}</g>
<path d="M870,280 L870,280" /><circle cx="430" cy="360" r="9" fill="#071019" stroke="#22d3ee" stroke-width="2.5"/><text x="446" y="378" fill="#22d3ee" font-size="12">Cabin hub</text>
<g transform="translate(870,280)"><polygon points="0,-14 12,10 0,4 -12,10" fill="#ef4444" transform="rotate(35)"/><circle r="22" fill="#ef4444" opacity=".15"/><circle r="34" fill="none" stroke="#ef4444" opacity=".4"/></g>
<text x="800" y="262" fill="#fecaca" font-size="12" font-weight="700">DJI Mini 4 Pro</text>
<g transform="translate(300,468)"><rect x="-6" y="-6" width="12" height="12" fill="#fbbf24" transform="rotate(45)"/><text x="12" y="4" fill="#fbbf24" font-size="12">Operator (reported)</text></g>
<line x1="300" y1="468" x2="870" y2="280" stroke="#fbbf24" stroke-dasharray="2 5" opacity=".6"/>

</g><text x="1108" y="898" fill="#41546a" font-size="10" text-anchor="end">Map © OpenStreetMap contributors</text></svg>"""
    alt = [30 + 3 * i + (4 if i % 3 == 0 else 0) for i in range(60)]
    main = f"""<div class="alertbar" style="grid-column:1/3"><span style="font-size:28px">✈</span><div><b>DRONE DETECTED — REMOTE ID</b><div style="color:#fca5a5;margin-top:2px">Broadcast received over Bluetooth 5 LE Long Range · 01:04:48 · 3 receivers agree</div></div>
<span style="margin-left:auto" class="btn d">Acknowledge</span><span class="btn">Mute 15 min</span><span class="btn">Open evidence</span></div>
<div class="card red" style="padding:0">{mapsvg}</div>
<div style="display:flex;flex-direction:column;gap:14px;min-height:0">
<div class="card red"><div class="h rd">UAS · ASTM F3411-22a</div><div class="kv" style="grid-template-columns:130px 1fr">
<div>UAS ID</div><div><b>1581F4ZHC25A00FTR2D6</b></div><div>Type</div><div>Helicopter / multirotor</div><div>Operator ID</div><div>FIN87abcdef12345-xyz</div>
<div>Position</div><div>69.6812 N, 18.9521 E</div><div>Altitude</div><div>86 m AGL · 112 m MSL</div><div>Speed</div><div>11.4 m/s · heading 36°</div><div>Distance</div><div class="rd"><b>570 m</b> from Cabin hub</div>
<div>Operator</div><div class="am">720 m from drone</div><div>Status</div><div class="gr">Airborne · GNSS ok</div></div></div>
<div class="card" style="flex:1"><div class="h">Altitude · last 60 s</div>{spark(alt, 500, 100, "#ef4444")}
<div class="h" style="margin-top:14px">Receivers</div><div class="list"><div class="it"><i class="dot"></i>Cabin hub<span class="mute" style="margin-left:auto">−71 dBm</span></div><div class="it"><i class="dot"></i>Garage ear<span class="mute" style="margin-left:auto">−79 dBm</span></div><div class="it"><i class="dot"></i>Loft ear<span class="mute" style="margin-left:auto">−84 dBm</span></div></div></div></div>"""
    return shell("drone", "Drone warning", "1 active · Remote ID", main, grid="1fr 520px", rows="auto 1fr", drone_alert=True, extra_chip='<span class="chip" style="color:#fecaca;border-color:#b91c1c;background:#3b0d0d">● 1 DRONE</span>')


def page_rf():
    r = rng(8)
    cols, rowsn = 150, 46
    W, H = 1100, 400
    cw, ch = W / cols, H / rowsn
    s = ""
    sig = {20: .9, 21: .85, 60: .5, 95: .7, 96: .6, 120: .8}
    for y in range(rowsn):
        for x in range(cols):
            v = r.random() * .22
            for k, a in sig.items():
                if abs(x - k) <= 1 and (y + k) % 7 < 4:
                    v = max(v, a * (0.7 + r.random() * .3))
            if 40 <= x <= 44:
                v = max(v, .5 + .3 * math.sin(y / 3))
            col = "#0b1b2c" if v < .2 else "#0e4a66" if v < .4 else "#1493b8" if v < .6 else "#fbbf24" if v < .8 else "#f87171"
            s += f'<rect x="{x * cw:.1f}" y="{y * ch:.1f}" width="{cw + .3:.1f}" height="{ch + .3:.1f}" fill="{col}" opacity="{.35 + v * .65:.2f}"/>'
    axis = "".join(f'<text x="{x * cw:.0f}" y="{H + 14}" fill="#6a7e93" font-size="10">{433.0 + x / cols * 2.4:.2f}</text>' for x in range(0, cols, 25))
    spec = spark([30 + 40 * r.random() + (60 if 18 < i < 23 or 58 < i < 62 or 94 < i < 98 else 0) + (40 if 119 < i < 122 else 0) for i in range(cols)], W, 90, "#22d3ee")
    ev = ""
    for t, dev, meta, vals, rs in [("01:05:03", "Acurite-Tower", "id 6021 · ch A", "21.4 °C · 54 %", "-6.1 dB"), ("01:04:51", "Prologue-TH", "id 12 · ch 2", "19.8 °C · 61 %", "-8.4 dB"),
            ("01:04:32", "Toyota-TPMS", "id 5E81F2A", "2.31 bar · 18 °C", "-11 dB"), ("01:04:07", "LaCrosse-TX141", "id 90", "−3.2 °C", "-7.9 dB"),
            ("01:03:55", "Oregon-v3", "id 0xEA4C", "22.0 °C · 47 %", "-9.0 dB"), ("01:03:12", "Ford-keyfob", "rolling code", "LOCK", "-14 dB"), ("01:02:40", "Fine Offset WH51", "soil moisture", "38 %", "-5.9 dB")]:
        ev += f'<tr><td class="mute">{t}</td><td class="cy">{dev}</td><td class="dim">{meta}</td><td>{vals}</td><td class="num mute">{rs}</td></tr>'
    left = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div class="card"><div class="h">SDR · RTL-SDR v4 · 433.92 MHz · 2.4 MHz span<span class="r"><span class="seg"><span class="on">433</span><span>868</span><span>915</span><span>2.4G</span></span></span></div>
<svg width="100%" height="{90 + 12 + H + 24}" viewBox="-10 0 {W + 20} {90 + 12 + H + 24}"><g>{spec}</g><g transform="translate(0,102)">{s}{axis}</g></svg></div>
<div class="card" style="flex:1"><div class="h">Decoded transmissions · rtl_433<span class="r">1,284 today</span></div><table><tr><th>Time</th><th>Model</th><th>Identity</th><th>Reading</th><th class="num">SNR</th></tr>{ev}</table></div></div>"""
    right = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div class="card"><div class="h">Band activity · 24 h</div>
{''.join(f'<div class="row" style="margin:7px 0"><span style="width:86px" class="mute">{b}</span><div class="grow track"><div style="width:{w}%;height:6px;background:{c}"></div></div><span style="width:64px;text-align:right">{n}</span></div>' for b, w, c, n in [("433 MHz ISM", 82, "#22d3ee", "1,284"), ("868 MHz SRD", 41, "#5b8cff", "402"), ("915 MHz ISM", 12, "#a78bfa", "96"), ("2.4 GHz BLE", 100, "#34d399", "92 k"), ("LoRaWAN", 9, "#fbbf24", "31")])}</div>
<div class="card"><div class="h">Sensors recognised</div><div style="display:grid;grid-template-columns:repeat(3,1fr);gap:10px">
<div class="kpi" style="--c:#22d3ee"><div class="n">17</div><div class="l">stations</div></div><div class="kpi" style="--c:#34d399"><div class="n">9</div><div class="l">weather</div></div><div class="kpi" style="--c:#fbbf24"><div class="n">4</div><div class="l">TPMS</div></div></div></div>
<div class="card" style="flex:1"><div class="h">New this week</div><div class="list"><div class="it"><span class="tag t-iot">TPMS</span>Toyota 5E81F2A<span class="dim" style="margin-left:auto">first seen 2 d ago</span></div><div class="it"><span class="tag t-pc">WX</span>Acurite-Tower 6021<span class="dim" style="margin-left:auto">5 d</span></div><div class="it"><span class="tag t-unk">?</span>Unclassified FSK burst @ 433.88<span class="dim" style="margin-left:auto">12 h</span></div></div></div></div>"""
    return shell("rf", "RF log", "SDR · sub-GHz", left + right, grid="1fr 460px")


def page_mesh():
    r = rng(3)
    nodes = [(20, .22, "#34d399", "Ridge Repeater", True), (70, .5, "#fbbf24", "Fjellrev", False), (135, .4, "#f472b6", "Hiker-07", False), (200, .75, "#fbbf24", "Island Rpt", True),
             (255, .55, "#a78bfa", "Harbour Room", False), (310, .85, "#5b8cff", "Weather-3", False), (350, .3, "#34d399", "Cabin", False)]
    health = ''.join(f'<div class="kpi" style="--c:{c}"><div class="n" style="font-size:26px">{n}</div><div class="l">{l}</div><div class="s">{s}</div></div>' for n, l, s, c in [("4.2", "packets / min", "usual 3.8 / min · OK", "#34d399"), ("7.9 %", "channel busy", "MT 2.1 % · MC 7.9 %", "#34d399"), ("64 %", "repeats", "161 of 252 · WATCH", "#fbbf24"), ("−112", "dBm noise floor", "usual −114", "#34d399"), ("14 / 23", "active nodes", "heard last hour", "#34d399")])
    msgs = [("MT", "Fjellrev", "LongFast", "Morning! Anyone on the north side hearing me?", "−90 dBm · 6.0 dB · 0 hops", "09:20"), ("MC", "Hiker-07", "Public", "Repeater on the ridge is up again", "−96 dBm · 4.0 dB · 2 hops", "09:17"),
            ("MT", "Nordlys Base", "LongFast", "Loud and clear, 3 hops", "−93 dBm · 5.0 dB · 1 hop", "09:21"), ("MC", "Kystvakt", "norway", "Test from the harbour", "−99 dBm · 3.0 dB · 1 hop", "09:12"), ("MT", "Solar Node 2", "LongFast", "Battery 87 %, all good", "−102 dBm · 2.0 dB · 1 hop", "09:07")]
    msgrow = ''.join(f'<div class="it" style="display:block"><div class="row"><span class="tag t-{"mt" if p == "MT" else "mc"}">{p}</span><b>{n}</b><span class="dim">#{c}</span><span class="dim" style="margin-left:auto">{m}</span><span class="mute">{t}</span></div><div style="margin-top:3px;font-size:14px">{txt}</div></div>' for p, n, c, txt, m, t in msgs)
    tbl = ''.join(f'<tr><td><span class="tag t-{"mt" if p == "MT" else "mc"}">{p}</span> {n}</td><td class="num">{d}</td><td class="num">{h}</td><td class="num mute">{s}</td><td class="pk">{a}</td></tr>' for p, n, k, d, h, s, a in [
        ("MT", "Ridge Repeater", "repeater", "300 m", "direct", "−70", "2 min"), ("MT", "Hiker-07", "companion", "350 m", "direct", "−70", "2 d"), ("MC", "Fjellrev", "companion", "1.6 km", "2 hops", "−72", "9 min"),
        ("MC", "Cabin", "companion", "2.1 km", "1 hop", "−72", "15 h"), ("MT", "Island Rpt", "router", "6.5 km", "2 hops", "−79", "1 d"), ("MC", "Harbour Room", "room", "7.6 km", "1 hop", "−78", "5 min"), ("MT", "Weather-3", "sensor", "21 km", "direct", "−93", "39 min")])
    mp = f"""<svg style="position:absolute;inset:0" width="100%" height="100%" viewBox="0 0 1040 390" preserveAspectRatio="xMidYMid slice">{land(1040, 390, seed=7, n=9)}<g transform="translate(150,15)">
<g stroke="#f472b6" stroke-dasharray="3 4" opacity=".7" fill="none"><path d="M210,120 L350,170 L450,210 L560,150"/><path d="M350,170 L300,260 L420,300"/></g>
{''.join(f'<circle cx="{x}" cy="{y}" r="6" fill="{c}"/><text x="{x + 10}" y="{y + 4}" fill="#cbd7e3" font-size="11">{n}</text>' for x, y, c, n in [(210, 120, "#f472b6", "Ringvassøy Rpt"), (350, 170, "#34d399", "Tromsdalstind"), (450, 210, "#5b8cff", "Fjellrev"), (560, 150, "#fbbf24", "Solar Node 2"), (300, 260, "#a78bfa", "Kvaløya Ridge"), (420, 300, "#34d399", "Boat 12")])}
<circle cx="380" cy="225" r="9" fill="#071019" stroke="#22d3ee" stroke-width="2.5"/><text x="394" y="229" fill="#22d3ee" font-size="12">You</text></g></svg>"""
    c1 = f"""<div style="display:grid;grid-template-rows:auto auto 1fr;gap:14px;min-height:0"><div style="display:grid;grid-template-columns:repeat(5,1fr);gap:14px">{health}</div>
<div style="display:grid;grid-template-columns:560px 1fr;gap:14px"><div class="card" style="display:flex;flex-direction:column;align-items:center"><div class="h" style="align-self:stretch">Node radar · 09:22<span class="r">12 nodes</span></div>{radar(430, seed=9, blips=nodes, unit="km", rmax_label=("5", "10", "20", "40"), sweep=150)}</div>
<div class="card"><div class="h">Nodes heard<span class="r">auto range</span></div><table><tr><th>Node</th><th class="num">Dist</th><th class="num">Hops</th><th class="num">dBm</th><th>Heard</th></tr>{tbl}</table></div></div>
<div class="card" style="padding:0">{mp}</div></div>"""
    c2 = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div class="card" style="flex:1"><div class="h">Messages · public channels<span class="r">Reply as BlueWatch Demo</span></div><div class="list">{msgrow}</div></div>
<div class="card"><div class="h">Reception · Meshtastic · 12 h<span class="r">−109 now · −89 strongest</span></div>{spark([-100 + r.randint(-18, 8) for _ in range(60)], 560, 70, "#a78bfa")}</div>
<div class="card"><div class="h">Reception · MeshCore · 12 h<span class="r">−99 now · −80 strongest</span></div>{spark([-95 + r.randint(-15, 10) for _ in range(60)], 560, 70, "#f472b6")}</div></div>"""
    return shell("mesh", "Mesh", "Meshtastic + MeshCore · read-only", c1 + c2, grid="1fr 600px")


def page_crowd():
    r = rng(31)
    day = [max(5, 80 * math.exp(-((i - 36) / 14) ** 2) + 120 * math.exp(-((i - 70) / 10) ** 2) + r.randint(0, 12)) for i in range(96)]
    usual = [max(5, 70 * math.exp(-((i - 34) / 16) ** 2) + 110 * math.exp(-((i - 68) / 12) ** 2)) for i in range(96)]
    zones = [("Main hall", 64, 80, "#f472b6"), ("Entrance", 41, 60, "#fbbf24"), ("Bar", 38, 50, "#fbbf24"), ("Terrace", 17, 60, "#34d399"), ("Cloakroom", 9, 30, "#34d399")]
    zr = ''.join(f'<div style="margin:12px 0"><div class="row"><b>{n}</b><span class="mute" style="margin-left:auto">{v} / ~{c} cap.</span></div><div class="track" style="height:10px;margin-top:5px"><div style="width:{v / c * 100:.0f}%;height:10px;background:{col}"></div></div></div>' for n, v, c, col in zones)
    cells = ""
    for y in range(14):
        for x in range(26):
            d = math.exp(-(((x - 8) / 5) ** 2 + ((y - 6) / 4) ** 2)) + .8 * math.exp(-(((x - 19) / 3.5) ** 2 + ((y - 8) / 3) ** 2)) + r.random() * .1
            col = "#0e3a52" if d < .25 else "#1493b8" if d < .5 else "#fbbf24" if d < .8 else "#ef4444"
            cells += f'<rect x="{x * 36}" y="{y * 32}" width="34" height="30" rx="3" fill="{col}" opacity="{.2 + min(d, 1) * .8:.2f}"/>'
    main = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div style="display:grid;grid-template-columns:repeat(4,1fr);gap:14px">
{''.join(f'<div class="card"><div class="kpi" style="--c:{c}"><div class="n">{n}</div><div class="l">{l}</div><div class="s">{s}</div></div></div>' for n, l, s, c in [("169", "estimated people", "from 214 phones · 0.79 ratio", "#5b8cff"), ("+18 %", "vs usual for 21:00", "usual 143", "#fbbf24"), ("214", "phones seen", "last 10 min", "#22d3ee"), ("31", "arriving / min", "peak 44 at 20:42", "#34d399")])}</div>
<div class="card" style="flex:1"><div class="h">Crowd estimate · today vs usual<span class="r"><span class="seg"><span>6 h</span><span class="on">24 h</span><span>7 d</span></span></span></div>
<svg width="100%" height="600" viewBox="0 0 1050 600"><g>{spark(usual, 1050, 570, "#64748b", fill=False, mn=0, mx=200, sw=1.2)}{spark(day, 1050, 570, "#22d3ee", mn=0, mx=200)}</g>
{''.join(f'<text x="{x * 43.75}" y="592" fill="#6a7e93" font-size="10">{x:02d}:00</text>' for x in range(0, 24, 3))}</svg></div></div>"""
    right = f"""<div style="display:flex;flex-direction:column;gap:14px;min-height:0"><div class="card"><div class="h">Density · floor plan (ears)</div><svg width="520" height="260" viewBox="0 0 936 448" preserveAspectRatio="none">{cells}</svg></div>
<div class="card" style="flex:1"><div class="h">Zones</div>{zr}</div></div>"""
    return shell("crowd", "Crowd", "Estimated from phones · randomised MACs counted once", main + right, grid="1fr 560px")


def page_ears():
    ears = [("Cabin hub", "local · hci0", "Linux x86_64", "online", "gr", "0 ms", "92 %", 53, "TPM-rooted"), ("Garage ear", "remote · Pi Zero 2 W", "bluewatch-ear 3.0.0", "online", "gr", "38 ms", "81 %", 19, "kernel-reported"),
            ("Loft ear", "remote · ESP32-S3", "third-party fw", "lagging", "am", "4.1 s", "64 %", 8, "self-reported"), ("Harbour ear", "remote · Pi 4", "bluewatch-ear 3.0.0", "offline", "rd", "—", "—", 0, "self-reported")]
    cards = ""
    r = rng(4)
    for n, kind, ver, st, c, lat, bat, rate, att in ears:
        dotc = {"gr": "", "am": " a", "rd": " r"}[c]
        sp = spark([rate + r.randint(-6, 6) for _ in range(40)], 380, 50, {"gr": "#22d3ee", "am": "#fbbf24", "rd": "#475569"}[c]) if st != "offline" else '<div class="dim" style="height:50px;padding-top:16px">no data since 06:40</div>'
        cards += f"""<div class="card"><div class="row"><i class="dot{dotc}"></i><b style="font-size:16px">{n}</b><span class="mute">{kind}</span><span class="{c}" style="margin-left:auto">{st}</span></div>
<div class="kv" style="margin:12px 0;grid-template-columns:110px 1fr"><div>Software</div><div>{ver}</div><div>Latency</div><div>{lat}</div><div>Battery</div><div>{bat}</div><div>Attestation</div><div>{att}</div><div>Chain</div><div class="gr">signed · anchored 3 min ago</div></div>
<div class="h" style="margin-bottom:2px">Devices / min</div>{sp}</div>"""
    tbl = ''.join(f'<tr><td>{a}</td><td class="mute">{b}</td><td class="num">{c}</td><td class="num">{d}</td></tr>' for a, b, c, d in [("A4:77:33:••:••:1C", "Samsung TV", "Cabin hub", "−58"), ("A4:77:33:••:••:1C", "Samsung TV", "Garage ear", "−81"), ("6E:3A:41:••:••:B1", "Pixel 8", "Cabin hub", "−58"), ("6E:3A:41:••:••:B1", "Pixel 8", "Garage ear", "−72"), ("B8:27:EB:••:••:19", "Doorbell Camera", "Loft ear", "−88")])
    return shell("ears", "Ears", "Remote sensors · pairing & health",
                 f'<div style="display:grid;grid-template-columns:repeat(2,1fr);gap:14px;grid-auto-rows:min-content;min-height:0">{cards}</div><div style="display:flex;flex-direction:column;gap:14px"><div class="card"><div class="h">Same device, many ears<span class="r">triangulation input</span></div><table><tr><th>Address</th><th>Name</th><th>Ear</th><th class="num">RSSI</th></tr>{tbl}</table></div><div class="card" style="flex:1"><div class="h">Pair a new ear</div><div style="text-align:center;padding:14px 0"><div style="display:inline-block;width:130px;height:130px;background:repeating-conic-gradient(#e6f1f8 0 25%,#0b111b 0 50%) 0 0/16px 16px;border:6px solid #e6f1f8;border-radius:6px"></div><div class="dim" style="margin-top:10px">Scan from the ear’s first-run screen<br>or enter code <b class="cy">7QK4-X9LM</b> · expires in 9:41</div></div></div></div>', grid="1fr 520px")


def page_settings():
    sect = lambda t, inner: f'<div class="card"><div class="h">{t}</div><div class="list">{inner}</div></div>'
    row = lambda a, b, tog=None: f'<div class="it"><div class="grow"><b>{a}</b><div class="dim">{b}</div></div>{tog or ""}</div>'
    on, off = '<span class="toggle"></span>', '<span class="toggle off"></span>'
    radios = sect("Radios", row("hci0 · Intel AX211", "BLE passive scan · LE Coded PHY on", on) + row("hci1 · CSR8510 dongle", "Active scan (GATT names, Fast Pair lookup)", on) + row("RTL-SDR v4", "433.92 MHz · rtl_433 decoders: 214 enabled", on) + row("Wi-Fi · wlan1 (monitor)", "Probe-request sniffing", off) + row("Meshtastic · /dev/ttyACM0", "LongFast · read-only", on))
    notif = sect("Notifications", row("ntfy.sh topic", "bluewatch-cabin · priority high for drones", on) + row("Watch-name matches", "veh, MyCar, Pixel*", on) + row("New device near radar < 5 m", "ignore classified, ignore known groups", off) + row("Quiet hours", "23:00 – 06:30 · drones always notify", on))
    auth = sect("Access &amp; security", row("Role", "<span class='tag t-pc'>admin</span> demo-admin · 2 other users", None) + row("Two-factor (TOTP)", "enrolled 3 Nov · 8 recovery codes left", on) + row("Passkeys / WebAuthn", "YubiKey 5C, MacBook Touch ID", on) + row("TLS", "self-signed · fingerprint 4F:AA:09:…:C1 · expires in 311 d", None) + row("Misuse controls", "active scanning requires admin · logged", on))
    data = sect("Data &amp; privacy", row("Retention", "sightings 30 d · aggregates 2 y · MACs hashed after 7 d", None) + row("Randomised-MAC grouping", "merge RPAs by IRK and timing fingerprint", on) + row("Prometheus metrics", "/metrics · token required · Grafana dashboards bundled", on) + row("Import from BlueWatch 2.1", "<span class='cy'>Choose database file…</span> · dry-run first", None))
    nav = f'<div class="card" style="padding:12px"><div class="nav">{"".join(f"<a class=\"{c}\">{t}</a>" for c, t in [("on", "Radios"), ("", "Sites"), ("", "Notifications"), ("", "Classification"), ("", "Names &amp; groups"), ("", "Access &amp; security"), ("", "Data &amp; privacy"), ("", "Appearance"), ("", "About"), ])}</div></div>'
    return shell("settings", "Settings", "Radios · notifications · access",
                 nav + f'<div style="display:grid;grid-template-columns:1fr 1fr;gap:14px;align-content:start">{radios}{notif}{auth}{data}</div>', grid="260px 1fr")


PAGES = {
    "01-dashboard": page_dashboard,
    "02-device-detail": page_device,
    "03-radar": page_radar,
    "04-drone-warning": page_drone,
    "05-rf-log": page_rf,
    "06-mesh": page_mesh,
    "07-crowd": page_crowd,
    "08-ears": page_ears,
    "09-settings": page_settings,
}

LIGHT_MAP = {
    "#0f1a28": "#e7edf4", "#071019": "#ffffff", "#1a2736": "#cdd8e3", "#1c2c3d": "#c3d0dd", "#122030": "#dfe7ef",
    "#07101a": "#d9e8f5", "#0e1a27": "#f4f6f1", "#16283a": "#b8c6d4", "#0b1622": "#cfdceb", "#14202d": "#e3eaf2",
    "#e2e8f0": "#334155", "#cbd7e3": "#1e293b", "#e6f1f8": "#0f172a", "#7dd3fc": "#0369a1", "#070c14": "#f1f5f9",
    "#22d3ee": "#0891b2", "#34d399": "#059669", "#fbbf24": "#d97706", "#f472b6": "#db2777", "#5b8cff": "#2563eb",
    "#a78bfa": "#7c3aed", "#ef4444": "#dc2626", "#f87171": "#dc2626", "#fecaca": "#7f1d1d", "#fca5a5": "#b91c1c",
    "#0b1b2c": "#e8f0f7", "#0e4a66": "#9fd3e6", "#1493b8": "#38a9c9", "#2b7a95": "#3b9cb8", "#64748b": "#94a3b8",
    "#0a1330": "#eff6ff", "#27408f": "#93b4fd", "#101a27": "#e5ecf3", "#0e3a52": "#cde6f1", "#7f1d1d": "#f87171",
    "#4a1313": "#fca5a5", "#0c121c": "#ffffff", "#223144": "#cbd6e2", "#475569": "#b4c0cf", "#f8fafc": "#0f172a",
}


def to_light(html):
    import re
    html = html.replace('href="style.css">', 'href="style.css"><link rel="stylesheet" href="light.css">')
    return re.sub(r"#[0-9a-fA-F]{6}\b", lambda m: LIGHT_MAP.get(m.group(0).lower(), m.group(0)), html)


if __name__ == "__main__":
    only = sys.argv[1:]
    for name, fn in PAGES.items():
        if only and not any(o in name for o in only):
            continue
        for theme in ("dark", "light"):
            suffix = "" if theme == "dark" else "-light"
            html = fn()
            if theme == "light":
                html = to_light(html)
            html_path = os.path.join(HERE, f"{name}{suffix}.html")
            with open(html_path, "w") as f:
                f.write(html)
            png = os.path.join(OUT, f"{name}{suffix}.png")
            subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
                            "--window-size=1920,1080", f"--screenshot={png}", f"file://{html_path}"],
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            print("wrote", png)
