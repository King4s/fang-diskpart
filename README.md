# FANG-DISKPART v0.3.0

Clean-room Rust (`eframe`/`egui`) + **Fang** diskmanager til Windows med formelt verificerede sikkerhedsværn (**572/572 VCs**), native Win32 IOCTLs, `virtdisk.dll`, batch-kø, GPT/MBR CRC32-backup/hex-inspektor, crypto/entropi-detektion og diskpart-kompatibel konsol — helt uden `diskpart.exe`.

## Installation (`curl` / PowerShell)

```powershell
# Med curl.exe
curl.exe -fsSL https://raw.githubusercontent.com/King4s/fang-diskpart/main/install.ps1 | powershell -NoProfile -ExecutionPolicy Bypass -

# Eller direkte i PowerShell
irm https://raw.githubusercontent.com/King4s/fang-diskpart/main/install.ps1 | iex

# Afinstallér
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/King4s/fang-diskpart/main/install.ps1))) -Uninstall
```

Installationsscriptet henter `fang-diskpart-windows-x64.zip` fra GitHub Releases, **verificerer SHA-256-tjeksum**, installerer i `%LOCALAPPDATA%\Programs\fang-diskpart`, tilføjer mappen til bruger-`PATH` og opretter en Startmenu-genvej.

## Formelt verificeret Fang-kerne (`fang/*.fg` → `src/verified/*.rs`)

- **`disk_safety.fg` (124 VCs):** Risikoklassifikation, `guard_disk_operation_v2` (dry-run, admin-gate, system-/boot-/pagefile-beskyttelse, BitLocker/crypto-spærre, VSS-advarsel, read-only/offline-spærre, bekræftelsesfrase), mount-sti-, drevbogstavs-, label- og temperaturklassifikation.
- **`partition_math.fg` (73 VCs):** Overflow-sikker alignment, MiB-konvertering, overlap, MBR/GPT-placering (2 TiB MBR-grænse), extend/shrink, FAT32 32 GiB-grænse, cluster-validering, VHD/VHDX-grænser, sikker wipe-chunking og permille-forbrug.
- **`script_parser.fg` (163 VCs):** Case-insensitive ASCII diskpart-kommandoparser, `u64`-parsing og risikoklassifikation.
- **`gpt_crc.fg` (195 VCs):** IEEE 802.3 CRC32 (Fang `std/crc.fg`), MBR `0x55AA`, GPT `EFI PART`-header, `extract_u64_le`, GPT entries CRC32 (`LBA 2–33`) samt **Primær vs. Backup GPT CRC32-verifikation**.
- **`plan_queue.fg` (17 VCs):** Batch-kø-grænser (maks 32), beskyttelses-gate, partitionsantal-simulering og maks-risiko.

## Funktioner i v0.3.0

- **100% native `create_partition_native`** (`IOCTL_DISK_SET_DRIVE_LAYOUT_EX`) + automatisk MBR ghost-oprydning og RAW-disk-afvisning.
- **Smart drevbogstavs-tildeling** inkl. `GetLogicalDrives()` (fanger `G:`/Google Drive og `Z:`/netværksdrev), automatisk udskiftning af gammelt bogstav og `Set-Partition` fallback for uformaterede partitioner.
- **Genbrugt fra `discreaper`:** Crypto/entropi-detektion (`BitLocker`, `LUKS`, `Høj entropi >= 7.85`), fri diskplads-guard (`GetDiskFreeSpaceExW`), ikke-blokerende completion-chime, 4 temaer (`Mørk`, `Lys`, `CRT Grøn`, `Amber`) og selvstændig **HTML-rapporteksport**.
- **USB/Disk-klargøringswizard** (`CLEAN → Konvertér → Opret → Formatér`), **"Formatér med det samme"** i *Opret partition*, Batch-kø ↑/↓-omsortering og **Fang Batch-bekræftelsesmodal** (`RUN QUEUE N OPS`).
- **Live VSS-detektion** (`Win32_ShadowCopy`), **VHD-backing-sti** på diskkort, udvidet **Hex-inspektor** med GPT entries (LBA 2–33) + Backup GPT-match.
- **Udvidet konsol:** `SELECT VDISK`, `ATTACH/DETACH/CREATE/EXPAND/COMPACT VDISK`, `SET ID=`, `GPT ATTRIBUTES=`, historik (Pil op/ned), Tab-autocomplete og `.txt` script-import.
- Gemmer faktisk vinduesstørrelse, tema, sprog (`DA`/`EN`), auto-backup og lyd-indstilling i `%APPDATA%\fang-diskpart\settings.json`.

## Byg & test

```powershell
foreach ($m in 'disk_safety','partition_math','script_parser','gpt_crc','plan_queue') { fang cert --verify "fang/$m.cert.json" }
cargo test
cargo build --release
```
