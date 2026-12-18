<p align="center">
  <img src="assets/hero.jpg" alt="Skyward Recovery">
</p>

<h1 align="center">Skyward</h1>

<p align="center">
  <b>An Android recovery written in Rust, from scratch</b><br>
  Decryption, installs, OTA updates, backup, Wi-Fi, MTP, adb and fastbootd —<br>
  running the drivers and services from the phone's own stock firmware.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024_edition-dea584?logo=rust&logoColor=white" alt="Rust 2024">
  <img src="https://img.shields.io/badge/platform-arm64--v8a-3DDC84?logo=android&logoColor=white" alt="arm64-v8a">
  <img src="https://img.shields.io/badge/version-0.6.1-lightgrey" alt="0.6.1">
  <img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue" alt="AGPL-3.0-or-later">
</p>

<p align="center">
  <a href="README.md">简体中文</a> | English
</p>

---

## What this is

Skyward is a recovery written entirely in Rust. It reuses no code from TWRP and does not depend on AOSP's recovery program.

This repository is the port for the **OnePlus Pad 3 Pro** (`iceland`, OP6547L1 / OPD2513), built on top of the ColorOS `OPD2513_17.0.2.300(CN01)` stock recovery.

Lineage:

```
kirklin/skyward  (upstream)
      └── Goldzxcbug/skyward  (early port)
              └── AHin16/skyward  (OnePlus Pad 2 Pro / erhai port)
                      └── this repository  (OnePlus Pad 3 Pro / iceland)
```

The tablet parts — landscape two-column UI, touch rotation, Wi-Fi cold-start retries — come from `AHin16/skyward`'s `erhai` port. This repository carries that work forward to `iceland`, and fixes the KTZ8869 LED controller going unrecognised by `backlight.rs`, which left brightness unadjustable (`oplus,bl-use-ktz8869-ic-ctrl`, the same family as the Pad 2 Pro's KTZ8868).

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

## Features

| Feature | What it does |
| --- | --- |
| **Dual boot** | Install a second system beside the one in the phone's own partitions, and switch from **Dual boot** on the home page. See [How dual boot works](#how-dual-boot-works) |
| **Decryption** | Decrypt the data partition with the screen lock pattern or password |
| **Installing** | Four kinds of packages from three places. Install scripts get `7za`, `zstd`, `avbctl` and `resetprop`; partition images are told by what they hold, and sparse images are expanded |
| **Online updates** | Update both the system and Skyward online |
| **Backup and restore** | Back up the system, apps, photos and IMEI, with an editable name and note; skipped files are listed afterwards |
| **File manager** | Manage the phone's files inside Skyward |
| **Terminal** | Run a root shell right on the phone |
| **Connecting a computer** | Move files and flash partitions over USB (MTP / adb / fastbootd) |
| **Wiping data** | Every choice says what it wipes |
| **Replacing the stock recovery** | Skyward does what the system asks |
| **Search** | Type a few letters to find a feature |
| **Advanced** | When something breaks, fix it here first |
| **About phone** | Battery health, charge cycles and more |
| **Reboot and slots** | Reboot to system, recovery, fastboot, bootloader or EDL, and switch slots |
| **Look and language** | Light and dark themes; 15 languages (Simplified and Traditional Chinese, English, Türkçe, Русский, Українська, Español, Português (Brasil), Bahasa Indonesia, Tiếng Việt, Deutsch, Français, Italiano, Polski, 日本語) |

Skyward starts in the system's language where it speaks it, and in English otherwise.

On installing:

- A partition image is told by what it holds. Images of boot, init_boot, vendor_boot, recovery, dtbo, vbmeta and of a whole super each go to their own partition. One that holds an erofs, ext4 or f2fs filesystem goes to any logical partition the running slot has in super, which is first made as large as the image, as fastbootd makes it.
- An image that tells nothing of itself goes to the partition its file is named after, as `modem.img` goes to modem — where the phone has that partition in both slots or as a logical one in super.
- While a system update waits to be merged, super and the logical partitions in it are not flashed.

<details>
<summary><b>Expand: 15 feature screenshots</b></summary>

**Dual boot**

![One phone holds two systems](slides/en/out/01-dual-boot.png)

![A switch rewrites only two partitions](slides/en/out/02-dual-boot-partitions.png)

**Decryption**

![Decrypt data with the screen lock](slides/en/out/03-decrypt.png)

**Installing**

![Four kinds of packages from three places](slides/en/out/04-install.png)

**Online updates**

![Update the system and Skyward online](slides/en/out/05-updates.png)

**Backup and restore**

![Back up the system, apps, photos and IMEI](slides/en/out/06-backup.png)

**File manager**

![Manage the phone's files in Skyward](slides/en/out/07-files.png)

**Terminal**

![Run a root shell right on the phone](slides/en/out/08-terminal.png)

**Connecting a computer**

![Move files and flash partitions over USB](slides/en/out/09-computer.png)

**Wiping data**

![Every choice says what it wipes](slides/en/out/10-wipe.png)

**Replacing the stock recovery**

![Skyward does what the system asks](slides/en/out/11-requests.png)

**Search**

![Type a few letters to find a feature](slides/en/out/12-search.png)

**Advanced**

![When something breaks, fix it here first](slides/en/out/13-tools.png)

**About phone**

![Check battery health and charge cycles](slides/en/out/14-specs.png)

**Without a system**

![Skyward starts even without a system](slides/en/out/15-no-system.png)

</details>

## Supported devices

| Device | Codename | Tested system version |
| --- | --- | --- |
| OnePlus Pad 3 Pro | `iceland` (OP6547L1 / OPD2513) | OPD2513_17.0.2.300(CN01) |

Configurations for other devices live in `devices/`; support for them is the upstream repository's.

## Installing Skyward

This repository carries **source only and publishes no prebuilt images**. Build one first as described under [Building from source](#building-from-source).

Prerequisite: an unlocked bootloader, or another way to flash.

Put the phone in fastboot mode and flash the image to the recovery partition of **the slot it runs from**:

```sh
fastboot flash recovery out/iceland-17.0.2.300/skyward-v0.6.1_iceland-OP6547L1-OPD2513_17.0.2.300-CN01.img
fastboot reboot recovery
```

Afterwards, connect to Wi-Fi and update from **Settings → Skyward update**, or install a newer image straight from the Install page.

With **Flash Skyward again** on, a system update or a zip that writes over the recovery partitions gets Skyward back in them.

> **ADB debugging** is on by default and offers a root shell over USB without on-device authorization. Settings remembers whether it is enabled. File transfer, ADB sideload and fastbootd remain available with debugging off.

## How dual boot works

Skyward installs a second system beside the one in the phone's own partitions — whether that is ColorOS or a custom ROM — and switches between them from **Dual boot** on its home page.

**How it is stored.** The second system's root is a file in the data partition that the filesystem may neither move nor delete, read and written through the partition itself; the boot images of both systems are kept in another such file.

**How a switch works.** A switch writes only the boot and init_boot partitions of the slot that starts next, and keeps each step on `/metadata` first, so a switch cut off by a loss of power is finished when Skyward next starts. vendor_boot, dtbo, recovery, vbmeta, the firmware and super stay as they are, and the second system starts with the installed system's vendor_boot and dtbo.

**How the installed system is protected.** Before anything else writes the boot partitions, Skyward puts the installed system's boot images back: an install, a slot switch, fastboot, a factory reset, and a backup or restore of the boot partitions. The second system waits while a system update is still to be merged, and backups of the data partition leave it out.

### The second system's package

It is a zip, installed on the Install page as any other package is:

| File | What it holds |
| --- | --- |
| `system.toml` | `id`, `name`, `version` and `filesystem`; `init`, the program the root starts with, `/sbin/init` unless given; `minimum`, the least room the root takes, in bytes |
| `boot.img` | The kernel the bootloader starts |
| `rootfs.img` | The root filesystem's image, of the `filesystem` named |
| `init_boot.img` | Only for a system with a first ramdisk of its own |

### How it starts

A system without an init_boot image of its own starts from one Skyward makes. Its program:

1. loads the installed system's first-stage kernel modules the way that system's first stage loads them, with their soft dependencies and the settings the kernel command line gives them;
2. finds the root in the data partition, mounts it and starts `init` there.

If anything stops it, it brings Skyward up, as a failed start of the installed system ends in the recovery: it leaves the reason in misc, unpacks the ramdisk of the slot's recovery partition over its own, as the kernel unpacks it when the bootloader starts the recovery, and hands over to Skyward's first program — so Skyward comes up however the bootloader treats a restart.

- Skyward shows why, and the second system still starts next until the user switches on Dual boot.
- A start that stops moving restarts into the recovery instead; a phone restarted before the hand-over finds the same request in misc at its next start, which brings Skyward up before anything else.
- Where Skyward comes up neither way, the phone stays where it stopped, and never starts the same system again and again.

A system with a first ramdisk of its own finds Skyward's program at `/skyward/map`, which lays the root out as a block device and prints its node. Each switch to the second system writes its init_boot image with the program of the Skyward that switches, so an updated Skyward starts it with the new program.

### Switching from a running system

Write `boot-recovery` with `--switch_system=installed`, or `--switch_system=` and the second system's `id`, to misc, and restart into recovery. Where the bootloader starts the slot again — as the 13 Ultra's can with a USB cable in — Skyward's program finds the request in misc at the next start and brings Skyward up before anything else.

## Building from source

### Requirements

- Python 3.11 or newer, and Git
- The Rust toolchain named in `rust-toolchain.toml`, with the Android targets
- Android NDK **r29**
- The `lz4` command

### OnePlus Pad 3 Pro

Use the original `recovery.img` from ColorOS `OPD2513_17.0.2.300(CN01)`; the build script checks its SHA-256 against the [firmware record](tools/iceland-17.0.2.300-sources.json).

```sh
python tools/build-iceland-17.0.2.300.py \
  --stock "/path/to/recovery.img" \
  --ndk "/path/to/android-ndk-r29"
```

The script builds `skyward`, `skyward-system-init` and `skyward-pack`, packs the image, statically verifies it, and writes to `out/iceland-17.0.2.300/`:

- `skyward-v0.6.1_iceland-OP6547L1-OPD2513_17.0.2.300-CN01.img`
- `SHA256SUMS`
- `build.log`

The device configuration is [`devices/iceland.toml`](devices/iceland.toml).

> **On signing:** the image carries an `avbtool --algorithm NONE` AVB footer and is **not signed**. Use it only where verification is disabled, or where you have another way to flash it.

### Automatic builds and releases

Every push to `port` runs [`build-iceland.yml`](.github/workflows/build-iceland.yml), which compiles,
packs and verifies the image and keeps it as an artifact of that run for 7 days. It publishes nothing.

Publishing is manual: run [`release-iceland.yml`](.github/workflows/release-iceland.yml) from the
Actions page. It takes the next patch number `R<N>`, builds the image named with it through
[`tools/release-iceland.py`](tools/release-iceland.py), and creates the release carrying the image
and its `SHA256SUMS`.

The version has two parts:

| Part | When it moves | Example |
| --- | --- | --- |
| Base version | Only when the branch takes in a new upstream release, read from `upstream.version` in [`tools/iceland-17.0.2.300-sources.json`](tools/iceland-17.0.2.300-sources.json) | `0.6.1` |
| Patch suffix | One up with every published build, starting at `R2` (`R1` was the hand-made image) | `R2`, `R3`, `R4` |

A release image is named like `skyward-v0.6.1_iceland-R2-OP6547L1-OPD2513_17.0.2.300-CN01.img`
and the About page shows the same name; the build version is a pre-release such as `0.6.1-iceland.2`,
which is what the update check compares releases by.

### Manual builds and debugging

Without the script, build the packer, the recovery and the static system-init separately (shown with `devices/iceland.toml`):

```sh
cargo build --release -p skyward-pack
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

Then pack on top of the stock recovery:

```sh
target/release/skyward-pack recovery \
  --stock /path/to/recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/iceland.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --omit-oplus-ui \
  --out target/skyward-iceland.img
```

## Tests and preview

Tests and lints run on the computer; what runs only on the phone is linted for it:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

The tests whose names start with `on_the_phone` make filesystems, mount them and set encryption keys — which only a phone does. With a phone already in Skyward attached over adb and its data partition open, `cargo ndk` pushes each test program to the phone and runs it there, one test at a time:

```sh
cargo ndk -t arm64-v8a --platform 30 \
  test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab \
  on_the_phone -- --test-threads=1
```

`skyward-preview` draws the pages on the computer as PNG files, without a phone: each page whole, as a long screenshot shows it, in the states it can be in, and the screen at moments of touches and motion. `--lang` picks the language by a locale such as `en` or `zh-Hans`:

```sh
cargo run --release -p skyward-preview -- target/preview --lang zh-Hans
```

## Repository layout

| Path | What it holds |
| --- | --- |
| `crates/` | The Cargo workspace of 23 crates (`skyward` is the main program; the rest are split by job: `skyward-ui`, `skyward-install`, `skyward-backup`, `skyward-mtp`, `skyward-crypto`, `skyward-pack`, `skyward-preview` and so on) |
| `devices/` | Per-device configurations; the OnePlus Pad 3 Pro is `iceland.toml` |
| `resources/` | Fonts and their licences |
| `slides/` | Screenshot sources per language (`slides/en/out/`) |
| `tools/` | Build scripts and the firmware record |

## Translations

Each language's texts are one file in `crates/skyward-ui/locales`, named by its locale: `tr.toml`, `pt-BR.toml`. `en.toml` is the reference, with a comment on where each text shows.

The build reads every file and stops on a text that is missing, or that names a value in braces the English text does not.

To correct a translation, change its text in the language's file, then draw the pages in that language with `skyward-preview --lang`. With each page, it says which texts did not fit their place:

- `cut short in` — a text that ends in an ellipsis
- `set at 80% in` — a label set smaller to fit its key, button or slider
- `past the edge in` — a text that runs off the screen
- `overlap in` — two texts that run into each other

## Credits

- [kirklin/skyward](https://github.com/kirklin/skyward) — upstream
- [AHin16/skyward](https://github.com/AHin16/skyward) — the OnePlus Pad 2 Pro (`erhai`) tablet port
- [Goldzxcbug/skyward](https://github.com/Goldzxcbug/skyward) — the early port

## License

[AGPL-3.0-or-later](LICENSE)
