# Lumox privacy policy

Effective: December 2, 2026

Lumox is a web browser for Windows. This policy explains what Lumox stores,
what it sends over the internet on its own, and what it never does.

**In short: Lumox has no accounts, no analytics and no telemetry. The Lumox
developers do not receive any information about you or your browsing.**

## What Lumox stores on your PC

Everything Lumox keeps stays on your computer, in
`%LOCALAPPDATA%\Lumox` (each extra profile has its own folder under
`profiles\`):

- Browsing history, bookmarks, settings, open tabs (to restore them),
  downloads list, per-site zoom and permission answers, new-tab shortcuts and
  user scripts.
- Cookies, site storage and the web cache that websites use.
- Saved passwords and payment cards, in `passwords.vault`, encrypted with
  your Windows account (Windows DPAPI). Filling a card can ask for Windows
  Hello.
- Sign-in cookies (the cookie vault, `cookies.vault`), so you stay signed in
  between restarts, encrypted the same way. Settings › You and sync can turn
  it off or delete it.
- With a profile PIN, `lock.json`: the profile key wrapped by your PIN and by
  your recovery password (Argon2id and AES-256-GCM), and, if you set up an
  authenticator app, its secret and a copy of the key encrypted with your
  Windows account. Both vaults are then encrypted with the profile key too,
  and so are the history, bookmarks, open tabs, downloads list and the
  settings that name sites (`private.json`: site permissions and zoom, new-tab
  shortcuts, user scripts and the like). Without a PIN these stay plain JSON.
- Error logs (`lumox.log`, `servo.log`, `gst.log`) only if you turn on
  Settings › About › Error logging, and `crash.log` when Lumox crashes (each
  in the profile's own folder; error logs aren't encrypted, even with a PIN). They
  can contain the addresses of pages you visited. They are never sent
  anywhere; you choose whether to share them, for example in a bug report.

Private windows keep no history, cookies or site data after they close.
They belong to the profile they were opened from (its bookmarks, its PIN).
Guest windows start empty and are deleted when they close.

You can delete this data at any time: Settings › Privacy and security
(clear browsing data), the Cleaner in the sidebar, or by removing the Lumox
folder. The uninstaller can remove it too.

## What Lumox sends on its own

Apart from the websites you visit, Lumox only connects to these services,
and only for the reason given. None of them receives anything from Lumox
other than what the request itself needs (as with any connection, they see
your IP address).

| When | Where | What is sent |
| --- | --- | --- |
| Update check (on start, if Settings › System › Check for updates is on, or when you press Check now) | GitHub (`api.github.com`, `github.com`) | A request for the list of Lumox releases; the installer download if you choose to update |
| Search suggestions (if on, while you type in the address bar or new-tab search) | Your chosen search engine (DuckDuckGo, Google, Bing or Brave) | What you have typed so far |
| Searching | Your chosen search engine | Your search |
| Ad and tracker blocking lists | `easylist.to`, `easylist-downloads.adblockplus.org` and the other list addresses shown in Shields | A request for the list file |
| Site icons for new-tab shortcuts | The site of the shortcut | A request for its icon |
| Certificate check (after an https page loads, and in padlock › Certificate) | The same website | A secure connection that reads its certificate; nothing else is sent |
| Installing a user script from an address | The address you gave | A request for the script |
| Location (only for sites you allow) | Windows Location service | Handled by Windows under its own settings |

Lumox does not sell, share or rent any data, and has no advertising.

## Websites you visit

Websites you open receive what any browser sends them (your IP address,
browser name and version, language, and anything you enter). They have their
own privacy policies. Lumox's Shields block many ads, trackers and cookie
banners, but no blocker catches everything.

## Children

Lumox does not collect personal information from anyone, including
children.

## Changes

If this policy changes, the new version ships with Lumox and is published in
the Lumox repository with a new effective date.

## Contact

Questions or concerns: open an issue at
<https://github.com/RedDot-3ND7355/Lumox/issues>.
