# RustRadio

A lightweight, native Linux system tray Internet radio player written in Rust, accompanied by a built-in graphical station & settings editor (`rust-radio-editor`).

Inspired by RadioTray and Radiotray-NG, RustRadio communicates directly over DBus (StatusNotifierItem) and features a hybrid audio engine: it natively decodes direct HTTP streams (MP3, AAC, OGG, FLAC) and M3U or PLS playlists in pure Rust (rodio and symphonia), falling back to a lightweight mpv instance only for HLS (M3U8) or complex streams.

## Features

- **Ultra-Minimal Footprint:** Single native tray binary using ~8–10 MB of RAM even during playback thanks to the built-in Rust audio engine.
- **Hybrid Audio Engine and Live Metadata:** Parses ICY stream metadata (StreamTitle) natively in real time for tray updates and desktop notifications (notify-rust), with automatic fallback to mpv for HLS streams.
- **Localized About Menu:** Includes a translatable About submenu displaying the app version and source repository link.
- **No Deprecated GTK/AppIndicator Warnings:** Uses native DBus StatusNotifierItem (`ksni`).
- **Built-in GUI Editor & Settings (`rust-radio-editor`):** Built with `egui` featuring embedded SVG icons, native file picker (`rfd`), drag-free reordering, live stream testing, and integrated settings.
- **Resume & Auto-Play:** Remembers the last played station (`state.toml`) for one-click resume or optional auto-play on startup.
- **External Localization:** Automatically detects system language and generates editable `.toml` translation files without recompiling.
- **Radiotray-NG Compatible:** Automatically migrates existing `~/.config/radiotray-ng/bookmarks.json` on first run.

## Requirements

- None required for standard streams (MP3, AAC, OGG, FLAC, M3U, PLS). mpv (optional): Recommended as an automatic fallback for HLS (M3U8) or unsupported streams.

### Runtime
- **`mpv`** (required for audio playback and track metadata)
- A desktop environment supporting StatusNotifierItem / AppIndicator (KDE, XFCE, Cinnamon, MATE, or GNOME with the *AppIndicator and KStatusNotifierItem Support* extension).

### Build Dependencies (Debian / Ubuntu)
```bash
sudo apt install rustc cargo libdbus-1-dev pkg-config \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libasound2-dev
```

## Build & Installation

1. Clone the repository and compile both binaries in release mode:
   ```bash
   git clone https://github.com/venerdi2/rust-radio.git
   cd rust-radio
   cargo build --release
   ```

2. Install the binaries system-wide:
   ```bash
   sudo cp target/release/rust-radio target/release/rust-radio-editor /usr/local/bin/
   sudo chmod 755 /usr/local/bin/rust-radio /usr/local/bin/rust-radio-editor
   ```

3. Install the application icon and desktop entries:
   ```bash
   sudo mkdir -p /usr/local/share/icons/hicolor/scalable/apps
   sudo cp assets/rust-radio.svg /usr/local/share/icons/hicolor/scalable/apps/rust-radio.svg
   sudo gtk-update-icon-cache -f -t /usr/local/share/icons/hicolor 2>/dev/null || true

   sudo tee /usr/share/applications/rust-radio.desktop > /dev/null << 'EOF'
   [Desktop Entry]
   Type=Application
   Name=RustRadio
   Comment=Lightweight system tray Internet radio player
   Exec=/usr/local/bin/rust-radio
   Icon=rust-radio
   Terminal=false
   Categories=AudioVideo;Audio;Player;
   EOF

   sudo tee /usr/share/applications/rust-radio-editor.desktop > /dev/null << 'EOF'
   [Desktop Entry]
   Type=Application
   Name=RustRadio Editor
   Exec=/usr/local/bin/rust-radio-editor
   Icon=rust-radio
   NoDisplay=true
   StartupWMClass=rust-radio-editor
   EOF
   ```

4. *(Optional)* Enable autostart on login:
   ```bash
   mkdir -p ~/.config/autostart
   ln -sf /usr/share/applications/rust-radio.desktop ~/.config/autostart/rust-radio.desktop
   ```
## Configuration

On first launch, RustRadio creates `~/.config/rust-radio/` containing:

- **`config.toml`**: Stores your preferences (can also be edited directly inside **Stations & Settings...**):
  ```toml
  bookmarks_path = "~/.config/rust-radio/bookmarks.json"
  auto_play = false
  language = "auto"
  notifications = true
  ```
- **`bookmarks.json`**: Stores your station groups and stream URLs.
- **`state.toml`**: Automatically tracks the last played station for quick resume.

## Adding Translations (Localization)

RustRadio supports external `.toml` translation files without requiring recompilation. On first run, `en.toml` (English) and `it.toml` (Italian) are automatically generated inside `~/.config/rust-radio/lang/`.

To add a new language (for example, Spanish `es` or French `fr`):

1. Copy the English template to a new file named after the two-letter ISO language code:
   ```bash
   cp ~/.config/rust-radio/lang/en.toml ~/.config/rust-radio/lang/es.toml
   ```
2. Open `es.toml` in any text editor and translate the string values on the right side of the `=` sign (keep the key names on the left unchanged):
   ```toml
   listening = "Escuchando"
   stopped = "RustRadio (Detenido)"
   no_station = "Ninguna emisora activa"
   resume = "Reanudar"
   manage_app = "Emisoras y Configuración..."
   reload = "Recargar marcadores"
   stop = "Detener"
   quit = "Salir"
   about = "About"
   # ... translate the remaining editor keys ...
   ```
   *(Note: If any key is omitted, RustRadio safely falls back to the English default string).*
3. Open **Stations & Settings...** from the tray menu, select `es` from the **Language** dropdown (or keep `"auto"` if your system `LANG` already matches), and click **Save all**.
4. Click **Reload bookmarks** in the tray menu to apply the new language to the tray icon immediately.

*(Feel free to submit a Pull Request with your `.toml` translation file to include it in the project!)*

## License

This project is open source and available under the [GNU General Public License v3.0 (GPL-3.0)](LICENSE).

