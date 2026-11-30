//! Built-in extensions that run inside web pages, as user scripts Servo
//! injects into every page: the pop-up blocker and neon controls.
//! (Smooth scrolling is done natively, see `smooth_scroll.rs`.)

use crate::settings::Settings;

/// Everything that decides which scripts are needed, to notice changes.
pub fn signature(s: &Settings) -> String {
    format!(
        "{}{}{}{}|{}{}|{}|{}{:?}|{}{}",
        s.block_popups,
        s.popup_level,
        s.neon_controls,
        s.offer_passwords,
        s.dark_mode,
        s.dark_off_sites,
        s.block_cookie_banners,
        s.zapper,
        s.zapped,
        s.user_scripts_on,
        serde_json::to_string(&s.user_scripts).unwrap_or_default(),
    )
}

/// The scripts for the current settings.
/// A built-in extension (or a user script) was turned off or changed: pages
/// already open keep running the old script until they reload. Turning one
/// on needs no reload (Lumox runs it in open pages right away).
pub fn needs_reload(old: &Settings, new: &Settings) -> bool {
    let script_gone = |o: &crate::settings::UserScriptEntry| {
        o.enabled
            && !new.user_scripts.iter().any(|n| {
                n.enabled
                    && n.code == o.code
                    && n.matches == o.matches
                    && n.run_at_end == o.run_at_end
            })
    };
    (old.block_popups && (!new.block_popups || old.popup_level != new.popup_level))
        || (old.neon_controls && !new.neon_controls)
        || (old.offer_passwords && !new.offer_passwords)
        || (old.dark_mode && (!new.dark_mode || old.dark_off_sites != new.dark_off_sites))
        || (old.block_cookie_banners && !new.block_cookie_banners)
        || (old.zapper && (!new.zapper || old.zapped.iter().any(|z| !new.zapped.contains(z))))
        || (old.user_scripts_on
            && (!new.user_scripts_on || old.user_scripts.iter().any(script_gone)))
}

pub fn scripts(s: &Settings) -> Vec<String> {
    // Always: uncaught errors for DevTools, and the camera / microphone prompt.
    let mut out = vec![
        crate::devtools::ERROR_REPORTER.to_string(),
        MEDIA_GATE.to_string(),
        ADOPTED_SHEETS.to_string(),
        ICE_SERVERS.to_string(),
    ];
    if s.block_popups {
        out.push(POPUPS.replace("__LEVEL__", &s.popup_level.min(1).to_string()));
    }
    if s.neon_controls {
        out.push(NEON_CONTROLS.to_string());
    }
    if s.offer_passwords && crate::storage::mode() == crate::storage::Mode::Normal {
        out.push(PASSWORD_CAPTURE.to_string());
    }
    if s.dark_mode {
        let off: Vec<String> = s
            .dark_off_sites
            .split([',', ' ', ';', '\n'])
            .map(|h| h.trim().trim_start_matches("www.").to_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        out.push(DARK_MODE.replace(
            "__OFF__",
            &serde_json::to_string(&off).unwrap_or("[]".into()),
        ));
    }
    if s.block_cookie_banners {
        out.push(COOKIE_BANNERS.to_string());
    }
    if s.zapper && !s.zapped.is_empty() {
        let mut map: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
        for (host, sel) in &s.zapped {
            map.entry(host.as_str()).or_default().push(sel.as_str());
        }
        out.push(ZAPPED.replace(
            "__MAP__",
            &serde_json::to_string(&map).unwrap_or("{}".into()),
        ));
    }
    if s.user_scripts_on {
        for script in s
            .user_scripts
            .iter()
            .filter(|u| u.enabled && !u.code.trim().is_empty())
        {
            out.push(user_script(script));
        }
    }
    out
}

/// Wrap a user script: run only on matching addresses, at start or when the
/// document is ready, with small Greasemonkey helpers (GM_addStyle, GM_setValue,
/// GM_getValue, GM_info) and errors kept to the console.
fn user_script(u: &crate::settings::UserScriptEntry) -> String {
    let patterns: Vec<String> = u
        .matches
        .split([',', '\n'])
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    let name = serde_json::to_string(&u.name).unwrap_or("\"\"".into());
    format!(
        r#"(function(){{var P={pats},N={name};
function rx(p){{if(p==='*'||p==='<all_urls>')return /.*/;if(!/[\/*]/.test(p))p='*://*.'+p.replace(/^\*\./,'')+'/*';
return new RegExp('^'+p.replace(/[.+?^${{}}()|[\]\\]/g,'\\$&').replace(/\*/g,'.*')+'$');}}
var u=location.href,ok=P.length===0||P.some(function(p){{try{{var r=rx(p);return r.test(u)||r.test(u.replace('://','://www.'));}}catch(e){{return false;}}}});
if(!ok||window['__lumoxUS'+N])return;window['__lumoxUS'+N]=1;
var GM_info={{script:{{name:N}},scriptHandler:'Lumox'}};
function GM_addStyle(css){{var s=document.createElement('style');s.textContent=css;(document.head||document.documentElement).appendChild(s);return s;}}
function GM_setValue(k,v){{try{{localStorage.setItem('__lumoxgm_'+N+k,JSON.stringify(v));}}catch(e){{}}}}
function GM_getValue(k,d){{try{{var v=localStorage.getItem('__lumoxgm_'+N+k);return v===null?d:JSON.parse(v);}}catch(e){{return d;}}}}
var unsafeWindow=window;
function run(){{try{{
{code}
}}catch(e){{console.error('[Lumox user script '+N+']',e);}}}}
{start}}})();"#,
        pats = serde_json::to_string(&patterns).unwrap_or("[]".into()),
        name = name,
        code = u.code,
        start = if u.run_at_end {
            "if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',run);else run();"
        } else {
            "run();"
        },
    )
}

/// Dark mode for every site: pages that are light get a dark palette (dark
/// surfaces, light text, violet links); pages that are already dark, and sites
/// on the off list, are left alone. Pictures and video keep their colours.
const DARK_MODE: &str = r#"(function () {
  if (window.__lumoxDark) return;
  window.__lumoxDark = true;
  var OFF = __OFF__, host = location.hostname.replace(/^www\./, '');
  if (OFF.some(function (h) { return host === h || host.slice(-h.length - 1) === '.' + h; })) return;
  function lum(c) {
    var m = c && c.match(/rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?/);
    if (!m || (m[4] !== undefined && +m[4] < 0.1)) return null;
    return (0.2126 * m[1] + 0.7152 * m[2] + 0.0722 * m[3]) / 255;
  }
  function apply() {
    if (!document.body || document.getElementById('__lumox_dark')) return;
    var bg = lum(getComputedStyle(document.body).backgroundColor);
    if (bg === null) bg = lum(getComputedStyle(document.documentElement).backgroundColor);
    if (bg !== null && bg < 0.35) return;           // already dark
    var s = document.createElement('style');
    s.id = '__lumox_dark';
    s.textContent =
      'html,body{background:#0b0b10!important;color:#e4e4e7!important}' +
      'body *:not(img):not(video):not(canvas):not(svg):not(svg *):not(picture):not(iframe){' +
      'background-color:transparent!important;color:inherit!important;border-color:#ffffff1f!important;' +
      'text-shadow:none!important;box-shadow:none!important}' +
      'header,nav,aside,footer,dialog,[role=dialog],[role=menu],table,pre,code,blockquote{background-color:#12111a!important}' +
      'input,textarea,select,button{background-color:#16151f!important;color:#e4e4e7!important;border:1px solid #ffffff26!important}' +
      'a,a *{color:#a78bfa!important}a:visited,a:visited *{color:#c4b5fd!important}' +
      'mark{background:#8b5cf655!important}';
    (document.head || document.documentElement).appendChild(s);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', apply); else apply();
})();"#;

/// Cookie banners: click "reject" / "only necessary" where a known consent
/// tool or a clear button offers it, then hide what's left of the banner.
const COOKIE_BANNERS: &str = r#"(function () {
  if (window.__lumoxCookies) return;
  window.__lumoxCookies = true;
  var REJECT = ['#onetrust-reject-all-handler', '#CybotCookiebotDialogBodyButtonDecline',
    '#didomi-notice-disagree-button', '.qc-cmp2-summary-buttons button[mode=secondary]',
    '#truste-consent-required', '.osano-cm-denyAll', '[data-testid=uc-deny-all-button]',
    '.cky-btn-reject', '#cmplz-cookiebanner-container .cmplz-deny', '.fc-cta-do-not-consent',
    '.sp_choice_type_REJECT_ALL', '#cookie-law-info-bar #wt-cli-reject-btn'];
  var HIDE = '#onetrust-banner-sdk,#onetrust-consent-sdk,#CybotCookiebotDialog,#didomi-host,' +
    '.qc-cmp2-container,#truste-consent-track,.osano-cm-window,#usercentrics-root,.cky-consent-container,' +
    '#cmplz-cookiebanner-container,.fc-consent-root,.cc-window,.cookie-banner,#cookie-banner,' +
    '#cookieConsent,.cookie-consent,#cookie-notice,.cookie-notice,#gdpr-cookie-message,[id^=sp_message_container]';
  var WORDS = /^\s*(reject all|reject|decline|decline all|refuse|refuse all|deny|only necessary|necessary only|use necessary cookies only|continue without accepting)\s*$/i;
  var done = false;
  function report() { if (!done) { done = true; new Image().src = 'https://lumox.internal/cookie?t=' + Date.now(); } }
  function tryReject() {
    for (var i = 0; i < REJECT.length; i++) {
      var b = document.querySelector(REJECT[i]);
      if (b && b.offsetParent !== null) { b.click(); report(); return true; }
    }
    var boxes = document.querySelectorAll('[id*=cookie i],[class*=cookie i],[id*=consent i],[class*=consent i],[id*=gdpr i],[aria-label*=cookie i]');
    for (var j = 0; j < boxes.length; j++) {
      var btns = boxes[j].querySelectorAll('button,a,[role=button]');
      for (var k = 0; k < btns.length; k++) {
        if (WORDS.test(btns[k].textContent || '')) { btns[k].click(); report(); return true; }
      }
    }
    return false;
  }
  function hide() {
    if (document.getElementById('__lumox_cookies')) return;
    var s = document.createElement('style');
    s.id = '__lumox_cookies';
    s.textContent = HIDE + '{display:none!important}html,body{overflow:auto!important}';
    (document.head || document.documentElement).appendChild(s);
    if (document.querySelector(HIDE)) report();
  }
  var tries = 0;
  function tick() { tries++; if (!tryReject() && tries < 12) setTimeout(tick, 700); else setTimeout(hide, 400); }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', tick); else tick();
})();"#;

/// Elements hidden with the element zapper, per site.
const ZAPPED: &str = r#"(function () {
  var Z = __MAP__, host = location.hostname.replace(/^www\./, ''), sels = [];
  Object.keys(Z).forEach(function (h) { if (host === h || host.slice(-h.length - 1) === '.' + h) sels = sels.concat(Z[h]); });
  if (!sels.length) return;
  function add() {
    if (document.getElementById('__lumox_zapped')) return;
    var s = document.createElement('style');
    s.id = '__lumox_zapped';
    s.textContent = sels.map(function (x) { return x + '{display:none!important}'; }).join('\n');
    (document.head || document.documentElement).appendChild(s);
  }
  if (document.head) add(); else document.addEventListener('DOMContentLoaded', add);
})();"#;

/// Sign-in forms: when one is sent, keep its username and password in the
/// page and tell Lumox (the request carries nothing; Lumox reads the page).
const PASSWORD_CAPTURE: &str = r#"(function () {
  if (window.__lumoxPw) return;
  window.__lumoxPw = true;
  function grab(scope) {
    scope = scope || document;
    var pw = scope.querySelector ? scope.querySelector('input[type=password]') : null;
    if (!pw || !pw.value) return;
    var inputs = Array.prototype.slice.call(scope.querySelectorAll('input'));
    var user = '';
    for (var i = inputs.indexOf(pw) - 1; i >= 0; i--) {
      var t = (inputs[i].type || 'text').toLowerCase();
      if ((t === 'text' || t === 'email' || t === 'tel') && inputs[i].value) { user = inputs[i].value; break; }
    }
    window.__lumoxPending = JSON.stringify({ site: location.hostname, user: user, pass: pw.value });
    new Image().src = 'https://lumox.internal/pw?t=' + Date.now();
  }
  document.addEventListener('submit', function (e) { grab(e.target); }, true);
  document.addEventListener('click', function (e) {
    var b = e.target && e.target.closest && e.target.closest('button, input[type=submit]');
    if (b) grab(b.form || b.closest('form') || document);
  }, true);
  document.addEventListener('keydown', function (e) {
    if (e.key === 'Enter' && e.target && e.target.type === 'password') grab(e.target.form || document);
  }, true);
})();"#;

/// Pop-up blocker. Standard: `window.open` only works within a second of a
/// real click or key press. Strict: scripts can't open windows at all.
const POPUPS: &str = r#"(function () {
  if (window.__lumoxPopups) return;
  window.__lumoxPopups = true;
  var level = __LEVEL__;
  var lastGesture = 0;
  ['click', 'mousedown', 'pointerdown', 'keydown', 'touchend'].forEach(function (type) {
    window.addEventListener(type, function (e) {
      if (e.isTrusted !== false) lastGesture = Date.now();
    }, true);
  });
  var realOpen = window.open;
  window.open = function () {
    if (level === 1 || Date.now() - lastGesture > 1000) {
      console.warn('Lumox blocked a pop-up' + (arguments[0] ? ': ' + arguments[0] : ''));
      return null;
    }
    return realOpen.apply(window, arguments);
  };
})();"#;

/// Neon controls: on pages with no styling of their own, give buttons,
/// fields, checkboxes, selects and sliders the liquid-glass look.
const NEON_CONTROLS: &str = r#"(function () {
  if (window.__lumoxNeon) return;
  window.__lumoxNeon = true;
  function apply() {
    var styled = document.querySelector('link[rel~="stylesheet"], style') ||
      document.querySelectorAll('[style]').length > 3;
    if (styled || !document.head) return;
    var css = [
      'button, input[type=button], input[type=submit], input[type=reset] {',
      '  background: #0a0a0d; color: #f4f4f5; border: 1px solid #8b5cf6; border-radius: 999px;',
      '  padding: 6px 16px; font: 500 13px system-ui, sans-serif; cursor: pointer;',
      '  box-shadow: 0 0 14px #8b5cf655, inset 0 1px 0 #ffffff22; }',
      'button:hover, input[type=button]:hover, input[type=submit]:hover {',
      '  border-color: #22d3ee; box-shadow: 0 0 18px #22d3ee66, inset 0 1px 0 #ffffff33; }',
      'input:not([type]), input[type=text], input[type=search], input[type=email], input[type=url],',
      'input[type=password], input[type=number], input[type=tel], textarea, select {',
      '  background: #0a0a0d; color: #f4f4f5; border: 1px solid #ffffff26; border-radius: 12px;',
      '  padding: 7px 12px; font: 14px system-ui, sans-serif; outline: none; }',
      'input:focus, textarea:focus, select:focus {',
      '  border-color: #8b5cf6; box-shadow: 0 0 0 1px #8b5cf6, 0 0 16px #8b5cf655; }',
      'input[type=checkbox], input[type=radio] { accent-color: #8b5cf6; }',
      'input[type=range] { accent-color: #22d3ee; }',
      'progress, meter { accent-color: #8b5cf6; }'
    ].join('\n');
    var style = document.createElement('style');
    style.setAttribute('data-lumox', 'neon-controls');
    style.textContent = css;
    document.head.appendChild(style);
    scrollbar();
  }
  // Lumox's neon scrollbar: a slim gradient capsule on the right that glows
  // while the page scrolls or the pointer is near it, and can be dragged.
  function scrollbar() {
    if (!document.body || document.getElementById('__lumox_sb')) return;
    var track = document.createElement('div');
    track.id = '__lumox_sb';
    track.style.cssText = 'position:fixed;top:4px;right:2px;bottom:4px;width:12px;z-index:2147483647;';
    var thumb = document.createElement('div');
    thumb.style.cssText = 'position:absolute;right:2px;width:4px;border-radius:999px;opacity:.45;' +
      'background:linear-gradient(180deg,#22d3ee,#8b5cf6,#ec4899);' +
      'box-shadow:0 0 10px #8b5cf666;transition:width .25s,opacity .35s,box-shadow .25s;';
    track.appendChild(thumb);
    document.body.appendChild(track);
    var root = document.scrollingElement || document.documentElement;
    var idle = 0, dragging = false, startY = 0, startTop = 0;
    function lit(on) {
      thumb.style.opacity = on ? '1' : '.45';
      thumb.style.width = on ? '6px' : '4px';
      thumb.style.boxShadow = on ? '0 0 14px #8b5cf6, 0 0 28px #22d3ee66' : '0 0 10px #8b5cf666';
    }
    function layout() {
      var view = window.innerHeight, full = root.scrollHeight;
      // Nothing over a fullscreen video or game.
      if (document.fullscreenElement || full <= view + 1) { track.style.display = 'none'; return; }
      track.style.display = 'block';
      var h = track.clientHeight;
      var th = Math.max(36, view / full * h);
      var top = root.scrollTop / (full - view) * (h - th);
      thumb.style.height = th + 'px';
      thumb.style.top = top + 'px';
    }
    window.addEventListener('scroll', function () {
      layout(); lit(true);
      clearTimeout(idle);
      idle = setTimeout(function () { if (!dragging) lit(false); }, 900);
    }, { passive: true });
    window.addEventListener('resize', layout);
    document.addEventListener('fullscreenchange', layout);
    track.addEventListener('mouseenter', function () { lit(true); });
    track.addEventListener('mouseleave', function () { if (!dragging) lit(false); });
    track.addEventListener('mousedown', function (e) {
      e.preventDefault();
      var rect = thumb.getBoundingClientRect();
      if (e.clientY < rect.top || e.clientY > rect.bottom) {
        var h = track.clientHeight, th = thumb.offsetHeight;
        var f = (e.clientY - track.getBoundingClientRect().top - th / 2) / Math.max(1, h - th);
        root.scrollTop = f * (root.scrollHeight - window.innerHeight);
      }
      dragging = true; startY = e.clientY; startTop = root.scrollTop;
    });
    window.addEventListener('mousemove', function (e) {
      if (!dragging) return;
      var h = track.clientHeight, th = thumb.offsetHeight;
      var ratio = (root.scrollHeight - window.innerHeight) / Math.max(1, h - th);
      root.scrollTop = startTop + (e.clientY - startY) * ratio;
    });
    window.addEventListener('mouseup', function () { if (dragging) { dragging = false; lit(false); } });
    layout();
    setInterval(layout, 1000);
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', apply);
  } else {
    apply();
  }
})();"#;

/// Camera and microphone: Servo starts capturing without asking, so Lumox
/// wraps getUserMedia to ask first (once per site, remembered like other
/// permissions). The answer comes back through `window.__lumoxPermAnswer`.
const MEDIA_GATE: &str = r#"(function () {
  if (window.__lumoxMediaGate || !navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) return;
  window.__lumoxMediaGate = true;
  var md = navigator.mediaDevices, original = md.getUserMedia.bind(md), next = 0, waiting = {};
  window.__lumoxPermAnswer = function (id, allowed) {
    var w = waiting[id];
    if (!w) return;
    delete waiting[id];
    w(allowed);
  };
  md.getUserMedia = function (c) {
    c = c || {};
    var wants = [];
    if (c.video) wants.push('camera');
    if (c.audio) wants.push('microphone');
    if (!wants.length) return original(c);
    var id = ++next;
    return new Promise(function (resolve, reject) {
      waiting[id] = function (allowed) {
        if (allowed) original(c).then(resolve, reject);
        else reject(new DOMException('Permission denied', 'NotAllowedError'));
      };
      console.debug('__lumox_dt__:perm:' + id + ':' + wants.join(','));
    });
  };
})();"#;

/// Servo 0.8 has no constructable stylesheets, so scripts that set
/// `document.adoptedStyleSheets` (GitHub, Lit components) throw. This shims
/// `new CSSStyleSheet()` + `replaceSync` and mirrors adopted sheets into
/// `<style>` elements.
const ADOPTED_SHEETS: &str = r#"(function () {
  if (window.__lumoxAdopted) return;
  window.__lumoxAdopted = true;
  try { if ('adoptedStyleSheets' in Document.prototype) return; } catch (e) { return; }
  var Native = window.CSSStyleSheet, works = false;
  try { new Native(); works = true; } catch (e) {}
  function Sheet() {
    if (works) { var n = new Native(); n.__lumoxText = ''; return n; }
    this.__lumoxText = ''; this.cssRules = [];
  }
  if (!works) Sheet.prototype = Object.create(Native ? Native.prototype : Object.prototype);
  var P = works ? Native.prototype : Sheet.prototype;
  P.replaceSync = function (t) { this.__lumoxText = String(t); refresh(this); };
  P.replace = function (t) { this.replaceSync(t); return Promise.resolve(this); };
  if (!works) window.CSSStyleSheet = Sheet;
  var hosts = [];
  function refresh(sheet) {
    hosts.forEach(function (h) {
      if ((h.__lumoxSheets || []).indexOf(sheet) >= 0) render(h);
    });
  }
  function render(host) {
    var root = host === document ? document.head || document.documentElement : host;
    (host.__lumoxStyles || []).forEach(function (s) { s.remove(); });
    host.__lumoxStyles = (host.__lumoxSheets || []).map(function (sh) {
      var el = document.createElement('style');
      el.setAttribute('data-lumox-adopted', '');
      el.textContent = sh.__lumoxText || '';
      root.appendChild(el);
      return el;
    });
  }
  function define(proto) {
    if (!proto) return;
    Object.defineProperty(proto, 'adoptedStyleSheets', {
      configurable: true,
      get: function () { return this.__lumoxSheets || (this.__lumoxSheets = []); },
      set: function (v) {
        this.__lumoxSheets = Array.prototype.slice.call(v || []);
        if (hosts.indexOf(this) < 0) hosts.push(this);
        render(this);
      }
    });
  }
  define(Document.prototype);
  define(window.ShadowRoot && ShadowRoot.prototype);
})();"#;

/// Servo hands WebRTC's ICE servers to GStreamer as written, but GStreamer
/// only accepts `stun://host:port` and `turn://user:pass@host:port`, so
/// standard `stun:host:port` / `turn:host?transport=tcp` entries were
/// dropped ("has no host") and calls only connected on the same network.
const ICE_SERVERS: &str = r#"(function () {
  var Native = window.RTCPeerConnection;
  if (!Native || Native.__lumoxIce) return;
  function fix(url, user, pass) {
    var m = /^(stuns?|turns?):(\/\/)?(?:[^@\/]*@)?([^?\/]+?)(?::(\d+))?(\?.*)?$/i.exec(String(url).trim());
    if (!m) return url;
    var scheme = m[1].toLowerCase(), host = m[3], tls = /s$/.test(scheme);
    var port = m[4] || (tls ? '5349' : '3478'), query = m[5] || '';
    if (scheme.indexOf('turn') === 0) {
      var auth = user ? encodeURIComponent(user) + ':' + encodeURIComponent(pass || '') + '@' : '';
      return scheme + '://' + auth + host + ':' + port + query;
    }
    return scheme + '://' + host + ':' + port;
  }
  function config(c) {
    if (!c || !c.iceServers) return c;
    var out = {}; for (var k in c) out[k] = c[k];
    out.iceServers = c.iceServers.map(function (s) {
      var urls = s.urls !== undefined ? s.urls : s.url;
      var list = (Array.isArray(urls) ? urls : [urls]).filter(Boolean).map(function (u) { return fix(u, s.username, s.credential); });
      var copy = {}; for (var k in s) copy[k] = s[k];
      copy.urls = list; delete copy.url;
      return copy;
    });
    return out;
  }
  function Wrapped(c, extra) { return extra === undefined ? new Native(config(c)) : new Native(config(c), extra); }
  Wrapped.prototype = Native.prototype;
  Object.setPrototypeOf(Wrapped, Native);
  Wrapped.__lumoxIce = true;
  if (Native.prototype.setConfiguration) {
    var set = Native.prototype.setConfiguration;
    Native.prototype.setConfiguration = function (c) { return set.call(this, config(c)); };
  }
  window.RTCPeerConnection = Wrapped;
  if (window.webkitRTCPeerConnection) window.webkitRTCPeerConnection = Wrapped;
})();"#;
