# Battery Monitor

Aplikasi Windows ringan berbasis **Rust** + **`egui`/`eframe` (`glow`)** untuk memantau persentase baterai keyboard, gamepad, dan perangkat Bluetooth yang terhubung.

## Fitur
- **System tray dinamis** — menampilkan persentase baterai perangkat utama langsung di ikon taskbar (`0–100`, `F`/`M`/`L`/`E` untuk XInput 4-level, `CH` saat USB/charging) dengan bar kesehatan warna gradasi.
- **Custom dark glass hover tooltip** — menampilkan ikon garis vektor cyan + nama + persen/petir per baris saat kursor diarahkan ke ikon tray (tanpa mencuri fokus).
- **Popup dashboard dark glass** — kartu per perangkat dengan ikon garis cyan (`keyboard`, `gamepad`, `mouse`, `audio`, `Bluetooth`), persen besar di kanan, bar gradasi hijau → kuning → merah (cyan → violet saat charging), badge koneksi (`Bluetooth LE`, `Bluetooth`, `Dongle 2.4 GHz`, `Kabel USB`), dan tombol bintang untuk memilih perangkat utama.
- **Menu klik kanan kustom** — tema dark glass seragam dengan hover cyan-violet, ikon vektor, tanda centang untuk opsi aktif (`Auto-start Windows`, `Notifikasi < 20%`).
- **Notifikasi Toast Windows** — peringatan otomatis saat baterai turun di bawah `20%` (atau level `Low`/`Empty` pada XInput) dengan cooldown 30 menit dan reset saat charging/pulih.
- **Detektor read-only terpisah** — subcommand `detect` untuk memeriksa properti PnP, WinRT BLE/Classic, BLE GATT (`0x180F` / `0x2A19`), XInput, dan HID.

## Perangkat yang Didukung
- **Dareu FLEX 75**:
  - Bluetooth LE: persen presisi (`0–100%`)
  - Kabel USB: status `Charging / Kabel USB`
  - Dongle 2.4 GHz: terdeteksi terhubung (baterai belum tersedia tanpa protokol vendor)
- **Gamepad CM-617** (mode Xbox Bluetooth / USB XInput):
  - Bluetooth: level 4-tingkat XInput (`Empty` / `Low` / `Medium` / `Full`)
  - Kabel USB: status `Charging / Kabel USB`
- **Purevo G6** & perangkat Bluetooth Classic/BLE lain yang mengekspos `BT_BatteryLevel` (`{104EA319..}, 2`) atau BLE GATT Battery Service (`0x180F` / `0x2A19`).

## Penggunaan
- **Mode Tray + Popup**: klik dua kali `battery-monitor.exe` (atau unduh dari tab **Releases**).
- **Mode Detektor CLI**:
  ```powershell
  .\battery-monitor.exe detect --fast
  .\battery-monitor.exe detect --all
  ```

## Build dari Source
```powershell
cargo test
cargo build --release
```
Hasil binary berada di `target/release/battery-monitor.exe`.
