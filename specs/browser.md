# Browser — the browser sidebar

Spec for the **browser sidebar**: a resizable web page on the right of the
terminals, to preview the worktree's dev server next to them.

## 1. Scope

| In v1 | Out of v1 |
|-------|-----------|
| A **browser toggle** in the title bar (and `⌘⇧B`) shows a resizable sidebar between the terminals and the git sidebar | More than two pages side by side, a separate macOS window |
| **Picture in Picture**: the browser detached into a floating panel over the window (§11) | A separate macOS window, floating over other apps |
| Native engine view (WebKit) over the sidebar, real input, IME, cursor, scroll | Chromium engine (CEF) — the engine port keeps it a drop-in (§2) |
| Full window (§15) and two tabs side by side (§16), neither kept across launches | Split in Picture in Picture, a split of more than two |
| The worktree's color around the browser; toolbar: back, forward, address, reload/stop, More (Picture in Picture, Full window, Find in page, page zoom, viewport width, Web Inspector, Open in Chrome, Copy URL) | Device emulation beyond the width, a downloads list beyond the tab's shelf |
| Tabs per worktree: a tab row above the page, always visible, reordered by dragging; `target="_blank"` and `window.open` in a new tab | A tab dragged out to its own browser |
| Page dialogs (`alert`, `confirm`, `prompt`) on a card, file inputs on the open panel, downloads into Downloads, a failure page (§12–14) | HTTP authentication, a bypass of certificate errors, `beforeunload` prompts |
| Default URL: the server the Run strip printed, else `localhost:$PORT` | Following the server after the first load, element picker, agent bridge |
| One persistent profile shared by every worktree (cookies, storage survive restarts) | Per-worktree profiles, private mode |
| Helm's `Cmd` shortcuts keep working while the page has focus | Tabs persisted across launches (terminals are not either) |
| A start page: one search, the sites visited most, every favorite under its folder's name; a star in the address; local pages per project, the rest shared; one group per imported folder; rename, remove | Editing folders, moving favorites, sync |
| Site icons (favicons) on tabs, cards and suggestions, Chrome's own brought by its import | Safari's icon cache |
| History of visited pages, suggestions while typing, the typed words searched last | Search-engine suggestions |
| Import from Chrome or Safari: favorites, history, cookies | Passwords, extensions, open tabs |

## 2. Engine

- The page is a **native view** (macOS `WKWebView`) added over the window's content
  view and moved onto the sidebar's page area every frame. Rendering, text input, IME,
  cursor shapes, scroll physics and context menus are the engine's own. Helm
  relabels WebKit's new-window link action in English and French to describe
  the foreground tab it opens.
- Helm talks to it through a small **port** (`browser::WebEngine` opens a
  `browser::WebView`: place, load, navigate, page state, focus, inspector). WebKit is
  the one adapter; a CEF adapter implements the same port without touching the sidebar.
- Profile: the engine's default persistent data store, shared by every worktree.
- `target="_blank"` links and `window.open` open **a new tab**, shown right after
  the opener's, its page made by WebKit on the opener's configuration (`window.opener`
  kept for `window.open`, popup logins work). A page calling `window.close()`
  closes its tab (the last one hides the sidebar, §4).
- A web link `Cmd`-clicked or middle-clicked opens in **a new tab** right after its page's, in the
  background; `Cmd+Shift`-clicked, the new tab is shown.
- `<input type="file">` opens the system open panel as a sheet on the window
  (multiple selection and folders as the input allows); cancelled ⇒ nothing chosen.
- No engine (headless tests): the sidebar draws its toolbar and an empty page area.

## 3. Sidebar

- A **globe toggle** in the title bar, left of the git sidebar's toggle (accent
  while shown), and **Toggle browser sidebar** (`⌘⇧B`) show or hide the browser
  sidebar. Both can stay open with the git sidebar: the browser sits between the
  terminals and it, the files sidebar ([`files.md`](files.md) §2) between the
  terminals and the browser. Hidden, with the git sidebar, in the Agents and PR modes, and
  while no worktree is active.
- Resizable from the ground on its left, never over the page, 320 pt at least, the terminals keeping 280 pt; its
  width is kept across launches (560 pt by default).
- Each **worktree has its own browser** (tabs, pages) and **its own toggle**: the
  toggle and `⌘⇧B` show or hide the active worktree's sidebar only, kept per
  worktree across launches. The first time its sidebar shows, it opens on the
  worktree's default URL (§5). Switching worktree shows the other's, or none if
  it is hidden there; a worktree leaving the workspace drops its browser.
- Opening the sidebar gives its page the keyboard (the URL field on the start
  page).
- A URL Cmd+clicked in a terminal ([`terminal.md`](terminal.md) §12) opens in a
  new tab of its worktree's browser, shown; the sidebar opens if hidden, and a
  browser not yet opened starts on that URL instead of the default one.

## 4. Panel

- **Worktree color**: each worktree has a **hue** out of 8, drawn from its folder
  name and distinct within its project (past 8 worktrees, hues repeat). Its dark
  shade fills the panel as a frame, 6 pt around the page, under the tab row and
  the start page; its light shade fills the toolbar, the shown tab and the picked
  suggestion; the start page's card is the dark shade, darkened. The workspace sidebar does not show it: a worktree's row wears its
  project's hue ([`worktrees.md`](worktrees.md) §1). Light and dark themes look the same.
- **Tab row** (42 pt, on the frame, always visible): **Home** (house icon) ·
  the tabs · **New tab** (`+`).
  - A worktree's browser holds one or more tabs, each its own page (own view,
    history, scroll, toolbar fold), a lone one included. A tab: the site's icon
    (§10; else a letter on a color, or a globe while it has no page; a spinner
    while its page loads) and the elided title, white on the frame. The shown tab
    is a folder tab in the color of the card under it (the toolbar's, or the start
    page's), its foot flaring into it.
  - A tab is as wide as its title asks, 170 pt at most, the same shown, hovered or
    not: the room of its `×` is always kept. Short of room, the widest
    shrink first; under 80 pt each, the others keep their icon only (34 pt) and
    the shown one its title. Tabs that still do not fit scroll sideways, the
    shown one kept in view.
  - A click on a tab shows its page, leaving the start page, the page taking the
    keyboard; hover lights it. Its `×` (titled tabs, on hover) or a middle click
    closes it. Closing the shown tab shows the next one, else the previous.
    Closing the last tab (its `×`, a middle click or `Cmd+W`, §6) hides the
    sidebar and drops its page: the next opening shows a tab on the start page.
  - A tab dragged along the row moves: a line marks the gap it would land in, on
    the pointer's side of the tab under it; released, it lands there. The shown
    tab stays shown.
  - **New tab** (`+`): a tab after the shown one, on the start page with its
    search focused.
  - **No tab open**: a lone tab without a page is not drawn. **Home** is the folder
    tab, `+` and `Cmd+T` give its search the keyboard, no second blank tab.
  - Tab context menu: Duplicate Tab opens the URL next to its source.
    Close Other Tabs keeps the clicked tab. Reopen Closed Tab restores the URL
    of a closed HTTP(S) or local file tab (25 per worktree, current session).
  - **Home**: shows the start page (§7) over the tab's page, and is the folder tab
    meanwhile, no other one shown; a second click shows the page again.
- **Page card**: under the tab row, 12 pt corners: the toolbar, the find bar while
  open, the page.
- **Toolbar** (42 pt): back · forward (dimmed while they lead nowhere) · the
  **address** · **reload** · **More** (`⋯`).
  - **Address**: a white field filling the row. At rest: a small lock (loaded
    HTTPS, WebKit reports only secure content), warning on load failure or globe
    icon, the page's host at the left (file name for `file://`, also when
    folded), the **star** at the right, filled when the page is a favorite, a
    click adding or removing it (§7). A click edits the full URL, selected,
    ringed in the hue; `Enter` opens the first suggestion for typed words (§8),
    else loads the typed address (scheme kept; a local host or IP gets
    `http://`, a host with a dot or a port `https://`) and gives the page focus;
    `Esc` restores the page URL. While loading, a glow fills the field from the
    left: it eases toward WebKit's progress, creeps on while it stalls, runs to
    full then fades out.
  - **Reload** turns to stop while loading, `Shift`-click reloads bypassing the
    cache.
  - **Fold**: once the page scrolls down past its top 16 pt (8 pt of travel), the
    toolbar folds to 24 pt in 0.18 s, the tab row staying: only the page's host,
    small and centered. 30 pt of upward travel, back near the top, a pointer moving
    over it, or a click (which edits the URL) unfolds it; a new page starts
    unfolded. Read from a script WebKit injects in each page (`window.scrollY`):
    a page scrolling an inner container never folds it.
  - **More** (`⋯`, at the right of the tab row on the start page): **Picture in
    Picture** (§11) and **Full window** (§15), History and Website Data (§8), on the start page
    **Import from Chrome** and **Import from Safari** (§9), and
    the following page actions, disabled while there is no page:
    - **Find in Page** `⌘F`: opens the find bar.
    - **Zoom** `−` · percent · `+`: the page's zoom, per tab, in Safari's steps
      (50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300 %); a click on
      the percent resets it.
    - **Viewport** Desktop · Tablet · Mobile: the page keeps the sidebar's width,
      or 768 pt, or 390 pt, centered in the page area (full height), the room
      on both sides plain. Per tab; no user-agent change.
    - **Web Inspector**: the engine's inspector (WebKit Web Inspector), docked
      inside the sidebar. Right-click *Inspect Element* also works.
    - **Open in Chrome**: the page URL in Google Chrome (its DevTools), else the
      default browser.
    - **Copy URL**: the page URL to the clipboard.
  - **Find bar** (34 pt, the toolbar's color): a field, previous / next, *No
    matches* when the text is not on the page, and `×`. Typing finds the text;
    `Enter` the next match, `Shift+Enter` the previous, both wrapping;
    `Esc` or `×` closes it and gives the page the keyboard. Per tab.
- **Page area**: below the toolbar. A click in the page or a press in the toolbar
  gives the page the keyboard; a click in a terminal takes it back. While the
  page holds it, no terminal does.
- **Covered**: the native view is drawn above egui, so it is hidden whenever
  something egui draws could fall on it — address suggestions (§8), a modal
  (command palette included), an open popup or context menu, a pane drag,
  Preferences, the Agents and PR modes, another worktree, the sidebar hidden.
  - **Frozen page**: where the sidebar stays drawn (suggestions, modal, popup, drag),
    the page shows frozen beneath: the view is snapshotted, stays up until the
    snapshot is in (200 ms at most, then hides with none), and the snapshot is
    drawn in its place, at its own size from the page area's top-left corner. No
    snapshot: the page area keeps the page's own color, else the theme's. Uncovered, the live view
    comes back at once.
  - A view leaving the screen (another tab shown, the start page, the sidebar
    not drawn) hides at once and takes a last snapshot, drawn while it comes back.
  - A page waiting on its dialog (§12) takes no snapshot (its web process is
    blocked): its view hides at once, the page area keeps a picture only if one
    was already up, else its fill.

## 5. Default URL

1. The **last local URL** the worktree's Run strip printed (`http(s)://localhost`,
   `127.0.0.1`, `0.0.0.0` read as `localhost`, `[::1]`, `*.localhost`); network
   addresses are ignored.
2. Else `http://localhost:$PORT/` when the run command uses `$PORT`.
3. Else none: the page stays blank and the URL field takes focus.

## 6. Keyboard

- While the page has focus, a key with `Cmd` goes to **Helm** (tabs, palette,
  sidebars, Run…) — except the text-editing chords, which stay the page's:
  `Cmd+C`, `Cmd+V`, `Cmd+X`, `Cmd+A`, `Cmd+Z`, `Cmd+Shift+Z`, `Cmd+Delete`,
  `Cmd+Fn+Delete`, `Cmd+arrows` (`Shift` or not), and the app menu's `Cmd+Q`,
  `Cmd+H`, `Cmd+M`. An Edit menu (Undo, Redo, Cut, Copy, Paste, Select All)
  carries the clipboard chords to the page: the menu bar takes its chords before
  the page, whose script then sees no `keydown` for them (the `copy`, `paste`
  and `beforeinput` events still fire).
- Every other key goes to the page. The terminal shortcuts (`Cmd+D`,
  `Cmd+Alt+arrows`…) are inert meanwhile: no terminal has focus.
- While the browser has the keyboard (its page, its URL or find field), **New
  Tab** (`Cmd+T`) opens a browser tab instead of a helm tab, and **Close pane**
  (`Cmd+W`) closes the shown tab; on the last tab it hides the sidebar, never a
  terminal. **Run** (`Cmd+R`) reloads the shown page, never the server;
  `Cmd+Shift+R` (fixed) reloads it bypassing the cache.
  **Zoom in / out / reset** (`Cmd+=`, `Cmd+-`,
  `Cmd+0`) zoom the shown page instead of the terminals' font, and `Cmd+F`
  (fixed) opens its find bar (§4). `Cmd+L` selects the full address, unfolding
  the toolbar if necessary. Neither field is available in Picture in Picture.
- `Cmd+[` / `Cmd+]` navigate back / forward. With Shift they cycle tabs.
  `Cmd+Shift+T` reopens a closed URL, including after closing the last tab.
  Custom bindings take priority over these shortcuts.

## 7. Favorites — start page

- Kept with the history in helm's support dir (`browser.json`). A favorite
  starred on a **local page** (the hosts of §5) belongs to the project it was
  starred in (the worktree's group root): listed, starred and suggested only
  there. Every other favorite is shared by all projects. Imported favorites keep
  their source and folder path.
- Adding a favorite keeps the page's title, else its host; a URL is a favorite
  once per project (once for the shared ones).
- The **start page** is a card under the tab row, on the worktree's color,
  while the tab has no page yet, or after **Home**; the native view is hidden
  meanwhile. Over a page, it leaves the page in its tab: anything opened from it
  opens in a **new tab**; in a tab without a page, it opens in that tab. A click
  on any tab, navigating (back, forward, reload) or **Home** again leaves it.
  Page and start page swap at once, without animation.
- **Search**: a pill 60 pt high, 680 pt wide at most and centered, a thin light
  line around it, ended by a round **Go** button, white once something is typed: it
  does what `Enter` does. It takes an address or words, suggesting as the toolbar's
  address does (§8), and scrolls with the page; asked for the keyboard, it comes
  back into view.
- **Sites**, on one line under it, 8 at most, fewer in a narrow panel: the **Dev
  server** (§5) first, a green dot while the Run strip runs it, then the sites
  visited most, each once, as its most visited page (the server's own site left
  out). An icon (48 pt) over a name. The Dev server shows its own tab when it has
  one, else opens in the shown tab.
- **Folders**: under the sites, every favorite, **all of them on the page**: nothing
  to open, nothing hidden behind a click. In order: **This project** (its local
  favorites), **Starred** (the shared favorites starred by hand), one per imported
  folder (*Unsorted* for favorites at a source's root; hovering its name tells the
  source). A name over its rows, no panel around them.
- **No favorite**: *Star a page to keep it here, or bring your favorites, history
  and cookies over*, with **Import from Chrome** and **Import from Safari** (§9).
  With one, both sit in **More** (`⋯`, §4) only.
- Folders stand in **columns** 210 pt wide at least, 300 at most, each under the
  shortest one. A page is one row, its icon (18 pt) and its name: titles that differ only at their
  end must stay readable. Hover shows the page's picture, whole name and address.
  - Click opens the page; `Cmd`-click or a middle click opens it in a new tab after
    the shown one, in the background.
  - Right-click menu: **Open**, **Open in New Tab**, **Copy URL**, **Rename…**,
    **Remove from Favorites** (the last two not on the Dev server or a history
    page). **Rename** edits the title in place: `Enter` keeps it, `Esc` or
    clicking away drops it.
- **Pictures**: taken 0.8 s after a page loads and when its view leaves the screen,
  from the page's top. Those of a site holding a favorite are kept across launches,
  480 × 300 pt JPEGs in helm's support dir (`page-shots/`), pruned at launch of the
  sites no longer favorite; the others live with the app. A page without its own
  shows its site's last one, else none.
  Clearing the history forgets them all, removing a site's data forgets its own.
- **Import status** (§9): a banner under the search while an import runs, then
  what came in or why nothing did; `×` dismisses it. Full Disk Access missing:
  the banner holds **Open Privacy Settings**.

## 8. History & suggestions

- **More → History**: filter by title or URL, most recent first. Remove a visit
  or confirm clearing history across worktrees. This also forgets the corresponding
  recently closed tabs. Favorites and website storage remain. Credentials in
  HTTP(S) authorities are excluded from new visits.
- **More → Website Data**: filter WebKit's site list and confirm removal of
  a site's storage, cookies and caches across the shared profile.

- Each `http(s)` page that finishes loading counts a visit (URL, title, count,
  last time). The 5000 most visited (then most recent) are kept. Visits are written
  with the app's periodic save and on quit; a favorite change is written at once.
- While an address or the start page's search is edited with text, a card (white
  under the toolbar, the search's own color on the start page) hangs under it with up to **8 suggestions**: favorites first, then history, whose
  URL or title contains the text (case-insensitive), history ranked by visits then
  recency. The last row, **Search Google for “…”**, searches the typed text. The
  toolbar's card is the field's width (360 pt at least, within the page area), 6 pt
  below it; the start page's search unfolds into it, the page dimmed behind. Rows
  of 44 pt, as many as fit: the site's icon, title, address, and at the right the
  folder, *Favorites* or *History*.
- `↑`/`↓` select, `Enter` opens the selection: for typed words the first row is
  selected from the start, for a typed address none is (`Enter` loads it, §4). A
  click opens a row. Selection scrolls into view. Middle click or `Cmd`-click opens
  it in a background tab. The page shows frozen under the card (§4 *Frozen page*).

## 9. Import

- A one-shot copy, no sync, run in the background: the start page's banner shows
  *Importing from Chrome…*, then what came in (counts) or why nothing did.
- **Favorites**: each keeps its source and folder path (§7; Safari's Reading List skipped),
  appended after the existing ones; a URL already there or not `http(s)`
  (`chrome://`, `javascript:`) skipped. **History**: merged
  by URL (highest count, latest visit), `http(s)` only. **Cookies**: into the
  engine's persistent store (§2), expired ones skipped; the count is what the
  engine accepted.
- **Chrome**: its last-used profile (`Local State`), else `Default`. Cookies are
  decrypted with the *Chrome Safe Storage* Keychain item: macOS asks once; refused ⇒
  favorites and history still come in, cookies are reported skipped. Its
  `Favicons` database brings the icons of the imported favorites (§10).
- **Safari**: its files sit behind macOS privacy. Without **Full Disk Access** for
  helm the import stops with that message and an **Open Privacy Settings** button.
- A browser without data on this Mac ⇒ *No Chrome data found* / *No Safari data
  found*.

## 10. Site icons

- One icon per site (scheme-less host and port: `localhost:3000` and
  `localhost:6006` are two sites), kept as a 64 px PNG in helm's support dir
  (`favicons/`), read back at launch.
- A page that finishes loading reports its icon: the largest declared
  `<link rel="icon">` or `apple-touch-icon`, else `/favicon.ico`. A site without a
  kept icon has it fetched in the background, once per launch (`curl`, 5 s);
  PNG, ICO, JPEG, GIF, WebP and BMP are read, anything else (SVG), or a
  blank one (one color all over), leaves the letter badge.
- Chrome's import brings the icons its `Favicons` database holds for the
  imported favorites, the largest bitmap of each.
- Shown on the tabs, the start page's sites and rows, and the suggestions. An icon
  that does not fill its square sits on a white tile, legible on any hue.

## 11. Picture in Picture

The worktree's browser detached from the sidebar into a **floating panel** over
helm's window: the page alone, to keep an eye on it while the terminals take the
full width.

- **Mode**: a worktree's browser shows either as the sidebar or as the panel.
  **Picture in Picture** (More, sidebar) detaches it, the sidebar hiding; the
  panel's **Dock** button puts it back. No shortcut. The globe toggle and `⌘⇧B`
  show or hide the browser in its current mode.
- **Per worktree**: each worktree keeps its mode and its panel's frame, across
  launches. Switching worktree shows the other's browser in its own mode.
- **Hidden** where the sidebar is (§3): the Agents and PR modes, Preferences, no
  active worktree.
- **Panel**: the shown tab's page fills it, no toolbar, no tab row; a 4 pt rim
  (the worktree's color), rounded corners, a wide soft shadow. The start page
  (§7) shows there too, without its search.
  - Frame: 480 × 320 pt by default, in the terminals' bottom-right corner, 16 pt
    in. Moved and resized freely (edges and corners of the rim and bar), 240 × 160 pt at
    least, anywhere in the window below the title bar; a shrinking window pushes
    it back in, then shrinks it.
  - It covers whatever lies under it (terminals, sidebars); a click in it gives
    the page the keyboard (§6 unchanged), a click elsewhere takes it back.
- **Bar**: always shown, a 26 pt bar **above** the panel's top edge, outside
  the page (the native view is drawn over egui, §4): the page's host at the left,
  **reload** (stop while loading), **Dock**. Dragging the bar moves the panel;
  its top edge resizes it, as the rim's other edges do. The panel keeps room
  above it for the bar.
- **Covered**: as the sidebar (§4 *Covered*, *Frozen page*): a modal, popup,
  suggestions or pane drag freezes the page; a pane drag under the panel shows it
  frozen, not hidden.
- **Keyboard**: §6 applies while the panel's page has focus, but for `Cmd+F`:
  the panel has no find bar. Dialogs (§12) and the failure page (§14) show in
  the panel too; the downloads shelf (§13) does not (files still land). `Cmd+T` opens a tab shown in the panel; `Cmd+W` on
  the last tab hides the browser, the mode kept.

## 12. Page dialogs

- `alert`, `confirm` and `prompt` (any frame) show a **card** over the shown tab's
  page area, its page frozen (§4 *Covered*) under a light scrim that takes the
  clicks: **{site} says** (the page's host and port; *This page says* without
  one), the message (wrapping, scrolling past 260 pt), a field for `prompt`
  (seeded with its default, focused), then **Cancel** (not for `alert`) and
  **OK**, right-aligned. 420 pt wide at most, 16 pt below the top of the page area.
- `Enter` answers OK (the field's text for `prompt`), `Esc` Cancel; the page
  takes the keyboard back. While the card is up, the browser keeps the keyboard
  (no terminal gets `Enter`).
- A dialog of a tab not shown waits until the tab is shown. A tab closing (or
  its page dropped) answers Cancel.

## 13. Downloads

- A response the page cannot show, one sent as `Content-Disposition: attachment`,
  or a link with `download` is **saved** instead of loaded: into the user's
  Downloads folder, under its suggested name's last segment, numbered like
  Finder while taken (`report (1).csv`). The page stays where it was.
- **Shelf**: at the foot of the sidebar's page area, a row (34 pt) per download
  of the shown tab, 3 visible at most with scrolling: status icon, file name, *Downloading…*
  or its percent (and an accent bar along the row's foot), *Done* with **Show in
  Finder**, or the failure's reason. Running downloads offer Cancel. Interrupted
  downloads offer Resume only when WebKit supplies resume data. A finished or failed row's `×` dismisses
  it; the shelf goes with its last row. The page ends above it.

## 14. Failure page

- A load that fails before showing anything (nothing listening, host not found,
  timeout, offline, TLS), or a page whose web process dies, shows a **failure
  page** in the page area instead of the view: an icon for the reason, *Can't
  reach {site}* (*This page stopped working* for a crash), the reason in words,
  the URL, and **Try again**. The address shows the failed URL.
- **Try again**, reload and `Cmd+R` load the failed URL again; any new load
  leaves the page.
- Nothing listening on the worktree's own server (§5) while its Run strip is not
  running ⇒ **Run server** first: runs it as `⌘R` does (git sidebar shown, strip
  unfolded; no command yet ⇒ its editor opens). The page does not reload by itself.
- A navigation replaced by another, or turned into a download, is no failure.

## 15. Full window

The worktree's browser over the whole window, under a thin title strip: the
page at full size, the rest of helm a shortcut away.

- **Toggle**: `Cmd+Shift+Enter` (rebindable, keybindings §6) and **Full
  window** (More; *Exit full window* while full). The shortcut shows the browser first when hidden. `Esc` does not
  leave it (pages use it). Not kept across launches; per worktree.
- **Motion**: the browser grows out of where it was (the sidebar, the
  floating panel, else the window's right edge) to the whole window in 0.24 s
  (ease out), a soft shadow lifting it meanwhile, the
  window behind dimmed; leaving runs it backwards. The page shows frozen during
  the motion (§4 *Covered*), live at both ends.
- **Title strip** (the title bar's height, the worktree's color so it reads as one
  bar with the tab row): the traffic lights' room, then the project, a muted `/`, and the worktree's
  branch in a chip; at the right, **Exit full window** with its keycap.
- **Underneath**: the layout stays as it was (the browser sidebar's block empty),
  hidden; terminals keep running. Modals, popups and Preferences cover it as they
  cover the sidebar; the Agents and PR modes hide it (the mode is kept).
- Picture in Picture leaves for full window and comes back after it.

## 16. Two tabs side by side

- **Split**: two tabs of a worktree's browser shown side by side, the tab shown
  and its **partner**. One split per browser.
  - A tab's right-click menu: **Split with Current Tab** (the tab joins the shown
    one, on its right), **Unsplit**, **Close Tab**. Or a tab dragged onto the right
    side of the page area: a drop zone lights up (the right half, *Open on the
    right*); released, the tab joins the shown one there.
  - The two tabs sit next to each other in the row: shown, they make one folder
    tab of two compartments, a hairline between them; unshown, a faint fill
    groups them.
  - Showing either tab shows both; showing another tab shows it alone (the split
    stays). Closing either tab, or **Unsplit**, ends it.
- **Layout**: the page area becomes two rounded cards (10 pt) on the toolbar's
  color, 6 pt apart and in from its edges; between them a divider, its grip shown
  on hover, dragged to share the width (each card 320 pt at least; halves at
  first). Where both cannot keep 320 pt (a narrow sidebar), only the shown tab
  shows, the split kept.
- **Active half**: the one the toolbar, the find bar, zoom and the keyboard act
  on — the last one clicked. A ring in the worktree's color (2 pt) circles it. A click in the
  other half makes it active.
- Each half shows its own start page (without its search), failure page or dialog; the downloads
  shelf is the active tab's.
- Not in Picture in Picture (the shown tab alone).
