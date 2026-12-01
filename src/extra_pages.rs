//! Lumox's own in-tab pages and page tools: the crashed-tab page, the page
//! source view, reader mode and the screenshot area picker.
//!
//! The pages are `data:` URLs. The original address rides in the fragment
//! (`#lumox-crash=` / `#lumox-source=`) so the address bar can show it.

use url::Url;

fn percent(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn unpercent(input: &str) -> String {
    let b = input.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// JSON for a `<script>` block (no `</script>` break-out).
fn script_json(s: &str) -> String {
    // Every < escaped: "</script>" and "<!--<script" can't end or confuse the block.
    serde_json::to_string(s)
        .unwrap_or_else(|_| "\"\"".into())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn page(html: &str, marker: &str, original: &str) -> Url {
    let text = format!(
        "data:text/html;charset=utf-8,{}#{marker}={}",
        percent(html),
        percent(original)
    );
    Url::parse(&text).unwrap_or_else(|_| Url::parse("about:blank").unwrap())
}

/// The address a Lumox page stands for, for the address bar.
pub fn display_url(url: &Url) -> Option<String> {
    if url.scheme() != "data" {
        return None;
    }
    let fragment = url.fragment()?;
    if let Some(v) = fragment.strip_prefix("lumox-source=") {
        return Some(format!("view-source:{}", unpercent(v)));
    }
    fragment.strip_prefix("lumox-crash=").map(unpercent)
}

/// The page a crashed tab was showing, when it's showing the crash page.
pub fn crashed_url(url: &Url) -> Option<String> {
    (url.scheme() == "data")
        .then(|| url.fragment()?.strip_prefix("lumox-crash=").map(unpercent))
        .flatten()
}

const STYLE: &str = r##"
  html,body{margin:0;min-height:100%;background:#050507;color:#e4e4e7;font-family:Inter,'Segoe UI Variable','Segoe UI',system-ui,sans-serif}
  .glow{position:fixed;left:50%;top:60px;width:760px;height:340px;border-radius:50%;transform:translate(-50%,0);pointer-events:none}
"##;

/// "This tab crashed" with Reload and Go back.
pub fn crash_page(original: &str, reason: &str) -> Url {
    let host = Url::parse(original)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "This page".into());
    let mut reason = reason.lines().next().unwrap_or("").trim().to_string();
    if reason.chars().count() > 220 {
        reason = reason.chars().take(217).collect::<String>() + "…";
    }
    let html = format!(
        r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Tab crashed</title><style>{STYLE}
  .glow{{background:radial-gradient(closest-side,#f8717133,#8b5cf61c 55%,#05050700)}}
  main{{position:relative;max-width:560px;margin:0 auto;padding:140px 24px 60px;display:flex;flex-direction:column;gap:22px}}
  .icon{{width:72px;height:72px;border-radius:22px;display:grid;place-items:center;background:#f871711f;border:1px solid #f8717166;box-shadow:0 0 40px #f8717144}}
  h1{{margin:0;font-size:34px;font-weight:600;letter-spacing:-.02em;color:#fafafa}}
  p{{margin:0;font-size:15px;line-height:1.6;color:#a1a1aa}}
  .why{{font:12.5px 'JetBrains Mono',Consolas,monospace;color:#fca5a5;background:#0b0a10;border:1px solid #ffffff12;border-radius:14px;padding:12px 14px;word-break:break-word}}
  .row{{display:flex;gap:10px;flex-wrap:wrap}}
  a.btn{{display:inline-flex;align-items:center;height:42px;padding:0 22px;border-radius:999px;text-decoration:none;font-weight:600;font-size:14px}}
  .go{{color:#fff;background:linear-gradient(90deg,#8b5cf6,#6366f1 55%,#22d3ee);box-shadow:0 0 22px #8b5cf666}}
  .go:hover{{box-shadow:0 0 0 1px #c4b5fd,0 0 30px #8b5cf699}}
  .ghost{{color:#e4e4e7;border:1px solid #ffffff26}}
  .ghost:hover{{background:#ffffff14}}
  .hint{{font-size:12.5px;color:#71717a}}
</style></head><body><div class="glow"></div><main>
  <div class="icon"><svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#f87171" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l9.5 16.5h-19z"/><path d="M12 10v4M12 17.5v.5"/></svg></div>
  <div style="display:flex;flex-direction:column;gap:10px"><h1>This tab crashed</h1><p>{host} stopped working. Your other tabs are fine.</p></div>
  {why}
  <div class="row"><a class="btn go" href="{href}">Reload</a><a class="btn ghost" href="javascript:history.back()">Go back</a></div>
  <p class="hint">If it keeps happening, turn on Settings › System › Error logging and send the logs with the address.</p>
</main></body></html>"##,
        host = html_escape(&host),
        why = if reason.is_empty() {
            String::new()
        } else {
            format!(r##"<div class="why">{}</div>"##, html_escape(&reason))
        },
        href = html_escape(original),
    );
    page(&html, "lumox-crash", original)
}

/// The page's source with line numbers and colours.
pub fn source_page(original: &str, source: &str) -> Url {
    let html = format!(
        r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>view-source:{title}</title><style>
  html,body{{margin:0;background:#07060b;color:#d4d4d8}}
  .bar{{position:sticky;top:0;z-index:2;display:flex;align-items:center;gap:12px;padding:10px 18px;background:#0d0b14ee;border-bottom:1px solid #8b5cf633;font:13px Inter,'Segoe UI',sans-serif;color:#a1a1aa}}
  .bar b{{color:#fafafa;font-weight:600}}
  .bar span{{font:12px 'JetBrains Mono',Consolas,monospace;color:#c4b5fd;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}
  .bar label{{margin-left:auto;display:flex;gap:6px;align-items:center;cursor:pointer}}
  pre{{margin:0;padding:10px 0 40px;font:12.5px/1.6 'JetBrains Mono',Consolas,monospace;counter-reset:l}}
  pre div{{padding:0 18px 0 0;white-space:pre}}
  pre.wrap div{{white-space:pre-wrap;word-break:break-all}}
  pre div::before{{counter-increment:l;content:counter(l);display:inline-block;width:56px;margin-right:16px;text-align:right;color:#52525b;user-select:none}}
  .t{{color:#c4b5fd}}.a{{color:#67e8f9}}.s{{color:#86efac}}.c{{color:#71717a;font-style:italic}}.d{{color:#f9a8d4}}
</style></head><body><div class="bar"><b>Page source</b><span>{title}</span><label><input type="checkbox" id="wrap"> Wrap lines</label></div><pre id="src"></pre>
<script>(function () {{
  var text = {src};
  var pre = document.getElementById('src');
  function esc(s) {{ return s.replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;'); }}
  // A small HTML colourer: comments, doctype, tags, attribute names and values.
  var out = esc(text)
    .replace(/&lt;!--[\s\S]*?--&gt;/g, function (m) {{ return '\u0001c' + m + '\u0002'; }})
    .replace(/&lt;!DOCTYPE[^&]*?&gt;/gi, function (m) {{ return '\u0001d' + m + '\u0002'; }})
    .replace(/(&lt;\/?)([a-zA-Z][\w:-]*)([^]*?)(\/?&gt;)/g, function (m, open, name, attrs, close) {{
      if (m.indexOf('\u0001') >= 0) return m;
      attrs = attrs.replace(/([\w:-]+)(=)("[^"]*"|'[^']*'|[^\s"']+)?/g, function (a, n, eq, v) {{
        return '\u0001a' + n + '\u0002' + eq + (v ? '\u0001s' + v + '\u0002' : '');
      }});
      return '\u0001t' + open + name + '\u0002' + attrs + '\u0001t' + close + '\u0002';
    }});
  var html = out.replace(/\u0001(\w)/g, '<span class="$1">').replace(/\u0002/g, '</span>');
  // Spans that cross line breaks are closed and reopened per line.
  var lines = html.split('\n'), open = [], frag = [];
  for (var i = 0; i < lines.length; i++) {{
    var line = open.map(function (c) {{ return '<span class="' + c + '">'; }}).join('') + lines[i];
    var re = /<span class="(\w)">|<\/span>/g, m;
    while ((m = re.exec(lines[i]))) {{ if (m[1]) open.push(m[1]); else open.pop(); }}
    frag.push('<div>' + line + open.map(function () {{ return '</span>'; }}).join('') + '</div>');
  }}
  pre.innerHTML = frag.join('');
  document.getElementById('wrap').addEventListener('change', function (e) {{ pre.className = e.target.checked ? 'wrap' : ''; }});
}})();</script></body></html>"##,
        title = html_escape(original),
        src = script_json(source),
    );
    page(&html, "lumox-source", original)
}

/// Reader mode: toggles a clean reading view over the page. Returns "on",
/// "off" or "none" (no article found).
pub const READER_JS: &str = r##"(function () {
  var old = document.getElementById('__lumox_reader');
  if (old) { old.remove(); document.documentElement.style.overflow = window.__lumoxReaderOverflow || ''; return 'off'; }
  var best = null, scores = new Map();
  document.querySelectorAll('p, pre, blockquote li').forEach(function (p) {
    var n = (p.textContent || '').trim().length;
    if (n < 60) return;
    var a = p.parentElement, b = a && a.parentElement;
    if (a) scores.set(a, (scores.get(a) || 0) + n);
    if (b) scores.set(b, (scores.get(b) || 0) + n / 2);
  });
  var art = document.querySelector('article');
  scores.forEach(function (v, el) {
    if (/comment|footer|sidebar|nav|menu|related|share|promo/i.test((el.className || '') + ' ' + (el.id || ''))) v *= 0.3;
    if (!best || v > best.v) best = { el: el, v: v };
  });
  if (art && (!best || (art.textContent || '').length > best.v * 0.8)) best = { el: art, v: 1e9 };
  if (!best || best.v < 400) return 'none';
  var keep = /^(P|H[1-6]|UL|OL|LI|BLOCKQUOTE|PRE|CODE|FIGURE|FIGCAPTION|IMG|PICTURE|SOURCE|A|EM|STRONG|B|I|U|S|SUB|SUP|BR|HR|TABLE|THEAD|TBODY|TR|TD|TH|SPAN|DIV|SECTION|DL|DT|DD|MARK|SMALL|TIME)$/;
  function clean(src) {
    var out = document.createDocumentFragment();
    src.childNodes.forEach(function (n) {
      if (n.nodeType === 3) { out.appendChild(document.createTextNode(n.textContent)); return; }
      if (n.nodeType !== 1 || !keep.test(n.tagName)) return;
      var cs = getComputedStyle(n);
      if (cs.display === 'none' || cs.visibility === 'hidden' || n.getAttribute('aria-hidden') === 'true') return;
      if (/^(DIV|SECTION|SPAN)$/.test(n.tagName)) {
        if (/comment|share|social|newsletter|promo|related|advert|ad-|sidebar/i.test((n.className || '') + ' ' + (n.id || ''))) return;
        out.appendChild(clean(n)); return;
      }
      var e = document.createElement(n.tagName);
      if (n.tagName === 'A' && n.href) { e.href = n.href; e.target = '_top'; }
      if (n.tagName === 'IMG') {
        var s = n.currentSrc || n.src || n.getAttribute('data-src');
        if (!s || (n.naturalWidth && n.naturalWidth < 60)) return;
        e.src = s; e.alt = n.alt || ''; out.appendChild(e); return;
      }
      if (n.tagName === 'SOURCE') return;
      e.appendChild(clean(n));
      out.appendChild(e);
    });
    return out;
  }
  var meta = function (sel) { var m = document.querySelector(sel); return m && (m.content || m.textContent || '').trim(); };
  var title = meta('meta[property="og:title"]') || (document.querySelector('h1') || {}).textContent || document.title;
  var site = meta('meta[property="og:site_name"]') || location.hostname.replace(/^www\./, '');
  var author = meta('meta[name="author"]') || meta('[rel="author"]') || '';
  var body = clean(best.el);
  var words = (best.el.textContent || '').trim().split(/\s+/).length;
  var wrap = document.createElement('div');
  wrap.id = '__lumox_reader';
  var size = 19, theme = 'night';
  try {
    size = parseInt(localStorage.getItem('__lumoxReaderSize') || '19', 10) || 19;
    theme = localStorage.getItem('__lumoxReaderTheme') || 'night';
  } catch (e) {}
  var THEMES = { night: ['#09080d', '#e4e4e7', '#a1a1aa', '#c4b5fd'], sepia: ['#f4ecd8', '#3b2f22', '#7a6a55', '#8b5cf6'], day: ['#fbfbfd', '#18181b', '#71717a', '#7c3aed'] };
  wrap.innerHTML = '<style>#__lumox_reader{position:fixed;inset:0;z-index:2147483646;overflow:auto;font-family:Charter,Georgia,"Iowan Old Style",serif}' +
    '#__lumox_reader .bar{position:sticky;top:0;display:flex;gap:8px;align-items:center;justify-content:flex-end;padding:12px 18px;font:13px Inter,"Segoe UI",sans-serif}' +
    '#__lumox_reader .bar button{height:32px;min-width:32px;padding:0 12px;border-radius:999px;border:1px solid #8b5cf655;background:#8b5cf61a;color:inherit;font:600 13px Inter,"Segoe UI",sans-serif;cursor:pointer}' +
    '#__lumox_reader .bar button:hover{box-shadow:0 0 16px #8b5cf666}' +
    '#__lumox_reader article{max-width:700px;margin:0 auto;padding:12px 28px 120px;line-height:1.7}' +
    '#__lumox_reader h1.t{font:700 2.1em/1.2 Inter,"Segoe UI",sans-serif;letter-spacing:-.02em;margin:.4em 0 .3em}' +
    '#__lumox_reader .by{font:13px Inter,"Segoe UI",sans-serif;margin-bottom:2.2em;letter-spacing:.02em}' +
    '#__lumox_reader img{max-width:100%;height:auto;border-radius:12px;margin:1em 0}' +
    '#__lumox_reader pre{white-space:pre-wrap;font:.8em/1.6 "JetBrains Mono",Consolas,monospace;padding:14px 16px;border-radius:12px;background:#8881}' +
    '#__lumox_reader blockquote{margin:1.2em 0;padding:.2em 1.2em;border-left:3px solid currentColor;opacity:.85}' +
    '#__lumox_reader a{text-decoration:underline;text-underline-offset:3px}' +
    '#__lumox_reader h2,#__lumox_reader h3{font-family:Inter,"Segoe UI",sans-serif;letter-spacing:-.01em;margin-top:1.8em}</style>' +
    '<div class="bar"><button data-a="-" aria-label="Smaller text">A−</button><button data-a="+" aria-label="Larger text">A+</button>' +
    '<button data-a="night">Night</button><button data-a="sepia">Sepia</button><button data-a="day">Day</button>' +
    '<button data-a="x" aria-label="Leave reader mode">✕</button></div><article><div class="by"></div><h1 class="t"></h1><div class="body"></div></article>';
  wrap.querySelector('h1.t').textContent = (title || '').trim();
  wrap.querySelector('.by').textContent = [site, author, Math.max(1, Math.round(words / 230)) + ' min read'].filter(Boolean).join('  ·  ');
  wrap.querySelector('.body').appendChild(body);
  // The article's own headline would repeat ours.
  var first = wrap.querySelector('.body h1');
  if (first && first.textContent.trim().toLowerCase() === (title || '').trim().toLowerCase()) first.remove();
  wrap.querySelectorAll('.body h1').forEach(function (h) { h.style.fontFamily = 'Inter,"Segoe UI",sans-serif'; });
  function paint() {
    var t = THEMES[theme] || THEMES.night;
    wrap.style.background = t[0]; wrap.style.color = t[1];
    wrap.querySelector('.by').style.color = t[2];
    wrap.querySelectorAll('a').forEach(function (a) { a.style.color = t[3]; });
    wrap.querySelector('article').style.fontSize = size + 'px';
    try { localStorage.setItem('__lumoxReaderSize', size); localStorage.setItem('__lumoxReaderTheme', theme); } catch (e) {}
  }
  wrap.querySelector('.bar').addEventListener('click', function (e) {
    var a = e.target.getAttribute && e.target.getAttribute('data-a');
    if (!a) return;
    if (a === 'x') { wrap.remove(); document.documentElement.style.overflow = window.__lumoxReaderOverflow || ''; console.debug('__lumox_dt__:reader:off'); return; }
    if (a === '+') size = Math.min(30, size + 1); else if (a === '-') size = Math.max(14, size - 1); else theme = a;
    paint();
  });
  window.__lumoxReaderOverflow = document.documentElement.style.overflow;
  document.documentElement.style.overflow = 'hidden';
  (document.body || document.documentElement).appendChild(wrap);
  paint();
  wrap.tabIndex = -1; wrap.focus();
  return 'on';
})()"##;

/// Screenshot area picker: drag a box (Enter = whole view, Esc = cancel).
/// Reports `shot:[x,y,w,h,dpr]` in CSS pixels through the DevTools channel.
pub const SHOT_PICKER_JS: &str = r##"(function () {
  if (document.getElementById('__lumox_shot')) return;
  var o = document.createElement('div');
  o.id = '__lumox_shot';
  o.style.cssText = 'position:fixed;inset:0;z-index:2147483647;cursor:crosshair;background:#05050766';
  var box = document.createElement('div');
  box.style.cssText = 'position:fixed;display:none;outline:1.5px solid #a78bfa;box-shadow:0 0 0 9999px #05050788,0 0 24px #8b5cf6aa;background:transparent';
  var tag = document.createElement('div');
  tag.style.cssText = 'position:fixed;display:none;padding:3px 8px;border-radius:7px;background:#18131fee;border:1px solid #8b5cf6;color:#c4b5fd;font:11.5px "JetBrains Mono",Consolas,monospace';
  var hint = document.createElement('div');
  hint.textContent = 'Drag to capture an area  ·  Enter: whole view  ·  Esc: cancel';
  hint.style.cssText = 'position:fixed;left:50%;top:18px;transform:translateX(-50%);padding:8px 16px;border-radius:999px;background:#17132af2;border:1px solid #8b5cf666;box-shadow:0 0 24px #8b5cf655;color:#e4e4e7;font:13px Inter,"Segoe UI",sans-serif;pointer-events:none';
  o.appendChild(box); o.appendChild(tag); o.appendChild(hint);
  document.documentElement.appendChild(o);
  var start = null, rect = null;
  function done(r) {
    o.remove(); document.removeEventListener('keydown', key, true);
    if (!r) return;
    requestAnimationFrame(function () { requestAnimationFrame(function () {
      console.debug('__lumox_dt__:shot:' + JSON.stringify([r.x, r.y, r.w, r.h, window.devicePixelRatio || 1]));
    }); });
  }
  function key(e) {
    if (e.key === 'Escape') { e.preventDefault(); done(null); }
    else if (e.key === 'Enter') { e.preventDefault(); done({ x: 0, y: 0, w: innerWidth, h: innerHeight }); }
  }
  document.addEventListener('keydown', key, true);
  o.addEventListener('mousedown', function (e) { e.preventDefault(); start = { x: e.clientX, y: e.clientY }; o.style.background = 'transparent'; hint.style.display = 'none'; });
  o.addEventListener('mousemove', function (e) {
    if (!start) return;
    var x = Math.min(start.x, e.clientX), y = Math.min(start.y, e.clientY);
    var w = Math.abs(e.clientX - start.x), h = Math.abs(e.clientY - start.y);
    rect = { x: x, y: y, w: w, h: h };
    box.style.display = 'block'; box.style.left = x + 'px'; box.style.top = y + 'px'; box.style.width = w + 'px'; box.style.height = h + 'px';
    tag.style.display = 'block'; tag.textContent = Math.round(w) + ' × ' + Math.round(h);
    tag.style.left = x + 'px'; tag.style.top = (y + h + 8 > innerHeight - 24 ? y - 28 : y + h + 8) + 'px';
  });
  o.addEventListener('mouseup', function () {
    if (!start) return;
    done(rect && rect.w > 4 && rect.h > 4 ? rect : { x: 0, y: 0, w: innerWidth, h: innerHeight });
  });
  o.addEventListener('contextmenu', function (e) { e.preventDefault(); done(null); });
})();"##;
