# DCS Display Mapper

Place DCS World exported displays (MFDs, VDI, MPCD…) on your monitors visually — plus HOTAS bindings backup & repair.

*[Version française plus bas](#français)*

![Displays tab](docs/screenshots/displays.png)

## What it does

**Displays**
- Detects your monitors and the aircraft installed in DCS that have exportable displays.
- Drag the displays onto your monitors; DDM writes the `MonitorSetup` file and the DCS resolution for you.
- Visible-area calibration with a frame drawn on the physical screen, for monitors partly hidden behind a bezel or an MFD frame.
- Monitor roles (left MFD, right MFD, MPCD…) for the automatic layout, monitor swap, focus on a single aircraft.
- Black background behind DCS (like Helios), drift alert when DCS settings change, “why is my display black?” diagnostic.
- Every change is journaled and can be undone; the original DCS configuration is backed up on first launch.

**Bindings (HOTAS)**
- Read your bindings per aircraft and device: button → function, with modifiers.
- Repair “lost” devices: when Windows gives a controller a new identifier (GUID), DCS loses its bindings. DDM reattaches them in every aircraft, with a preview, an automatic backup and one-click undo.
- Back up, restore, export and import your whole `Config\Input` folder.

![Bindings tab](docs/screenshots/bindings.png)

## Download

Get `DCS-Display-Mapper.exe` from the [Releases](https://github.com/FuchyBe/dcs-display-mapper/releases) page. It is a single portable file: no installer, no admin rights. Each release lists the SHA-256 of the exe so you can check your download:

```powershell
Get-FileHash .\DCS-Display-Mapper.exe -Algorithm SHA256
```

The user manual (FR/EN) is built into the app (Help menu) and available as PDF in the release.

## Privacy and safety

- No network access and no telemetry, unless you turn on **Automatic updates** (Help menu, off by default): DDM then asks GitHub once at start-up whether a new version exists, and installs it only when you click Install (the exe is checked against the SHA-256 published with the release, and the old one is kept as `DCS-Display-Mapper.old.exe`). Otherwise, Help › Check for updates just opens the releases page in your browser. **Wi-Fi tablets** (View menu, off by default) serve the exported displays on your local network, to devices that know the address with its key, until you turn it off or close DDM. **Touch bezels** send their presses to DCS-BIOS on this PC only (127.0.0.1). The other links that open are Ko-fi and Discord, when you click them.
- DDM only writes in `Saved Games\DCS…\Config` (plus its own settings in `%APPDATA%\DCS-Display-Mapper`). Every write is backed up first.
- Applying, restoring and repairing are blocked while DCS is running.
- **Only import bindings backups from people you trust.** DCS runs the `.lua` files of `Config\Input` at start-up. DDM keeps only plain bindings data from an imported backup and leaves everything else out, but the safest backup is your own.

## Support

- Support the project: [Ko-fi](https://ko-fi.com/fabianfuchs)
- Help, bugs, ideas: [Discord “Cross-Tell Sim Companion”](https://discord.gg/DM8kzF3gJE)
- Security issue: see [SECURITY.md](SECURITY.md)

## Building from source

Rust (stable) with egui/eframe. The release exe is cross-compiled from Linux with the MinGW toolchain:

```sh
rustup target add x86_64-pc-windows-gnu
# needs x86_64-w64-mingw32-gcc and windres
RUSTC_BOOTSTRAP=1 cargo build --release --target x86_64-pc-windows-gnu -Z build-std=std,panic_unwind
cargo test --release
```

The app also builds and runs on Linux (`cargo run --release`) for development; DCS and DirectInput features are simulated there with the `DDM_FAKE_*` environment variables.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE). Third-party crates are under MIT, Apache-2.0, zlib, BSD or ISC licenses; the bundled fonts are under the SIL Open Font License and the Ubuntu Font Licence.

DCS World is a trademark of Eagle Dynamics SA. This project is not affiliated with or endorsed by Eagle Dynamics.

---

## Français

DCS Display Mapper place visuellement les écrans exportés de DCS World (MFD, VDI, MPCD…) sur tes moniteurs, et sauvegarde ou répare tes assignations HOTAS.

- **Écrans** : détection des moniteurs et des avions, placement à la souris ou au clavier, surface visible réglée avec un cadre sur l'écran physique, rôles des moniteurs, fond noir derrière DCS, diagnostic, historique et annulation. La configuration d'origine de DCS est sauvegardée au premier lancement.
- **Assignations** : lecture bouton → fonction par avion, réparation des périphériques perdus (nouveau GUID Windows) avec aperçu, sauvegarde automatique et annulation, sauvegardes complètes de `Config\Input`.

Téléchargement : page [Releases](https://github.com/FuchyBe/dcs-display-mapper/releases) (un seul `.exe` portable, empreinte SHA-256 indiquée). Le manuel FR/EN est intégré (menu Aide).

Aucun accès réseau et aucune télémétrie, sauf si tu actives les **mises à jour automatiques** (menu Aide, désactivées par défaut) : DDM demande alors à GitHub, une fois au démarrage, s'il existe une nouvelle version, et ne l'installe que si tu cliques sur Installer (l'exe est vérifié avec l'empreinte SHA-256 publiée, l'ancien est gardé sous `DCS-Display-Mapper.old.exe`). Sinon, Aide › Rechercher des mises à jour ouvre simplement la page des versions dans ton navigateur. Les **tablettes en Wi-Fi** (menu Affichage, désactivées par défaut) envoient les écrans exportés sur ton réseau local, aux appareils qui connaissent l'adresse avec sa clé, jusqu'à ce que tu les coupes ou fermes DDM. Les **bezels tactiles** envoient leurs appuis à DCS-BIOS sur ce PC uniquement (127.0.0.1). N'importe des sauvegardes d'assignations que de personnes de confiance : DCS exécute les fichiers `.lua` de `Config\Input` au démarrage (DDM ne garde que les données d'assignations, mais ta propre sauvegarde reste la plus sûre).

Soutien : [Ko-fi](https://ko-fi.com/fabianfuchs) · Aide, bugs, idées : [Discord](https://discord.gg/DM8kzF3gJE)

Licence GPL-3.0 ou ultérieure. DCS World est une marque d'Eagle Dynamics SA ; ce projet n'est ni affilié à Eagle Dynamics ni approuvé par elle.
