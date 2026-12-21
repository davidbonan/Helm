# Browser UX review · Helm 4.7.0 (`26ea7ea`)

Review of the embedded macOS browser at the revision above. The After column contains proposals.
Follow-up BUX2: address focus, local file labels, narrow toolbar overflow and ⌘L implemented.
Follow-up BUX3: native link action, middle-click, tab controls and shortcuts,
address and find layout, visible keyboard selection, history, website storage
and transfer controls implemented. See `specs/browser.md` for current behavior.
P1 covers misleading navigation, loss of context and privacy; P2 covers
everyday efficiency. Paths below are relative to `src/`.

## P1 · Links and address bar

| Before | After |
|---|---|
| On a plain HTTPS anchor, macOS WebKit offers **Open Link in New Window**. Invoking it calls `createWebView` with the link URL. Helm shows that view in a foreground tab (`browser/webkit.rs:851,514`, `app/browser_sidebar.rs:419`). Favorite tiles already say **Open in New Tab** (`ui/browser_start_page.rs:700`). | Label the native action **Open Link in New Tab** using the menu locale. Preserve the foreground behavior, Copy Link, Download, Inspect and site-defined menus. Check ordinary links, linked images and `_blank`. |
| At the minimum 320 pt width (`ui/mod.rs:80`), two history buttons, padding and five actions leave about 70 pt for the address. `paint_host` reserves 124 pt before drawing text, so its text budget becomes zero (`ui/browser_panel.rs:34–49,497–505,1524–1533`). | Move secondary actions into More as space shrinks. Keep the domain and local port visible, prioritizing the registrable domain on long hosts. Test at 320, 400 and 568 pt with both history buttons enabled. |
| The displayed “host” is everything before `/`, `?` or `#` after the scheme (`browser/url.rs:51`). This can include user information. The padlock depends solely on the URL prefix (`ui/browser_panel.rs:1514`), even for an HTTPS address that failed to load. | Derive the displayed host and port from a parsed URL. Omit credentials from display and history. Show a distinct failure state for TLS errors. Check the folded bar and floating panel too. |
| Arrow keys move through all matches and Enter opens the selected index. A short panel only draws the first rows that fit (`ui/browser_panel.rs:1158–1172,1585,1623`). | Scroll the selection into view. Test eight matches with room for three: pressing ↓ four times must show the fourth URL before Enter opens it. |
| History stores complete web URLs, up to 5,000 entries. Suggestions filter favorites by project but search shared visits (`browser/library.rs:13,136,181–208`). The start page shows frequent sites; the menu has no clear-history command (`ui/browser_start_page.rs:544`, `ui/browser_panel.rs:941`). | Add searchable chronological history, delete-one and clear-all actions. Explain the shared scope before clearing. Verify deletion survives restart, removes suggestions and preserves favorites. Offer site-data cleanup separately. |

## P2 · Everyday actions

| Before | After |
|---|---|
| Page links support ⌘-click in the background and ⇧⌘-click in front. Helm has no explicit middle-button policy for links (`browser/link_click.rs:13`, `browser/webkit.rs:1008`). Tiles support middle-click; suggestions only use primary click (`ui/browser_start_page.rs:668`, `ui/browser_panel.rs:1643`). | Verify native middle-click first. Make middle-click and ⌘-click consistent across links, tiles and suggestions. Keep middle-click on a tab as Close. |
| Browser routing covers new, close, reload, zoom and find (`app/browser_sidebar.rs:1161–1207`). | Add ⌘L to select the URL, ⌘[ / ⌘] for history, and tab cycling. Test page, address, find and terminal focus separately; respect custom Helm bindings. |
| Closing discards the tab; its menu offers split, unsplit and close depending on state (`app/browser_sidebar.rs:391`, `ui/browser_panel.rs:2002`). | Reopen with ⇧⌘T per worktree, including the last closed tab. Add Duplicate and Close Others. Define whether reopening restores only the URL or also page history. |
| Back and Forward appear and disappear, moving the address field. The star inside it saves the page; a second star opens Favorites (`ui/browser_panel.rs:825,890,1401`). | Keep history controls stationary where space permits. Differentiate the favorites library icon from the save star. Give the 18 pt tab close target more room without overlapping adjacent tabs (`ui/browser_panel.rs:82,2136`). |
| Find requests a 240 pt field, then two arrows, optional “No matches” and Close inside a clipped row (`ui/browser_panel.rs:1039–1120`). | Reserve the controls first and shrink the field. Check that Close and the negative result remain readable at 320 pt. |
| Downloads are attached to a tab. Only three rows are visible and dismissal is for finished transfers (`ui/browser_downloads.rs:25,120`, `specs/browser.md` §13). | Expose cancel for running downloads and retry when safe. Check a fourth transfer, tab closure and failures. A browser-wide list needs a scope decision. |
| The address parser treats any text containing `://` as a URL (`browser/url.rs:24`). A query such as `docs https://example.org` bypasses search. | Recognize a scheme at the start of an address. Test pasted search phrases alongside localhost, IPv6 and explicit URLs. |

## Coverage and remaining checks

- `cargo test --test it ui_browser_panel`: 34 passed. `cargo test --lib browser`: 86 passed. Existing coverage includes tabs, favorites, suggestions, search, downloads, dialogs, failure pages, split, full window and floating mode.
- Standalone AppKit probe: local HTML with one HTTPS anchor in `WKWebView` with a UI delegate. Checked the target with `elementFromPoint`, captured the native menu and invoked its new-window item. The callback received `https://example.org/`. The matching Helm code and popup test cover the next step (`app/tests.rs:5694`).
- Layout findings come from source dimensions. Still check a live Helm window in both themes, keyboard-only navigation, VoiceOver, trackpad gestures, nested frames, popup login, split focus, floating mode and dialog layering. Existing manual checks BL3 and BG6 remain open.
- Per `specs/browser.md` §1, private profiles, cross-launch sessions, extensions, HTTP authentication and unsaved-form prompts are product decisions. For a development browser, prioritize site-data cleanup and protection against losing form edits when revisiting that scope.
