//! The Lumox new-tab page, served as a `data:` URL so it needs no files on disk.

use url::Url;

const NEW_TAB_HTML: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>New Tab</title>
<style>
  html,body{margin:0;height:100%;background:#050507;color:#e4e4e7;font-family:Inter,'Segoe UI Variable','Segoe UI',system-ui,sans-serif}
  body{overflow:hidden}
  @keyframes drift{0%,100%{transform:translate(-50%,0) scale(1)}50%{transform:translate(-46%,-18px) scale(1.12)}}
  @keyframes spin{to{transform:translate(-50%,-50%) rotate(360deg)}}
  @keyframes breathe{0%,100%{opacity:.5}50%{opacity:.95}}
  /* No CSS filters: Servo draws plain gradients and box-shadows reliably, so
     the glow is built from those and animated from script below. */
  .glow{position:fixed;left:50%;top:40px;width:900px;height:420px;border-radius:50%;
        background:radial-gradient(closest-side,#7c3aed40,#2563eb1c 55%,#05050700);animation:drift 14s ease-in-out infinite}
  main{position:relative;max-width:760px;margin:0 auto;padding:150px 24px 60px;display:flex;flex-direction:column;align-items:center;gap:40px}
  .hello{display:flex;flex-direction:column;align-items:center;gap:10px}
  h1{margin:0;font-size:44px;font-weight:600;letter-spacing:-.03em;color:#fafafa}
  .sub{font:12px 'JetBrains Mono',Consolas,ui-monospace,monospace;letter-spacing:.18em;text-transform:uppercase;color:#8b8b95}
  /* Spectrum rim: a 1.5 px border painted with a gradient that the script turns. */
  .rim{position:relative;width:100%;height:60px;border-radius:999px;border:1.5px solid transparent;box-sizing:border-box;
       background:linear-gradient(#0b0b0f,#0b0b0f) padding-box,linear-gradient(90deg,#8b5cf6,#22d3ee,#ec4899) border-box;
       transition:box-shadow .3s}
  .wrap{position:relative;width:100%}
  .ph{position:absolute;left:54px;top:50%;transform:translateY(-50%);color:#71717a;font:16px Inter,'Segoe UI',sans-serif;
      pointer-events:none;user-select:none;-webkit-user-select:none;transition:opacity .2s}
  .rim.focus .ph,.rim.filled .ph{opacity:0}
  form{margin:0;height:100%}
  .in{position:relative;display:flex;align-items:center;gap:14px;height:100%;padding:0 10px 0 22px;border-radius:999px;box-sizing:border-box}
  .in svg{flex:none}
  input{flex:1;background:transparent;border:0;outline:none;color:#fafafa;caret-color:#c4b5fd;font:16px Inter,'Segoe UI',sans-serif}
  button{width:40px;height:40px;border-radius:999px;border:0;background:#fafafa;color:#000;cursor:pointer;box-shadow:0 0 22px #ffffff55;display:grid;place-items:center}
  .tiles{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:14px;width:100%}
  .tile{display:flex;flex-direction:column;align-items:center;gap:10px;padding:16px 6px;border-radius:18px;background:#0b0b0f;
        border:1px solid #ffffff12;text-decoration:none;transition:transform .45s cubic-bezier(.2,.9,.25,1.2),border-color .3s,box-shadow .3s}
  .tile:hover{transform:translateY(-3px);border-color:#8b5cf6;box-shadow:0 0 0 1px #8b5cf655,0 0 28px #8b5cf640,0 0 60px #22d3ee22}
  .ic{width:42px;height:42px;border-radius:14px;display:grid;place-items:center;font-weight:600;font-size:15px;color:#000}
  .nm{font-size:12px;color:#c4c4cc}
</style></head>
<body><div class="glow"></div>
<main>
  <div class="hello"><h1 id="hi">Hello</h1><div class="sub">Rendered by Servo · built in Rust</div></div>
  <div class="wrap">
    <div class="rim" id="rim"><form action="https://duckduckgo.com/" method="get"><div class="in">
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#a1a1aa" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
      <input name="q" id="q" autocomplete="off" aria-label="Search the web"><span class="ph">Search the web</span>
      <button aria-label="Search"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M6 11l6-6 6 6"/></svg></button>
    </div></form></div>
  </div>
  <div class="tiles">
    <a class="tile" href="https://github.com"><span class="ic" style="background:#a78bfa;box-shadow:0 0 20px #a78bfa55">G</span><span class="nm">GitHub</span></a>
    <a class="tile" href="https://docs.rs"><span class="ic" style="background:#f59e0b;box-shadow:0 0 20px #f59e0b55">D</span><span class="nm">docs.rs</span></a>
    <a class="tile" href="https://crates.io"><span class="ic" style="background:#34d399;box-shadow:0 0 20px #34d39955">C</span><span class="nm">crates.io</span></a>
    <a class="tile" href="https://servo.org"><span class="ic" style="background:#22d3ee;box-shadow:0 0 20px #22d3ee55">S</span><span class="nm">Servo</span></a>
    <a class="tile" href="https://blog.rust-lang.org"><span class="ic" style="background:#fb7185;box-shadow:0 0 20px #fb718555">R</span><span class="nm">Rust Blog</span></a>
    <a class="tile" href="https://www.wikipedia.org"><span class="ic" style="background:#e4e4e7;box-shadow:0 0 20px #e4e4e755">W</span><span class="nm">Wikipedia</span></a>
  </div>
</main>
<script>
  var h = new Date().getHours();
  document.getElementById('hi').textContent = h < 5 ? 'Good night' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';

  // The spinning spectrum rim and its glow, drawn from script with gradients and
  // box-shadows (the mockup's @property animation and blur filter aren't available here).
  var rim = document.getElementById('rim'), q = document.getElementById('q');
  var stops = ['#8b5cf6','#3b82f6','#22d3ee','#34d399','#f59e0b','#ec4899'];
  var conic = window.CSS && CSS.supports && CSS.supports('background-image', 'conic-gradient(from 0deg, red, blue)');
  var focused = false;
  function hex(c, a) { return c + ('0' + Math.round(a * 255).toString(16)).slice(-2); }
  function frame(ms) {
    var t = ms / 1000, deg = (t / 6 * 360) % 360;
    var breathe = 0.7 + 0.3 * Math.abs(Math.sin(t * Math.PI / 3.2));
    var strength = (focused ? 1 : 0.6) * breathe;
    var edge = conic
      ? 'conic-gradient(from ' + deg + 'deg,' + stops.join(',') + ',' + stops[0] + ')'
      : 'linear-gradient(' + deg + 'deg,' + stops.join(',') + ')';
    rim.style.background = 'linear-gradient(#0b0b0f,#0b0b0f) padding-box,' + edge + ' border-box';
    // Six coloured shadows placed around the rim, turning with it: a soft spectrum halo.
    var shadows = [];
    for (var i = 0; i < stops.length; i++) {
      var a = (deg + i * 60) * Math.PI / 180;
      var x = Math.round(Math.sin(a) * 26), y = Math.round(-Math.cos(a) * 8);
      shadows.push(x + 'px ' + y + 'px ' + (focused ? 34 : 26) + 'px ' + hex(stops[i], 0.55 * strength));
    }
    shadows.push('0 0 ' + (focused ? 22 : 14) + 'px ' + hex('#8b5cf6', 0.45 * strength));
    rim.style.boxShadow = shadows.join(',');
    // ~24 fps is plenty for a slow glow, and far lighter on the GPU than every vsync.
    if (__FRAME_MS__ > 0) setTimeout(function () { requestAnimationFrame(frame); }, focused ? __FRAME_MS__ : __FRAME_MS__ + 12);
  }
  requestAnimationFrame(__FRAME_MS__ === 0 ? function () { frame(9000); } : frame);
  // Motion off: the glow holds still, but still brightens on focus.
  function sync() {
    rim.className = (focused ? 'rim focus' : 'rim') + (q.value ? ' filled' : '');
    if (__FRAME_MS__ === 0) requestAnimationFrame(function () { frame(9000); });
  }
  q.addEventListener('focus', function () { focused = true; sync(); });
  q.addEventListener('blur', function () { focused = false; sync(); });
  q.addEventListener('input', sync);
</script>
</body></html>"##;

/// Search engines Lumox offers: (name, search URL, query parameter).
pub const ENGINES: [(&str, &str, &str); 4] = [
    ("DuckDuckGo", "https://duckduckgo.com/", "q"),
    ("Google", "https://www.google.com/search", "q"),
    ("Bing", "https://www.bing.com/search", "q"),
    ("Brave Search", "https://search.brave.com/search", "q"),
];
static ENGINE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Pick the search engine (index into `ENGINES`), from Settings.
pub fn set_engine(index: u8) {
    ENGINE.store(
        index.min(ENGINES.len() as u8 - 1),
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn engine() -> (&'static str, &'static str, &'static str) {
    ENGINES[ENGINE.load(std::sync::atomic::Ordering::Relaxed) as usize]
}

static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Private and guest windows get their own new-tab page.
static MOTION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Settings › Appearance › Motion (0 Fluid, 1 Reduced, 2 Off) for the
/// new-tab page's glow.
pub fn set_motion(motion: u8) {
    MOTION.store(motion, std::sync::atomic::Ordering::Relaxed);
}

pub fn set_mode(mode: crate::storage::Mode) {
    let v = match mode {
        crate::storage::Mode::Normal => 0,
        crate::storage::Mode::Private => 1,
        crate::storage::Mode::Guest => 2,
    };
    MODE.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// The private-window page, from the Private mockup (guest gets the amber version).
const PRIVATE_HTML: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>New Tab</title>
<style>
  html,body{margin:0;height:100%;background:#050409;color:#e4e4e7;font-family:Inter,'Segoe UI Variable','Segoe UI',system-ui,sans-serif}
  .glow{position:fixed;left:50%;top:60px;width:700px;height:320px;border-radius:50%;background:radial-gradient(closest-side,__G1__,__G2__ 55%,#05040900);transform:translate(-50%,0)}
  main{position:relative;max-width:720px;margin:0 auto;padding:110px 24px;display:flex;flex-direction:column;gap:30px}
  .icon{width:72px;height:72px;border-radius:22px;display:grid;place-items:center;background:__A__1f;border:1px solid __A__55;box-shadow:0 0 40px __A__55}
  h1{margin:0;font-size:40px;font-weight:600;letter-spacing:-.03em;color:#fafafa}
  .lead{font-size:16px;line-height:1.6;color:#a1a1aa;margin-top:12px}
  .cards{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:16px}
  .card{padding:20px;border-radius:18px;border:1px solid #ffffff10;background:#0a0910}
  .t{font-size:14px;font-weight:600;color:#fafafa;margin-bottom:10px}
  .l{font-size:13.5px;line-height:1.8;color:#a1a1aa}
  form{margin:0}
  .search{display:flex;align-items:center;height:52px;border-radius:999px;border:1.5px solid __A__66;background:#07060c;padding:0 20px;box-shadow:0 0 26px __A__33}
  input{flex:1;background:transparent;border:0;outline:none;color:#fafafa;caret-color:__A__;font:15px Inter,'Segoe UI',sans-serif}
</style></head>
<body><div class="glow"></div>
<main>
  <div class="icon"><svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="__A__" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">__ICON__</svg></div>
  <div><h1>__TITLE__</h1><div class="lead">__LEAD__</div></div>
  <form action="https://duckduckgo.com/" method="get"><div class="search"><input name="q" autocomplete="off" placeholder="__PLACEHOLDER__"></div></form>
  <div class="cards">
    <div class="card"><div class="t">Not saved</div><div class="l">__NOT__</div></div>
    <div class="card"><div class="t">Still visible to</div><div class="l">Websites you visit<br>Your employer or school<br>Your internet provider</div></div>
  </div>
</main></body></html>"##;

fn private_html() -> String {
    let private = MODE.load(std::sync::atomic::Ordering::Relaxed) == 1;
    let (accent, g1, g2, icon, title, lead, not_saved, placeholder) = if private {
        (
            "#a855f7",
            "#7c3aed40",
            "#4338ca22",
            "<path d='M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6z'/><circle cx='12' cy='12' r='3'/><path d='M4 4l16 16'/>",
            "You're browsing privately",
            "Others using this device won't see your activity. Downloads and bookmarks are kept.",
            "Browsing history<br>Cookies and site data<br>Info entered in forms",
            "Search privately or enter address",
        )
    } else {
        (
            "#f59e0b",
            "#d9770640",
            "#b4530922",
            "<circle cx='12' cy='8' r='4'/><path d='M4 21a8 8 0 0 1 16 0'/>",
            "You're browsing as a guest",
            "A fresh, empty profile. Everything is deleted when you close this window.",
            "Browsing history<br>Bookmarks and downloads list<br>Cookies and settings",
            "Search or enter address",
        )
    };
    PRIVATE_HTML
        .replace("__A__", accent)
        .replace("__G1__", g1)
        .replace("__G2__", g2)
        .replace("__ICON__", icon)
        .replace("__TITLE__", title)
        .replace("__LEAD__", lead)
        .replace("__NOT__", not_saved)
        .replace("__PLACEHOLDER__", placeholder)
}

pub fn new_tab_url() -> Url {
    // The page's search box uses the search engine chosen in Settings.
    let base = if MODE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        NEW_TAB_HTML.to_string()
    } else {
        private_html()
    };
    let frame_ms = match MOTION.load(std::sync::atomic::Ordering::Relaxed) {
        0 => "33",
        1 => "90",
        _ => "0",
    };
    let html = base
        .replace("__FRAME_MS__", frame_ms)
        .replace("https://duckduckgo.com/", engine().1)
        .replace("</body></html>", &format!("{SUGGEST_JS}</body></html>"));
    Url::parse(&format!(
        "data:text/html;charset=utf-8,{}",
        percent_encode(&html)
    ))
    .expect("new-tab data URL is valid")
}

/// Hands the search box's typing to Lumox, which shows the suggestion dropdown
/// under it (the page can't reach the engines' suggestion APIs itself). Each
/// event is a tiny request Lumox intercepts and cancels.
const SUGGEST_JS: &str = r#"<script>(function () {
  var q = document.querySelector('input[name=q]');
  if (!q) return;
  var form = q.form;
  var box = document.getElementById('rim') || q.parentNode || q;
  function ping(ev) {
    var r = box.getBoundingClientRect();
    new Image().src = 'https://lumox.internal/suggest?ev=' + ev + '&q=' + encodeURIComponent(q.value) +
      '&x=' + r.left + '&y=' + r.top + '&w=' + r.width + '&h=' + r.height + '&t=' + Date.now();
  }
  q.addEventListener('input', function () { ping('input'); });
  q.addEventListener('focus', function () { if (q.value) ping('input'); });
  q.addEventListener('blur', function () { ping('blur'); });
  q.addEventListener('keydown', function (e) {
    if (e.key === 'ArrowDown') { e.preventDefault(); ping('down'); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); ping('up'); }
    else if (e.key === 'Escape') { ping('esc'); }
    else if (e.key === 'Enter') {
      e.preventDefault(); ping('enter');
      // If Lumox didn't navigate (it normally does at once), search as usual.
      setTimeout(function () { if (form) form.submit(); }, 700);
    }
  });
})();</script>"#;

/// Is this the new-tab page? (Used to show an empty address bar for it.)
pub fn is_new_tab(url: &Url) -> bool {
    url.scheme() == "data" && url.as_str().contains("%3Ctitle%3ENew%20Tab%3C%2Ftitle%3E")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Turn whatever was typed in the address bar into a URL: a full URL, a bare
/// domain (gets https://), or otherwise a web search.
pub fn resolve_input(input: &str) -> Url {
    let text = input.trim();
    if text.is_empty() {
        return new_tab_url();
    }
    if let Ok(url) = Url::parse(text) {
        if matches!(url.scheme(), "http" | "https" | "data" | "file" | "about") {
            return url;
        }
    }
    let looks_like_host =
        !text.contains(' ') && (text.contains('.') || text.starts_with("localhost"));
    if looks_like_host {
        if let Ok(url) = Url::parse(&format!("https://{text}")) {
            return url;
        }
    }
    let (_, base, param) = engine();
    let mut search = Url::parse(base).unwrap();
    search.query_pairs_mut().append_pair(param, text);
    search
}
