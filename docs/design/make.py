# The README's artwork: real captures (docs/screenshots) in the app's own look. Needs Chrome, ffmpeg and Pillow.
# ONLY=name,name before it makes just those pictures.
# python docs/design/make.py <work folder> [recordings folder with h1.mp4 h2.mp4 views.mp4 for the two GIFs]
import os, subprocess, sys
from PIL import Image, ImageDraw
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..")).replace("\\", "/")
TMP = os.path.abspath(sys.argv[1]).replace("\\", "/"); REC = sys.argv[2].replace("\\", "/") if len(sys.argv) > 2 else None
CHROME = os.environ.get("CHROME", "C:/Program Files/Google/Chrome/Application/chrome.exe")
url = lambda p: "file:///" + (ROOT + "/" + p).replace(" ", "%20")
CSS = """@font-face{font-family:Inter;src:url(%s);font-weight:100 900}
*{box-sizing:border-box;margin:0}body{font-family:Inter;color:#f4f4f5;-webkit-font-smoothing:antialiased;letter-spacing:-.01em}
.stage{position:relative;width:1000px;border-radius:26px;padding:28px;overflow:hidden;background:radial-gradient(70%% 90%% at 18%% 0,rgba(107,214,160,.13),transparent 70%%),radial-gradient(60%% 80%% at 90%% 0,rgba(255,255,255,.07),transparent 70%%),linear-gradient(180deg,#17171a,#0a0a0c);box-shadow:inset 0 1px 0 rgba(255,255,255,.14),inset 0 0 0 1px rgba(255,255,255,.06)}
.g{display:grid;gap:22px 20px}.scr{border-radius:13px;overflow:hidden;background:#000;box-shadow:0 0 0 1px rgba(255,255,255,.13),0 0 0 6px #101012,0 0 0 7px rgba(255,255,255,.09),0 18px 34px -8px rgba(0,0,0,.85)}
.scr img{display:block;width:100%%}figcaption{margin:17px 0 0;font-size:15px;font-weight:650;text-align:center}figcaption small{display:block;margin-top:3px;font-size:12.5px;font-weight:450;color:#a1a1aa}
.stats{display:grid;grid-template-columns:repeat(4,1fr);gap:14px}.st{padding:20px 18px 18px;border-radius:18px;background:radial-gradient(90%% 80%% at 0 0,rgba(107,214,160,.14),transparent 70%%),linear-gradient(180deg,#1f1f23,#121214);box-shadow:inset 0 1px 0 rgba(255,255,255,.13),0 10px 20px -10px #000}
.st b{display:block;font-size:38px;line-height:1;font-weight:750;letter-spacing:-.035em;color:#6bd6a0;text-shadow:0 0 26px rgba(107,214,160,.45)}.st i{display:block;font-style:normal;font-size:15.5px;font-weight:650;margin:10px 0 5px}.st p{font-size:12.5px;line-height:1.4;color:#a1a1aa}
.btn{display:flex;align-items:center;gap:15px;width:400px;padding:15px 20px;border-radius:19px}.btn svg{width:28px;height:28px;flex:none}.btn b{display:block;font-size:18.5px;font-weight:720}.btn span{display:block;font-size:13px;margin-top:2px}
.pri{background:linear-gradient(180deg,#fff,#d9d9de);color:#0b0b0d;box-shadow:inset 0 1px 0 #fff,inset 0 0 0 1px rgba(0,0,0,.12)}.pri span{color:#4b4b52}.sec{background:linear-gradient(180deg,#2b2b30,#17171a);box-shadow:inset 0 1px 0 rgba(255,255,255,.2),inset 0 0 0 1px rgba(255,255,255,.09)}.sec span{color:#a1a1aa}
""" % url("tuner-app/assets/InterVariable.woff2")

ONLY = [x for x in os.environ.get("ONLY", "").split(",") if x]
def shot(name, html, w, h, out=None): # rendered at 2x with a clear background, trimmed to its content
    if ONLY and name not in ONLY: return
    f = f"{TMP}/{name}.html"; o = f"{TMP}/{name}.png"
    open(f, "w", encoding="utf8").write(f"<!doctype html><meta charset=utf8><style>{CSS}</style><body>{html}")
    subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--allow-file-access-from-files", f"--user-data-dir={TMP}/chrome", "--force-device-scale-factor=2", "--hide-scrollbars", "--default-background-color=00000000", f"--window-size={w},{h}", "--virtual-time-budget=4000", f"--screenshot={o}", "file:///" + f], capture_output=True)
    m = Image.open(o).convert("RGBA"); m = m.crop(m.getbbox())
    if out: m.save(f"{ROOT}/docs/design/{out}", optimize=True)
    return m

fig = lambda f, t, d: f'<figure><div class="scr"><img src="{url("docs/screenshots/" + f)}"></div><figcaption>{t}<small>{d}</small></figcaption></figure>'
grid = lambda n, items: f'<div class="stage"><div class="g" style="grid-template-columns:repeat({n},1fr)">' + "".join(fig(*i) for i in items) + "</div></div>"

shot("app", grid(2, [("app-home.png", "Home", "Live state, gauges and charts"), ("app-performance-2.png", "Performance", "Autopilot, fan and heat"), ("app-theme.png", "System theme", "Ten colour sets for the whole Thor"), ("app-system.png", "System", "Everyday Android settings in one place")]), 1000, 900, "app-2.png")
shot("more", grid(3, [("app-display.png", "Display", "Bottom screen, stick lights"), ("app-controls.png", "Controls", "Buttons, AYN button, keyboard"), ("app-battery.png", "Battery", "Sleep, doze, screen off"), ("app-network.png", "Network", "Low-latency Wi-Fi"), ("app-storage.png", "Storage", "Speed, cleaning, compiling"), ("app-privacy.png", "Privacy", "Google services")]), 1000, 800, "app-more.png")
shot("man", grid(3, [("manager-monitor-2.png", "Monitor", "Live stats and what it is doing"), ("manager-performance.png", "Performance", "Frame rate, clocks, resolution"), ("manager-display.png", "Display", "Brightness, HDR, 20 filters"), ("manager-lights.png", "Lights", "Stick lights for this game"), ("manager-controls.png", "Controls", "Layout, turbo, gyro, crosshair"), ("manager-power.png", "Power", "Fan, power limit, cores")]), 1000, 1000, "manager-2.png")
shot("load", '<div class="stage"><div class="g" style="grid-template-columns:558px 361px;gap:22px 25px">' + fig("app-performance-2.png", "Smart loading", "On by default, under Performance") + fig("manager-loading.png", "While a game loads", "Every limit open, shown in Thor Manager") + "</div></div>", 1000, 480, "loading.png")
shot("guide", grid(3, [("manager-guide.png", "Written", "Steam guides, StrategyWiki, IGN, GameFAQs"), ("manager-guide-videos.png", "Videos", "Opened in your YouTube app"), ("manager-guide-open.png", "One tap later", "Everything else in your own browser")]), 1000, 460, "guide.png")
shot("stats", '<div class="stage" style="padding:20px"><div class="stats">' + "".join(f"<div class=st><b>{a}</b><i>{b}</i><p>{c}</p></div>" for a, b, c in [
    ("12 °C", "cooler in games", "Warframe, Auto against AYN's max clocks"), ("8x", "less drain asleep", "35 mA with the lid closed, game still open"),
    ("3-5x", "fewer hitches", "with busy background apps, over two runs"), ("2.9 GB", "free for the GPU", "Dolphin with RAM boost, 136 MB without")]) + "</div></div>", 1000, 400, "stats.png")
# 6.2.1 release page: banner, four fixes, the narrow Home page before and after
IC = lambda d: f'<svg viewBox="0 0 24 24" width="26" height="26" fill="none" stroke="#6bd6a0" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="filter:drop-shadow(0 0 9px rgba(107,214,160,.55))">{d}</svg>'
shot("r621", f'''<div class="stage" style="height:372px"><div style="position:absolute;left:36px;top:78px;width:400px"><span style="display:inline-block;padding:6px 13px;border-radius:99px;font-size:13.5px;font-weight:680;color:#6bd6a0;background:rgba(107,214,160,.12);box-shadow:inset 0 0 0 1px rgba(107,214,160,.3)">Thor Tuner 6.2.1</span>
<b style="display:block;margin-top:18px;font-size:45px;line-height:1.04;font-weight:770;letter-spacing:-.04em">Checked from<br>end to end.</b><p style="margin-top:14px;font-size:17px;line-height:1.45;color:#a1a1aa">Fixes for gyro aim, the Apps page,<br>security and the app's layout.</p></div>
<div class="scr" style="position:absolute;left:452px;top:38px;width:430px;height:242px"><img src="{url("docs/screenshots/app-home.png")}"></div><div class="scr" style="position:absolute;left:712px;top:132px;width:244px;height:212px"><img src="{url("docs/screenshots/manager-monitor-2.png")}"></div></div>''', 1000, 400, "release-6.2.1.png")
shot("f621", '<div class="stage" style="padding:20px"><div class="stats">' + "".join(f'<div class=st>{IC(d)}<i style="font-size:18px;margin-top:12px">{t}</i><p style="font-size:13px">{x}</p></div>' for d, t, x in [
    ('<path d="M3 12a9 9 0 0 1 15.5-6.2L21 8M21 3v5h-5M21 12a9 9 0 0 1-15.5 6.2L3 16M3 21v-5h5"/>', "Gyro aim", "It never started. Now it does."),
    ('<rect x="4" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8"/>', "All your apps", "The Apps page no longer goes blank after 100."),
    ('<path d="M12 3l7.5 3v5.5c0 4.6-3.1 8-7.5 9.5-4.4-1.5-7.5-4.9-7.5-9.5V6zM8.8 12l2.3 2.3 4.2-4.4"/>', "Safer", "A way for other apps to run commands as root is closed."),
    ('<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5.2M12 16.4v.1"/>', "Honest pages", "A page that can't load says so, with Try again.")]) + "</div></div>", 1000, 400, "release-6.2.1-fixes.png")
shot("n621", grid(2, [("app-narrow-before.png", "Before", "Home in a narrow window, 6.2.0"), ("app-narrow-after.png", "After", "The same window, 6.2.1")]), 1000, 640, "release-6.2.1-layout.png")
DL = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m-5-5 5 5 5-5M4 20h16"/></svg>'
shot("b1", f'<div class="btn pri">{DL}<div><b>Download the app</b><span>Stock Thor, no root. One APK.</span></div></div>', 420, 120, "btn-apk.png")
shot("b2", f'<div class="btn sec">{DL}<div><b>Magisk module</b><span>For Thors that already use Magisk.</span></div></div>', 420, 120, "btn-magisk.png")

def gif(name, screens, caps, h, dur, fps, clips, extra=""): # screens: (x, y, w, h) at 1x on a 1000 px stage; clips: (file, start, speed)
    html = f'<div class="stage" style="height:{h}px">' + "".join(f'<div class="scr" style="position:absolute;left:{x}px;top:{y}px;width:{w}px;height:{q}px"></div><figcaption style="position:absolute;left:{x}px;top:{y+q}px;width:{w}px">{t}<small>{d}</small></figcaption>' for (x, y, w, q), (t, d) in zip(screens, caps)) + extra + "</div>"
    m = shot(name, html, 1000, h + 20)
    bg = Image.new("RGBA", m.size, (13, 17, 23, 255)); bg.alpha_composite(m); m = bg; h0 = Image.new("L", m.size, 255); d = ImageDraw.Draw(h0) # opaque (GitHub's dark page behind the corners): with transparency every GIF frame is stored whole, 28 MB
    for x, y, w, q in screens: d.rounded_rectangle((2*x, 2*y, 2*(x+w)-1, 2*(y+q)-1), 26, fill=0)
    m.putalpha(h0); m = m.resize((1000, h), Image.LANCZOS); m.save(f"{TMP}/{name}_f.png")
    cmd = ["ffmpeg", "-y", "-v", "error"]; fl = f"color=black:s=1000x{h}:r={fps}:d={dur}[c0];"
    for i, ((f, ss, loop), (x, y, w, q)) in enumerate(zip(clips, screens)):
        cmd += (["-stream_loop", str(loop)] if loop else []) + ["-ss", str(ss), "-i", f"{REC}/{f}"]
        fl += f"[{i}:v]fps={fps},scale={w+w%2}:{q+q%2}:flags=lanczos,setpts=PTS-STARTPTS[v{i}];[c{i}][v{i}]overlay={x}:{y}:eof_action=repeat[c{i+1}];"
    n = len(clips); cmd += ["-i", f"{TMP}/{name}_f.png"]
    fl += f"[c{n}][{n}:v]overlay=0:0,split[a][b];[a]palettegen=max_colors=128:reserve_transparent=0:stats_mode=full[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"
    subprocess.run(cmd + ["-filter_complex", fl, "-t", str(dur), f"{ROOT}/docs/design/{name}.gif"], check=True)

if REC and os.path.exists(REC + "/a1.mp4"): # game on top, Guide and Apps below
    gif("apps", [(30, 131, 478, 269), (530, 30, 440, 370)], [("Your game", "Keeps running and keeps the controls"), ("Guide and Apps", "On the bottom screen, a tap away")], 482, 13.4, 10, [("a1.mp4", 0, 0), ("a2.mp4", 0, 0)],
        '<div style="position:absolute;left:32px;top:40px;width:470px"><b style="font-size:31px;font-weight:760;letter-spacing:-.03em">Stuck? Keep playing.</b><p style="margin-top:7px;font-size:15px;color:#a1a1aa">Guides and apps open under the game.</p></div>')
if REC and os.path.exists(REC + "/h1.mp4"):
    gif("hero", [(30, 30, 558, 314), (609, 30, 361, 314)], [("Thor Tuner", "The app, on the top screen"), ("The remote", "The bottom screen follows, always in sync")], 412, 17.5, 10, [("h1.mp4", 1, 0), ("h2.mp4", 1, 0)])
    gif("manager", [(30, 30, 460, 400), (510, 30, 460, 400)], [("Thor Manager", "Live stats and settings for the game you are in"), ("Top screen views", "Parts of the top screen, live and playable")], 498, 15.5, 10, [("tabs.mp4", 0, 0), ("viewsonly.mp4", 0, 2)])
for f in sorted(os.listdir(ROOT + "/docs/design")): print(os.path.getsize(f"{ROOT}/docs/design/{f}") // 1024, "KB", f)
