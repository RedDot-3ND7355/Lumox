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
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
  function sync() { rim.className = (focused ? 'rim focus' : 'rim') + (q.value ? ' filled' : ''); }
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

pub fn new_tab_url() -> Url {
    // The page's search box uses the search engine chosen in Settings.
    let html = NEW_TAB_HTML.replace("https://duckduckgo.com/", engine().1);
    Url::parse(&format!(
        "data:text/html;charset=utf-8,{}",
        percent_encode(&html)
    ))
    .expect("new-tab data URL is valid")
}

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
