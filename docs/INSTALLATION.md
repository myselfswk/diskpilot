# Installing DiskPilot

DiskPilot is distributed as portable, standalone executables (unsigned in v0.1.0) or built directly from source using Cargo.

## Option 1: Portable Release Archives

Download the archive matching your operating system from the GitHub Releases page, along with `SHA256SUMS.txt`.

### Verify Checksum

**Windows (PowerShell):**
```powershell
Get-FileHash .\diskpilot-v0.1.0-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

**macOS:**
```bash
shasum -a 256 diskpilot-v0.1.0-aarch64-apple-darwin.tar.gz
```

**Linux:**
```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

Compare the output against the corresponding entry in `SHA256SUMS.txt` before extracting.

### Extract & Run

- **Windows**: Extract the `.zip` archive to a folder of your choice and run `diskpilot.exe`. (Because v0.1.0 binaries are unsigned, Windows SmartScreen may display an "Unknown publisher" prompt.)
- **macOS**: Extract the `.tar.gz` archive and run `./diskpilot` from Terminal. (Unsigned binaries may require allowing execution in *System Settings → Privacy & Security*.)
- **Linux**: Extract the `.tar.gz` archive and run `./diskpilot`. Requires a desktop environment (X11 or Wayland) and `xdg-open` / FreeDesktop Trash support for OS integration.

### Upgrade & Uninstall (Windows Portable)

- **Upgrade**: Download and verify the new `.zip` archive, extract it, and replace the previous `diskpilot.exe` folder. Settings, scan history, and quarantine records are preserved in `%APPDATA%\diskpilot\DiskPilot\`.
- **Uninstall**: Restore any needed files from Quarantine first, then delete the extracted `diskpilot.exe` folder. To remove stored settings and history, delete `%APPDATA%\diskpilot\DiskPilot\` (and `%LOCALAPPDATA%\diskpilot\DiskPilot\` if present).

## Option 2: Build from Source

### Prerequisites

- **Rust**: Stable toolchain (`rustup` recommended), supporting Rust 2024 edition.
- **Windows**: Visual Studio Build Tools (MSVC C++ workload) for `x86_64-pc-windows-msvc`.
- **macOS**: Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Debian/Ubuntu)**:
  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libxkbcommon-dev \
    libgtk-3-dev \
    libxcb-render0-dev \
    libxcb-shape0-dev \
    libxcb-xfixes0-dev \
    libssl-dev \
    pkg-config
  ```

### Build & Run

```bash
cargo build --release --locked
./target/release/diskpilot   # or .\target\release\diskpilot.exe on Windows
```

## Application Data & Logs

DiskPilot stores its SQLite database (`diskpilot.db`), configuration (`config.json`), quarantine metadata, and logs in standard OS-specific directories (`directories::ProjectDirs::from("org", "diskpilot", "DiskPilot")`):

- **Windows**: `%APPDATA%\diskpilot\DiskPilot\` (logs under `data\logs`)
- **macOS**: `~/Library/Application Support/org.diskpilot.DiskPilot/` (logs in `~/Library/Logs/DiskPilot/`)
- **Linux**: `~/.local/share/diskpilot/` and `~/.config/diskpilot/`
