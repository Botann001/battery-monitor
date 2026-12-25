# Battery Monitor

Aplikasi Windows ringan berbasis **Rust** + **`egui`/`eframe` (`glow`)** untuk memantau persentase baterai keyboard, gamepad, dan perangkat Bluetooth yang terhubung.

## Fitur
- **System tray dinamis** — menampilkan persentase baterai perangkat utama langsung di ikon taskbar (`0–100`, `F`/`M`/`L`/`C`/`E` untuk level kasar, `CH` saat USB/charging) dengan bar kesehatan gradasi.
- **Custom dark glass hover tooltip** — menampilkan ikon garis vektor cyan + nama + persen/petir per baris saat kursor diarahkan ke ikon tray (tanpa mencuri fokus via `SWP_NOACTIVATE`).
- **Popup dashboard dark glass** — kartu per perangkat dengan ikon garis cyan (`keyboard`, `gamepad`, `mouse`, `audio`, `Bluetooth`), persen besar di kanan, bar gradasi hijau → kuning → merah (cyan → violet saat charging), badge koneksi (`Bluetooth LE`, `Bluetooth`, `Dongle 2.4 GHz`, `Kabel USB`), tinggi otomatis tanpa clipping/scrollbar pada daftar pendek, dan tombol bintang untuk memilih perangkat utama.
- **Menu klik kanan kustom** — tema dark glass seragam dengan hover cyan-violet, ikon vektor, tanda centang untuk opsi aktif (`Auto-start Windows`, `Notifikasi < 20%`).
- **Notifikasi Toast Windows** — peringatan otomatis saat baterai turun di bawah `20%` (atau level `Low`/`Empty` pada XInput dan `Critical`/`Empty` pada Switch Pro) dengan cooldown 30 menit dan reset saat charging/pulih.
- **Detektor terpisah** — subcommand `detect` untuk memeriksa properti PnP, WinRT BLE/Classic, BLE GATT (`0x180F` / `0x2A19`), XInput, HID, `Windows.Gaming.Input`, dan probe opsional Dareu/Togran (`--togran`).

## Perangkat & Protokol yang Didukung
- **Dareu FLEX 75** *(dan perangkat Togran sejenis)*:
  - **Bluetooth LE**: persen presisi (`0–100%`) via PnP / GATT `0x180F`/`0x2A19`
  - **Dongle 2.4 GHz (`260D:0042`)**: persen presisi (`0–100%`) + status charging via protokol **Togran Feature Report `0x0A`** (Consumer Control `UP=0x000C, U=0x0001`, `FeatureReportByteLength == 65`)
  - **Kabel USB (`260D:0202`)**: persen presisi (`0–100%`) + status charging via protokol **Togran Feature Report `0x0A`**
- **Gamepad Switch Pro Controller (`057E:2009`, mis. BSP G6 / CM-617 di mode Switch)**:
  - Pembacaan pasif laporan HID `0x30` (`byte 2`): 5 tingkat (`Empty`, `Critical`, `Low`, `Medium`, `Full`) + status charging
- **Gamepad mode Xbox / XInput (`CM-617`, Xbox Wireless Controller, dll.)**:
  - Bluetooth XInput: 4 tingkat (`Empty` / `Low` / `Medium` / `Full`)
  - Kabel USB (`045E:028E`): status `Kabel USB / Charging`
- **Perangkat Bluetooth Classic / BLE lain** yang mengekspos `BT_BatteryLevel` (`{104EA319..}, 2`) atau BLE GATT Battery Service (`0x180F` / `0x2A19`).

## Penggunaan
- **Mode Tray + Popup**: klik dua kali `battery-monitor.exe` (atau unduh dari tab **Releases**).
- **Mode Detektor CLI**:
  ```powershell
  .\battery-monitor.exe detect --fast
  .\battery-monitor.exe detect --fast --togran
  .\battery-monitor.exe detect --all
  ```

## Build dari Source
```powershell
cargo test
cargo build --release
```
Hasil binary berada di `target/release/battery-monitor.exe`.
