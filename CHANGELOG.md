# Changelog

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
