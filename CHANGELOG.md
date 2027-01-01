# Changelog

## 0.9.2 — 2027-01-01

- **Advanced exports: displays of the HUD-only view (Alt+F1)**: the scan now finds the cockpit indicators DCS also draws in the forward view without the cockpit (their script lists `render_purpose.HUD_ONLY_VIEW`), exported already or not, including those with no screen geometry of their own and those that do not call `try_find_assigned_viewport`. They are marked "HUD-only view (Alt+F1)" in the list and in the report, and a new filter shows only them.

## 0.9.1 — 2026-12-25

- **Cockpit view on several monitors, side views calibrated**: the centre view now goes on the middle monitor by default (it went on the primary one, so with the primary on the left, the middle and right screens were turned one and two screen widths too far). New "Centre screen" choice, and separate "Left angle" and "Right angle" settings: how far each side view turns (1 = DCS's 3-screen setup, for side screens at a steep angle; 0.5–0.8 for screens angled 30–45°).
- **Identical monitors renumbered by Windows are recognised**: three identical screens that came back as DISPLAY4–6 instead of DISPLAY1–3 were all reported as unplugged, which blocked "Apply in DCS". DDM now matches them by place, then in left-to-right order, and their roles (cockpit view, left/right MFD) follow them.
- **"Use the monitors plugged in now"** in the unplugged-monitor banner: after a real change of monitors, DDM takes today's setup as its reference and "Apply in DCS" works again.

## 0.9.0 — 2026-12-12

- **Photorealistic MFD bezels**: in the inspector, new "Bezel (MFD frame)" section for each exported display. F-16 MFD (square OSBs with their thin outline, GAIN/SYM/BRT/CON rockers) or F/A-18 DDI (cut top corners with the DAY/NGT and SYM rockers, OFF/BRT knob, GAIN and CONT rockers), left or right display, wear from new to very worn. The wear follows real use: the most-pressed buttons (F-16 format OSBs, DDI MENU) have polished, darkened faces and faded legends, the paint is rubbed where fingers rest. Optional night lighting: legends and outlines glow green. "Fit the picture and its bezel on the monitor" makes the picture as large as possible with its bezel (two bezels side by side on a 2560×720 Corsair Xeneon Edge). Bezels show while DCS runs (or always, as an option) and in the preview.
- **Touch bezels through DCS-BIOS**: on a touch screen, each OSB, pushbutton, rocker and knob sends its cockpit command to DCS through DCS-BIOS (UDP on this PC only): nothing to bind in DCS. Presses and releases like the real buttons, rockers by upper or lower half, the DDI knob by touching left/right (hold to keep turning, two seconds on the left for OFF) or by sliding a finger. The bezel never takes the focus from DCS. DDM tells you whether DCS-BIOS is installed; without it the bezel is decorative.

## 0.8.1 — 2026-12-11

- **Cockpit view on several monitors**: choose "Cockpit view" for each monitor in "Detected monitors". Two modes: one view per monitor with its real angle (Center, Left, Right…, like DCS's "3 Screens" file, the default) or one stretched view over all of them. Bezel compensation in pixels for the separate views. Exported displays, backgrounds and the monitor watch take the extra views into account, and multi-view MonitorSetup files (DCS's "3 Screens" included) can now be imported.

## 0.8.0 — 2026-12-10

- **Wi-Fi tablets (prototype)**, View › "Wi-Fi tablets…", off by default. DDM captures the screen area of each placed exported display and serves it on the local network as a video stream (MJPEG, 15/30/60 frames/s). The tablet or phone scans a QR code, picks a display in its browser and shows it full screen: no app to install, several tablets at once. The address carries a secret key; "New key" changes it. The displays must sit on a monitor, real or virtual (a virtual display driver lets you use a monitor that does not exist). Sharing stops when you close DDM.

- **Monitor unplugged or plugged back in**: DDM remembers the monitors of the last Apply and watches Windows every 2 seconds. A missing monitor gets a banner naming the exported displays that will not show in DCS, and applying is paused. Plugged back in at another place or under another Windows name, the monitor is recognised by its size, its frames follow it and DDM applies again by itself (when DCS closes if it is running). Can be turned off in View › "Put the monitors back in order automatically". A tablet used as an extended display (USB or Wi-Fi) is handled like any monitor.
- New **Advanced exports (beta)** tab, step 1: a read-only scan. For each installed aircraft, DDM lists the cockpit displays declared in its files and tells which are already exported, which could be exported after changing the aircraft's files (RWR, DED, IFEI, EUFD…), and which cannot (HUD, compiled or encrypted scripts, files already changed by Helios or DCS-ExportScripts). Nothing is modified. "Save the report" / "Copy the report" give a text report (Windows user name hidden) to send on the Discord: the change itself comes in a next version, built on these reports.

## 0.6.7 — 2026-12-09

- **Automatic updates, off by default** (Help › Automatic updates, or the box in About). When on, DDM asks GitHub once at start-up whether a new version exists and shows a banner: Install downloads it, checks its SHA-256 against the one published with the release, keeps the old exe as `DCS-Display-Mapper.old.exe` and restarts DDM (your layout is kept). Not while DCS is running. When off, DDM still never uses the network.
- New Help › "Check for updates": opens the releases page in your browser (or asks GitHub right away when automatic updates are on).
- Releases now include `SHA256SUMS.txt`.

## 0.6.6 — 2026-12-09

- Help › Manual now opens the up-to-date manual: the one inside 0.6.5 did not yet have the section "Real shape of each display".

## 0.6.5 — 2026-12-09

- New background option: a decorative **cockpit panel** instead of plain black behind DCS. Painted metal with grain and wear (yellow anti-corrosion primer and bare metal showing through, mostly at the edges and around the fasteners), a plain frame around each exported display, quarter-turn fasteners. Settings: colour (cockpit grey, dark grey, matte black), wear (0–100 %), fasteners on/off. The panel follows the displays and shows in the preview.
- Each exported display now gets its **real shape** (DCS stretches the picture to its frame, so a square frame distorted rectangular displays such as the ABRIS or the Shkval). Applied at automatic layout, when splitting a frame, when placing an "Unplaced" display and when adding one. The value is read in the display's script in the DCS files when it gives one, else taken from a table of known values; unknown shapes stay square and are flagged.
- Inspector, Shape section: the display's real shape and where it comes from, "Apply the real shape", and "Corrected shape (width:height)" to keep your own value for a display, with "Back to the base shape" to return to the default. Shared frames list each display's shape and flag different shapes. New Edit › "Give every frame its real shape".
- Splitting a frame no longer shrinks the parts one after another: each part is placed from the frame as it was.

## 0.6.4 — 2026-12-07

- Displays can no longer vanish: a display left without any frame (its aircraft was unticked at an automatic layout, or it was deleted) comes back in "Unplaced" when you tick its aircraft, click its name in "Aircraft used", or click "All".
- Clearer tooltip on the "Aircraft used" boxes.

## 0.6.3 — 2026-12-07

- Shared frames can be split: "detach" next to each display name gives it its own frame (e.g. the F-14 VDI on the main screen, the ABRIS on a central tablet) while the others stay put. Also "Split every display of this frame", Edit › "Split all shared displays", and a "One frame per display (no sharing)" option for the automatic layout.
- A frame holding a single display is named after it (F14_VDI) instead of its role.
- Visible area, keep-proportions mode: the top-left corner is no longer blocked when the frame touches the right or bottom edge; the frame shrinks instead. Label: "Keep the display's proportions". (Fix that missed the 0.6.2 release.)

## 0.6.2 — 2026-12-07

Visible area of the monitors:
- Arrow buttons next to each edge (1 px per click, hold to repeat, Shift+click: 10 px); pixel values can still be typed in.
- New "Keep the display's proportions" option: set only the top-left corner and the size (− / +); the height follows the width. Moving the corner shrinks the frame when it touches the right or bottom edge. On the monitor, drag the frame or use the arrows and + / −.

## 0.6.1 — 2026-12-07

Security hardening before the first public release.

- Imported bindings backups keep only plain DCS bindings data; any other file (or Lua code) is left out and listed.
- Backup zips: size limits, links and Windows-reserved names refused; zip library updated (no known vulnerability left in dependencies).
- A truncated or malformed bindings file no longer stops the Bindings tab.
- Display names that would clash with Lua keywords or globals are refused.

## 0.6.0

Bindings tab redesign.

- Status banner: lost devices, last backup, DCS state.
- “My bindings”: readable aircraft names, button → function table with modifiers, search.
- “Repair”: reattach a lost device's bindings in every aircraft, with preview, merge of duplicates, identify-by-button-press, automatic backup and undo.
- “Backups”: back up, restore, export, import, history.

## 0.5.2

- New support links: Ko-fi and Discord.

## 0.5

- Visible-area calibration with a frame on the physical screen; monitor roles; swap two monitors; focus on one aircraft; no automatic placement at start; backup of the original DCS configuration on first launch.

## 0.4

- Bindings module (read only): inventory and snapshots. Keyboard move/resize from a chosen corner. Windows manifest and version info.

## 0.3

- Monitors left of or above the primary, drift alert, protected-servers badge, diagnostic.
