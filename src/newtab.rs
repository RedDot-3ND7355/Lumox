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
  .tile:hover,.tile.on{transform:translateY(-3px);border-color:#8b5cf6;box-shadow:0 0 0 1px #8b5cf655,0 0 28px #8b5cf640,0 0 60px #22d3ee22}
  .nm{font-size:12px;color:#c4c4cc;max-width:96px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  __SHORTCUT_CSS__
</style></head>
<body><div class="glow"></div>
<main>
  <div class="hello"><h1 id="hi">Hello</h1><div class="sub">Rendered by Servo · built in Rust</div></div>
  <div class="wrap">
    <div class="rim" id="rim"><form action="__ENGINE__" method="get"><div class="in">
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#a1a1aa" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
      <input name="q" id="q" autocomplete="off" aria-label="Search the web"><span class="ph">Search the web</span>
      <button aria-label="Search"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M6 11l6-6 6 6"/></svg></button>
    </div></form></div>
  </div>
  <div class="tw" id="tw"><div class="tiles" id="tiles"></div><div class="menu" id="menu" role="menu" aria-label="Shortcut options"></div></div>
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

/// Address-bar keywords for the built-in engines ("@g cats" searches Google).
/// They start with @ so everyday searches like "d day" aren't taken as keywords.
pub const ENGINE_KEYWORDS: [&str; 4] = ["@ddg", "@g", "@bing", "@brave"];

/// User-added engines: (keyword, search address with %s).
static CUSTOM_ENGINES: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

pub fn set_custom_engines(list: &[crate::settings::SearchEngine]) {
    if let Ok(mut c) = CUSTOM_ENGINES.lock() {
        *c = list
            .iter()
            .filter(|e| !e.keyword.trim().is_empty() && e.url.contains("%s"))
            .map(|e| (e.keyword.trim().to_lowercase(), e.url.trim().to_string()))
            .collect();
    }
}

/// "keyword words…" → a search on that engine.
fn keyword_search(text: &str) -> Option<Url> {
    let (key, rest) = text.split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let key = key.to_lowercase();
    if let Some(url) = CUSTOM_ENGINES
        .lock()
        .ok()
        .and_then(|c| c.iter().find(|(k, _)| *k == key).map(|(_, u)| u.clone()))
    {
        return Url::parse(&url.replace("%s", &percent_encode(rest))).ok();
    }
    let i = ENGINE_KEYWORDS.iter().position(|k| *k == key)?;
    let (_, base, param) = ENGINES[i];
    let mut search = Url::parse(base).ok()?;
    search.query_pairs_mut().append_pair(param, rest);
    Some(search)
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
  <form action="__ENGINE__" method="get"><div class="search"><input name="q" autocomplete="off" placeholder="__PLACEHOLDER__"></div></form>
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

/// The shortcut tiles the new-tab page shows, as JSON (set from Settings).
static SHORTCUTS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_shortcuts(list: &[crate::settings::Shortcut]) {
    let json = serde_json::to_string(list).unwrap_or_else(|_| "[]".into());
    if let Ok(mut s) = SHORTCUTS.lock() {
        *s = json;
    }
}

fn shortcuts_json() -> String {
    let json = SHORTCUTS
        .lock()
        .ok()
        .map(|s| s.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            serde_json::to_string(&crate::settings::Shortcut::defaults()).unwrap_or_default()
        });
    // Safe inside <script>: every < escaped (a site's data: icon could hold
    // "<!--<script", which would swallow the rest of the page).
    json.replace('<', "\\u003c")
}

pub fn new_tab_url() -> Url {
    // The page's search box uses the search engine chosen in Settings.
    let base = if MODE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        NEW_TAB_HTML
            .replace("__SHORTCUT_CSS__", SHORTCUT_CSS)
            .replace(
                "</body></html>",
                &format!(
                    "{}</body></html>",
                    SHORTCUT_JS
                        .replace("__SHORTCUTS__", &shortcuts_json())
                        .replace("__MAX__", &crate::settings::Shortcut::MAX.to_string())
                ),
            )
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
        .replace("__ENGINE__", engine().1)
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
    if let Some(url) = keyword_search(text) {
        return url;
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

/// Styles for the shortcut tiles, their menu, the add/edit dialog and the toast.
const SHORTCUT_CSS: &str = r##"
  .tw{position:relative;width:100%}
  .tile{position:relative;min-height:99px;box-sizing:border-box}
  .ic{position:relative;width:42px;height:42px;border-radius:14px;display:grid;place-items:center;box-sizing:border-box;font-weight:600;font-size:15px}
  .ic b{color:#000;font-weight:600}
  .ic img{width:22px;height:22px;object-fit:contain}
  .ic::after{content:'';position:absolute;left:-1px;top:-1px;right:-1px;bottom:-1px;border-radius:14px;box-shadow:0 0 12px 0 currentColor;opacity:.28;pointer-events:none}
  .tile:hover .ic::after,.ic.live::after{animation:halo 2.6s ease-in-out infinite}
  @keyframes halo{0%,100%{opacity:.3;box-shadow:0 0 10px 0 currentColor}50%{opacity:.5;box-shadow:0 0 14px 1px currentColor}}
  .kb{position:absolute;top:6px;right:6px;width:24px;height:24px;border:0;border-radius:8px;background:transparent;color:#a1a1aa;display:grid;place-items:center;cursor:pointer;opacity:0;transition:opacity .2s;box-shadow:none;padding:0}
  .tile:hover .kb,.tile.on .kb{opacity:1}
  .kb:hover{background:#ffffff1a}
  .add{display:flex;flex-direction:column;align-items:center;gap:10px;padding:16px 6px;border-radius:18px;background:#0b0b0f80;border:1px dashed #ffffff26;color:#8b8b95;min-height:99px;box-sizing:border-box;cursor:pointer;font:inherit;width:auto;height:auto;box-shadow:none;transition:border-color .3s,box-shadow .3s,color .3s}
  .add:hover{border-color:#22d3ee;color:#a5f3fc;box-shadow:0 0 0 1px #22d3ee44,0 0 28px #22d3ee33}
  .add .ic{border:1px solid #ffffff1f;background:#ffffff08}
  .add .ic::after{display:none}
  .add span:last-child{font-size:12px}
  .menu{position:absolute;z-index:5;width:256px;padding:6px;box-sizing:border-box;border-radius:14px;background:linear-gradient(180deg,#16131fee,#0d0c13f2);border:1px solid #8b5cf655;box-shadow:0 18px 50px #000000cc,0 0 34px #8b5cf63a,0 0 70px #22d3ee14;display:none;flex-direction:column;gap:1px;font-size:13px}
  .menu.open{display:flex}
  .mh{display:flex;align-items:center;gap:10px;padding:8px 10px 10px;border-bottom:1px solid #ffffff10;margin-bottom:4px}
  .mh .ic{width:22px;height:22px;border-radius:7px;font-size:11px}
  .mh .ic img{width:14px;height:14px}
  .mh .ic::after{display:none}
  .mh div{display:flex;flex-direction:column;min-width:0}
  .mh strong{color:#fafafa;font-weight:500}
  .mh small{font:11px 'JetBrains Mono',Consolas,monospace;color:#8b8b95;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .mi{display:flex;align-items:center;gap:10px;padding:8px 10px;border:0;border-radius:8px;background:transparent;color:#d4d4d8;font:inherit;text-align:left;cursor:pointer;width:auto;height:auto;box-shadow:none}
  .mi:hover{background:#8b5cf62a;color:#fafafa}
  .mi span{flex:1;white-space:nowrap}
  .mi em{font:normal 11px 'JetBrains Mono',Consolas,monospace;color:#71717a}
  .mi.off{color:#52525b;pointer-events:none}
  .mi.danger{color:#fca5a5}
  .mi.danger:hover{background:#f871711f;color:#fecaca}
  .mrow{display:flex;gap:4px;padding:2px 0}
  .mrow .mi{flex:1;justify-content:center;gap:6px;padding:8px 6px}
  .sep{height:1px;margin:4px 6px;background:#ffffff10}
  .veil{position:fixed;left:0;top:0;right:0;bottom:0;z-index:10;background:#050507b3;display:none;align-items:center;justify-content:center}
  .veil.open{display:flex}
  .dlg{width:440px;box-sizing:border-box;padding:24px;border-radius:22px;background:linear-gradient(180deg,#15121ff2,#0b0a11f7);border:1px solid #8b5cf666;box-shadow:0 30px 80px #000000d9,0 0 50px #8b5cf640,0 0 110px #22d3ee1a;display:flex;flex-direction:column;gap:20px}
  .dh{display:flex;align-items:center;gap:16px}
  .pv{width:86px;flex:none;display:flex;flex-direction:column;align-items:center;gap:8px;padding:12px 4px;border-radius:16px;background:#0b0b0f;border:1px solid #8b5cf6;box-shadow:0 0 24px #8b5cf640}
  .pv .nm{font-size:11px;max-width:76px}
  .spin{position:absolute;left:-5px;top:-5px;width:50px;height:50px;display:none;animation:turn .9s linear infinite}
  .ic.busy .spin{display:block}
  @keyframes turn{to{transform:rotate(360deg)}}
  .dlg h2{margin:0;font-size:20px;font-weight:600;color:#fafafa;letter-spacing:-.01em}
  .hint{font-size:13px;color:#a1a1aa}
  .fl{display:flex;flex-direction:column;gap:6px}
  .fl label,.fl .lb{font-size:12px;color:#a1a1aa;font-weight:500}
  .fi{height:42px;box-sizing:border-box;padding:0 14px;border-radius:12px;border:1px solid #ffffff1f;background:#07060b;color:#fafafa;font:14px Inter,'Segoe UI',sans-serif;outline:none;flex:none;transition:border-color .2s,box-shadow .2s}
  .fi:focus{border-color:#a78bfa;box-shadow:0 0 0 3px #8b5cf62e}
  .fi.mono{font:13px 'JetBrains Mono',Consolas,monospace}
  .fi.bad{border-color:#f87171}
  .st{display:none;align-items:center;gap:6px;font-size:12px}
  .st.show{display:flex}
  .st i{width:6px;height:6px;border-radius:999px;background:currentColor;box-shadow:0 0 8px currentColor}
  .err{display:none;font-size:12px;color:#fca5a5}
  .err.show{display:block}
  .sws{display:flex;gap:10px;align-items:center}
  .sw{width:28px;height:28px;border-radius:999px;border:2px solid transparent;cursor:pointer;padding:0;transition:transform .2s}
  .sw:hover{transform:scale(1.12)}
  .acts{display:flex;justify-content:flex-end;gap:10px;padding-top:4px}
  .ghost,.primary{width:auto;height:40px;border-radius:999px;font:500 14px Inter,'Segoe UI',sans-serif;cursor:pointer;display:inline-flex}
  .ghost{padding:0 18px;border:1px solid #ffffff1f;background:transparent;color:#e4e4e7;box-shadow:none}
  .ghost:hover{background:#ffffff14}
  .primary{padding:0 22px;border:0;background:linear-gradient(90deg,#8b5cf6,#6366f1 55%,#22d3ee);color:#fff;font-weight:600;box-shadow:0 0 22px #8b5cf666}
  .primary:hover{box-shadow:0 0 0 1px #c4b5fd,0 0 30px #8b5cf699}
  .toast{position:fixed;left:50%;bottom:40px;transform:translateX(-50%);z-index:20;display:none;align-items:center;gap:14px;padding:10px 10px 10px 18px;border-radius:999px;background:linear-gradient(90deg,#17132af2,#0e1a22f2);border:1px solid #8b5cf666;box-shadow:0 0 30px #8b5cf655,0 0 60px #22d3ee22,0 16px 40px #000000b3;font-size:13px;color:#e4e4e7;white-space:nowrap}
  .toast.open{display:flex}
  .toast i{width:8px;height:8px;border-radius:999px;background:#22d3ee;box-shadow:0 0 10px #22d3ee}
  .toast button{width:auto;height:30px;padding:0 14px;border-radius:999px;border:1px solid #22d3ee66;background:#22d3ee1a;color:#a5f3fc;font:600 12px Inter,sans-serif;cursor:pointer;box-shadow:none}
"##;

/// Shortcut tiles: right-click (or ⋮) menu, add/edit dialog with the site's
/// icon looked up by Lumox, reordering and remove-with-undo. Changes go to
/// Lumox as tiny requests to lumox.internal, which it intercepts.
const SHORTCUT_JS: &str = r##"<div class="veil" id="veil"><div class="dlg" role="dialog" aria-modal="true" aria-labelledby="dt">
  <div class="dh"><div class="pv"><span class="ic live" id="pic"></span><span class="nm" id="pnm"></span></div>
    <div style="display:flex;flex-direction:column;gap:4px"><h2 id="dt">Add shortcut</h2><span class="hint">Shows on every new tab. Up to __MAX__ shortcuts.</span></div></div>
  <div class="fl"><label for="sn">Name</label><input class="fi" id="sn" autocomplete="off" placeholder="Leave empty to use the site's name"></div>
  <div class="fl"><label for="su">Address</label><input class="fi mono" id="su" autocomplete="off" placeholder="example.com">
    <span class="err" id="serr">Enter a web address, like example.com</span><span class="st" id="sst"><i></i><span></span></span></div>
  <div class="fl"><span class="lb">Colour</span><div class="sws" id="sws"></div></div>
  <div class="acts"><button class="ghost" id="scancel" type="button">Cancel</button><button class="primary" id="ssave" type="button">Add</button></div>
</div></div>
<div class="toast" id="toast" role="status"><i></i><span></span><button type="button">Undo</button></div>
<script>(function () {
  var list = __SHORTCUTS__, MAX = __MAX__;
  var COLORS = [['#a78bfa','Violet'],['#22d3ee','Cyan'],['#34d399','Mint'],['#f59e0b','Amber'],['#fb7185','Rose'],['#60a5fa','Blue'],['#e4e4e7','Silver']];
  var grid = document.getElementById('tiles'), menu = document.getElementById('menu'), tw = document.getElementById('tw');
  var veil = document.getElementById('veil'), sn = document.getElementById('sn'), su = document.getElementById('su');
  var pic = document.getElementById('pic'), pnm = document.getElementById('pnm'), sst = document.getElementById('sst');
  var serr = document.getElementById('serr'), sws = document.getElementById('sws'), toast = document.getElementById('toast');
  var open = -1, editing = null, draft = null, tried = false, toastTimer = 0, lookTimer = 0, undoList = null, asked = {};
  var SVG = 'http://www.w3.org/2000/svg';

  function send(path, params) {
    var q = []; for (var k in params) q.push(k + '=' + encodeURIComponent(params[k]));
    new Image().src = 'https://lumox.internal/' + path + '?' + q.join('&') + '&t=' + Date.now();
  }
  function rawHost(u) { return String(u || '').trim().replace(/^[a-z]+:\/\//i, '').replace(/[\/?#].*$/, '').toLowerCase(); }
  function host(u) { return rawHost(u).replace(/^www\./, ''); }
  function valid(u) { var h = rawHost(u); return /^[^\s.:]+(\.[^\s.:]+)+(:\d+)?$/.test(h) || /^localhost(:\d+)?$/.test(h); }
  function full(u) { u = String(u).trim(); return /^[a-z]+:\/\//i.test(u) ? u : 'https://' + u; }
  function nice(u) { var h = host(u).split('.'); var c = h.length > 1 ? h[h.length - 2] : h[0]; return c ? c.charAt(0).toUpperCase() + c.slice(1) : ''; }
  function letter(n) { return (n || '?').charAt(0).toUpperCase(); }
  function hasIcon(s) { return s.icon && s.icon !== 'none'; }
  function save() { send('sc-save', { data: JSON.stringify(list.map(function (s) { return { name: s.name, url: s.url, color: s.color }; })) }); }

  // An icon box: the site's icon on dark glass, or the coloured letter.
  function paintIcon(el, s, name) {
    el.textContent = '';
    el.style.color = s.color;
    var spin = document.createElementNS(SVG, 'svg');
    spin.setAttribute('class', 'spin'); spin.setAttribute('viewBox', '0 0 50 50');
    var c = document.createElementNS(SVG, 'circle');
    c.setAttribute('cx', '25'); c.setAttribute('cy', '25'); c.setAttribute('r', '23'); c.setAttribute('fill', 'none');
    c.setAttribute('stroke', '#22d3ee'); c.setAttribute('stroke-width', '1.6'); c.setAttribute('stroke-linecap', 'round'); c.setAttribute('stroke-dasharray', '30 120');
    spin.appendChild(c); el.appendChild(spin);
    function asLetter() {
      el.style.background = s.color; el.style.border = '1px solid transparent';
      var b = document.createElement('b'); b.textContent = letter(name || s.name); el.appendChild(b);
    }
    if (hasIcon(s)) {
      el.style.background = 'linear-gradient(180deg,#ffffff14,#ffffff05),#0e0d14';
      el.style.border = '1px solid ' + s.color + '66';
      var img = document.createElement('img'); img.alt = ''; img.src = s.icon;
      img.onerror = function () { img.remove(); asLetter(); };
      el.appendChild(img);
    } else asLetter();
  }
  function svgIcon(d, color) {
    var s = document.createElementNS(SVG, 'svg');
    s.setAttribute('width', '15'); s.setAttribute('height', '15'); s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('fill', 'none');
    s.setAttribute('stroke', color); s.setAttribute('stroke-width', '2'); s.setAttribute('stroke-linecap', 'round'); s.setAttribute('stroke-linejoin', 'round');
    var p = document.createElementNS(SVG, 'path'); p.setAttribute('d', d); s.appendChild(p); return s;
  }

  function render() {
    grid.textContent = '';
    list.forEach(function (s, i) {
      var a = document.createElement('a'); a.className = 'tile' + (open === i ? ' on' : ''); a.href = s.url;
      a.addEventListener('contextmenu', function (e) { e.preventDefault(); showMenu(i); });
      var kb = document.createElement('button'); kb.className = 'kb'; kb.type = 'button'; kb.setAttribute('aria-label', 'Options for ' + s.name);
      var dots = svgIcon('M12 5h.01M12 12h.01M12 19h.01', 'currentColor'); dots.setAttribute('stroke-width', '3.4'); kb.appendChild(dots);
      kb.addEventListener('click', function (e) { e.preventDefault(); e.stopPropagation(); if (open === i) hideMenu(); else showMenu(i); });
      a.appendChild(kb);
      var ic = document.createElement('span'); ic.className = 'ic'; paintIcon(ic, s); a.appendChild(ic);
      var nm = document.createElement('span'); nm.className = 'nm'; nm.textContent = s.name; a.appendChild(nm);
      grid.appendChild(a);
      if (!s.icon && !asked[s.url]) { asked[s.url] = 1; send('sc-icon', { url: s.url }); }
    });
    if (list.length < MAX) {
      var add = document.createElement('button'); add.className = 'add'; add.type = 'button'; add.setAttribute('aria-label', 'Add shortcut');
      var ic = document.createElement('span'); ic.className = 'ic'; ic.appendChild(svgIcon('M12 5v14M5 12h14', 'currentColor'));
      var t = document.createElement('span'); t.textContent = 'Add shortcut';
      add.appendChild(ic); add.appendChild(t);
      add.addEventListener('click', function () { openDialog(-1); });
      grid.appendChild(add);
    }
  }

  function item(label, d, color, run, extra, cls) {
    var b = document.createElement('button'); b.type = 'button'; b.className = 'mi' + (cls ? ' ' + cls : ''); b.setAttribute('role', 'menuitem');
    if (d) b.appendChild(svgIcon(d, color));
    var t = document.createElement('span'); t.textContent = label; b.appendChild(t);
    if (extra) { var em = document.createElement('em'); em.textContent = extra; b.appendChild(em); }
    b.addEventListener('click', function (e) { e.stopPropagation(); run(); });
    return b;
  }
  function sep() { var d = document.createElement('div'); d.className = 'sep'; return d; }
  function showMenu(i) {
    open = i; var s = list[i]; render(); menu.textContent = '';
    var h = document.createElement('div'); h.className = 'mh';
    var ic = document.createElement('span'); ic.className = 'ic'; paintIcon(ic, s); h.appendChild(ic);
    var tx = document.createElement('div'); var st = document.createElement('strong'); st.textContent = s.name;
    var sm = document.createElement('small'); sm.textContent = host(s.url); tx.appendChild(st); tx.appendChild(sm); h.appendChild(tx);
    menu.appendChild(h);
    var V = '#a78bfa', C = '#22d3ee';
    menu.appendChild(item('Open', 'M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5', V, function () { hideMenu(); location.href = s.url; }));
    menu.appendChild(item('Open in new tab', 'M3 7a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 9h18M12 12v5M9.5 14.5h5', V, function () { hideMenu(); send('sc-open', { url: s.url, how: 'tab' }); }, 'Middle-click'));
    menu.appendChild(item('Open in split view', 'M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM12 4v16', V, function () { hideMenu(); send('sc-open', { url: s.url, how: 'split' }); }));
    menu.appendChild(item('Open in private window', 'M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6zM4 4l16 16', V, function () { hideMenu(); send('sc-open', { url: s.url, how: 'private' }); }));
    menu.appendChild(sep());
    menu.appendChild(item('Edit shortcut…', 'M4 20h4L19 9l-4-4L4 16v4zM14 6l4 4', C, function () { openDialog(i); }));
    menu.appendChild(item('Copy address', 'M10 8h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3', C, function () { hideMenu(); send('sc-copy', { text: s.url }); flash('Address copied'); }));
    var row = document.createElement('div'); row.className = 'mrow';
    row.appendChild(item('Move left', 'M15 6l-6 6 6 6', 'currentColor', function () { move(-1); }, null, i === 0 ? 'off' : ''));
    row.appendChild(item('Move right', 'M9 6l6 6-6 6', 'currentColor', function () { move(1); }, null, i === list.length - 1 ? 'off' : ''));
    menu.appendChild(row);
    menu.appendChild(sep());
    menu.appendChild(item('Remove', 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13', '#f87171', function () {
      var before = list.slice(); list.splice(i, 1); hideMenu(); save(); flash(s.name + ' removed', before);
    }, null, 'danger'));
    // Beside the tile, kept inside the row of tiles.
    var tile = grid.children[i];
    var x = tile.offsetLeft + tile.offsetWidth - 18, y = tile.offsetTop + 34;
    if (x + 256 > tw.offsetWidth) x = tile.offsetLeft - 256 + 10;
    menu.style.left = Math.max(0, x) + 'px'; menu.style.top = y + 'px';
    menu.className = 'menu open';
  }
  function hideMenu() { if (open < 0) return; open = -1; menu.className = 'menu'; render(); }
  function move(d) {
    var i = open, j = i + d; if (j < 0 || j >= list.length) return;
    var t = list[i]; list[i] = list[j]; list[j] = t; save(); showMenu(j);
  }

  function flash(text, before) {
    clearTimeout(toastTimer); undoList = before || null;
    toast.querySelector('span').textContent = text;
    toast.querySelector('button').style.display = before ? '' : 'none';
    toast.className = 'toast open';
    toastTimer = setTimeout(function () { toast.className = 'toast'; undoList = null; }, 4200);
  }
  toast.querySelector('button').addEventListener('click', function () {
    if (undoList) { list = undoList; undoList = null; save(); render(); }
    toast.className = 'toast';
  });

  // ── Add / edit ──
  COLORS.forEach(function (c) {
    var b = document.createElement('button'); b.type = 'button'; b.className = 'sw'; b.setAttribute('aria-label', c[1]);
    b.style.background = c[0]; b.dataset.c = c[0];
    b.addEventListener('click', function () { draft.color = c[0]; paintDraft(); });
    sws.appendChild(b);
  });
  function status(text, color) {
    sst.className = text ? 'st show' : 'st'; sst.style.color = color || '#a1a1aa'; sst.querySelector('span').textContent = text || '';
  }
  function paintDraft() {
    var name = sn.value.trim() || nice(su.value) || 'New shortcut';
    paintIcon(pic, draft, name); pnm.textContent = name;
    pic.className = 'ic live' + (draft.looking ? ' busy' : '');
    Array.prototype.forEach.call(sws.children, function (b) {
      var on = b.dataset.c === draft.color;
      b.style.borderColor = on ? '#fafafa' : 'transparent';
      b.style.boxShadow = '0 0 14px ' + b.dataset.c + (on ? '99' : '33');
      b.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
    var bad = tried && !valid(su.value);
    su.className = 'fi mono' + (bad ? ' bad' : ''); serr.className = 'err' + (bad ? ' show' : '');
    if (bad || !valid(su.value)) status('');
    else if (draft.looking) status('Looking for the site’s icon…');
    else if (hasIcon(draft)) status('Using the site’s icon', '#67e8f9');
    else if (draft.icon === 'none') status('No icon on this site · using a letter', '#fbbf24');
    else status('');
  }
  function lookUp() {
    clearTimeout(lookTimer);
    if (!valid(su.value)) { draft.looking = false; draft.icon = ''; draft.for = ''; paintDraft(); return; }
    var url = full(su.value);
    if (host(url) === host(draft.for)) return paintDraft();
    draft.looking = true; draft.icon = ''; draft.for = url; paintDraft();
    lookTimer = setTimeout(function () { send('sc-icon', { url: url }); }, 450);
  }
  // Lumox answers icon lookups here: a data: URL, or "none".
  window.__lumoxShortcutIcon = function (url, icon) {
    var changed = false;
    list.forEach(function (s) { if (host(s.url) === host(url) && s.icon !== icon) { s.icon = icon; changed = true; } });
    if (changed && open < 0) render();
    if (draft && host(draft.for) === host(url)) { draft.icon = icon; draft.looking = false; paintDraft(); }
  };
  function openDialog(i) {
    hideMenu(); editing = i; tried = false;
    var s = i >= 0 ? list[i] : null;
    var used = list.map(function (x) { return x.color; });
    var free = COLORS.filter(function (c) { return used.indexOf(c[0]) < 0; })[0] || COLORS[0];
    draft = s ? { color: s.color, icon: s.icon, for: s.url, looking: false } : { color: free[0], icon: '', for: '', looking: false };
    sn.value = s ? s.name : ''; su.value = s ? s.url.replace(/^https:\/\//, '') : '';
    document.getElementById('dt').textContent = s ? 'Edit shortcut' : 'Add shortcut';
    document.getElementById('ssave').textContent = s ? 'Save' : 'Add';
    veil.className = 'veil open'; paintDraft(); (s ? sn : su).focus();
  }
  function closeDialog() { veil.className = 'veil'; draft = null; clearTimeout(lookTimer); }
  function commit() {
    if (!valid(su.value)) { tried = true; paintDraft(); su.focus(); return; }
    var url = full(su.value);
    var s = { name: sn.value.trim() || nice(url), url: url, color: draft.color, icon: host(url) === host(draft.for) ? draft.icon : '' };
    if (editing >= 0) list[editing] = s; else list.push(s);
    var added = editing < 0;
    closeDialog(); save(); render();
    flash(added ? s.name + ' added to your shortcuts' : 'Shortcut saved');
  }
  sn.addEventListener('input', paintDraft);
  su.addEventListener('input', function () { paintDraft(); clearTimeout(lookTimer); lookTimer = setTimeout(lookUp, 450); });
  document.getElementById('scancel').addEventListener('click', closeDialog);
  document.getElementById('ssave').addEventListener('click', commit);
  veil.addEventListener('click', function (e) { if (e.target === veil) closeDialog(); });
  [sn, su].forEach(function (f) { f.addEventListener('keydown', function (e) { if (e.key === 'Enter') { e.preventDefault(); commit(); } }); });
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape') { if (draft) closeDialog(); else hideMenu(); } });
  document.addEventListener('click', function (e) { if (open >= 0 && !menu.contains(e.target)) hideMenu(); });
  menu.addEventListener('contextmenu', function (e) { e.preventDefault(); });
  render();
})();</script>"##;

/// Find a site's icon: the page's `<link rel="icon">`, else `/favicon.ico`.
/// `Ok(None)` means the site answered but has no icon.
pub fn fetch_icon(page: &str) -> Result<Option<String>, String> {
    use std::time::Duration;
    let base = Url::parse(page).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .into();
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Lumox Servo/0.8";
    let get = |url: &str, limit: u64| -> Result<(Vec<u8>, String), String> {
        let resp = agent
            .get(url)
            .header("User-Agent", ua)
            .call()
            .map_err(|e| e.to_string())?;
        let kind = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = resp
            .into_body()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        Ok((bytes, kind))
    };
    let mut candidates = Vec::new();
    let mut reached = false;
    if let Ok((html, _)) = get(base.as_str(), 1024 * 1024) {
        reached = true;
        let html = String::from_utf8_lossy(&html);
        for href in icon_links(&html) {
            if let Ok(u) = base.join(&href) {
                candidates.push(u.to_string());
            }
        }
    }
    if let Ok(u) = base.join("/favicon.ico") {
        candidates.push(u.to_string());
    }
    for url in candidates {
        if let Some(data) = url.strip_prefix("data:") {
            if data.starts_with("image/") && url.len() < 64 * 1024 {
                return Ok(Some(url));
            }
            continue;
        }
        match get(&url, 64 * 1024) {
            Ok((bytes, kind)) => {
                reached = true;
                if let Some(mime) = image_type(&bytes, &kind) {
                    return Ok(Some(format!("data:{mime};base64,{}", base64(&bytes))));
                }
            }
            Err(e) if e.contains("404") || e.contains("StatusCode") => reached = true,
            Err(_) => {}
        }
    }
    if reached {
        Ok(None)
    } else {
        Err("The site couldn't be reached".into())
    }
}

/// `href`s of `<link rel="…icon…">` tags, largest declared size first.
fn icon_links(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<link") {
        let start = at + i;
        // The tag ends at the first > outside quotes (emoji favicons put
        // whole <svg> markup inside href="data:…").
        let end = {
            let mut quote: Option<u8> = None;
            let mut end = lower.len();
            for (i, b) in lower.bytes().enumerate().skip(start) {
                match (quote, b) {
                    (Some(q), _) if b == q => quote = None,
                    (Some(_), _) => {}
                    (None, b'"' | b'\'') => quote = Some(b),
                    (None, b'>') => {
                        end = i;
                        break;
                    }
                    _ => {}
                }
            }
            end
        };
        let tag = &html[start..end];
        let tag_l = &lower[start..end];
        at = end;
        let rel = attr(tag, tag_l, "rel")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !rel
            .split_whitespace()
            .any(|r| r == "icon" || r == "apple-touch-icon")
            || rel.contains("mask-icon")
        {
            continue;
        }
        let Some(href) = attr(tag, tag_l, "href") else {
            continue;
        };
        let size = attr(tag, tag_l, "sizes")
            .and_then(|s| {
                s.split(['x', 'X'])
                    .next()
                    .and_then(|n| n.parse::<u32>().ok())
            })
            .unwrap_or(if rel.contains("apple") { 180 } else { 32 });
        // 32–192 px looks crisp at tile size without being heavy.
        let score = if (32..=192).contains(&size) {
            1000 - size
        } else {
            size.min(999) / 4
        };
        found.push((score, href.replace("&amp;", "&")));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, h)| h).collect()
}

fn attr(tag: &str, tag_l: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = tag_l[from..].find(name) {
        let pos = from + i;
        from = pos + name.len();
        let before_ok = pos == 0 || tag_l.as_bytes()[pos - 1].is_ascii_whitespace();
        let rest = tag_l[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let vstart = tag_l.len() - rest.len() + 1;
        let raw = tag[vstart..].trim_start();
        let value = match raw.chars().next() {
            Some(q @ ('"' | '\'')) => raw[1..].split(q).next().unwrap_or(""),
            _ => raw.split(char::is_whitespace).next().unwrap_or(""),
        };
        return Some(value.trim_end_matches('/').to_string());
    }
    None
}

fn image_type(bytes: &[u8], header: &str) -> Option<&'static str> {
    let b = bytes;
    if b.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if b.starts_with(&[0, 0, 1, 0]) {
        Some("image/x-icon")
    } else if b.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF8") {
        Some("image/gif")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if header.contains("svg")
        || String::from_utf8_lossy(&b[..b.len().min(512)]).contains("<svg")
    {
        Some("image/svg+xml")
    } else {
        None
    }
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
