# Changelog

## 0.6.5 — 2026-12-09

- New background option: a decorative **cockpit panel** instead of plain black behind DCS. Painted metal with grain and wear (yellow anti-corrosion primer and bare metal showing through, mostly at the edges and around the fasteners), a plain frame around each exported display, quarter-turn fasteners. Settings: colour (cockpit grey, dark grey, matte black), wear (0–100 %), fasteners on/off. The panel follows the displays and shows in the preview.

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
