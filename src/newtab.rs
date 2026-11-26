//! The Lumox new-tab page, served as a `data:` URL so it needs no files on disk.

use url::Url;

const NEW_TAB_HTML: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>New Tab</title>
<style>
  html,body{margin:0;height:100%;background:#000;color:#e4e4e7;font-family:system-ui,'Segoe UI',sans-serif}
  body{display:flex;align-items:center;justify-content:center;overflow:hidden}
  .glow{position:fixed;left:50%;top:22%;width:760px;height:300px;transform:translateX(-50%);
        border-radius:50%;background:radial-gradient(closest-side,#7c3aed33,#2563eb1f 55%,transparent);filter:blur(30px)}
  main{position:relative;width:min(720px,90vw);display:flex;flex-direction:column;align-items:center;gap:36px}
  h1{margin:0;font-size:44px;font-weight:600;letter-spacing:-.03em;color:#fafafa}
  .sub{margin-top:10px;font:12px ui-monospace,Consolas,monospace;letter-spacing:.18em;text-transform:uppercase;color:#8b8b95;text-align:center}
  form{width:100%;padding:1.5px;border-radius:999px;
       background:linear-gradient(90deg,#8b5cf6,#3b82f6,#22d3ee,#34d399,#f59e0b,#ec4899);
       box-shadow:0 0 28px #8b5cf666,0 0 60px #22d3ee33}
  .in{display:flex;align-items:center;gap:12px;height:58px;padding:0 10px 0 24px;border-radius:999px;background:#0b0b0f}
  input{flex:1;background:transparent;border:0;outline:none;color:#fafafa;font-size:16px}
  button{width:40px;height:40px;border-radius:999px;border:0;background:#fafafa;color:#000;font-size:18px;cursor:pointer}
</style></head>
<body><div class="glow"></div>
<main>
  <div><h1>Lumox</h1><div class="sub">Rendered by Servo · built in Rust</div></div>
  <form action="https://duckduckgo.com/" method="get">
    <div class="in"><input name="q" placeholder="Search the web" autofocus><button aria-label="Search">↑</button></div>
  </form>
</main></body></html>"#;

pub fn new_tab_url() -> Url {
    Url::parse(&format!(
        "data:text/html;charset=utf-8,{}",
        percent_encode(NEW_TAB_HTML)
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
    let mut search = Url::parse("https://duckduckgo.com/").unwrap();
    search.query_pairs_mut().append_pair("q", text);
    search
}
