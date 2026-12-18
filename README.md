<p align="center">
  <img src="assets/hero.jpg" alt="Skyward Recovery">
</p>

<h1 align="center">Skyward</h1>

<p align="center">
  <b>用 Rust 从零编写的 Android Recovery</b><br>
  解密、安装、在线更新、备份、WLAN、MTP、adb 与 fastbootd，<br>
  运行的是手机自己原厂固件里的驱动和服务。
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024_edition-dea584?logo=rust&logoColor=white" alt="Rust 2024">
  <img src="https://img.shields.io/badge/platform-arm64--v8a-3DDC84?logo=android&logoColor=white" alt="arm64-v8a">
  <img src="https://img.shields.io/badge/version-0.6.1-lightgrey" alt="0.6.1">
  <img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue" alt="AGPL-3.0-or-later">
</p>

<p align="center">
  简体中文 | <a href="README.en-US.md">English</a>
</p>

---

## 这是什么

Skyward 是一个完全用 Rust 写的 recovery，不复用 TWRP 的代码，也不依赖 AOSP 的 recovery 程序。

本仓库是**一加平板 3 Pro**（`iceland`，OP6547L1 / OPD2513）的移植版本，以 ColorOS `OPD2513_17.0.2.300(CN01)` 的原厂 recovery 为底图构建。

系谱：

```
kirklin/skyward  （上游）
      └── Goldzxcbug/skyward  （早期适配）
              └── AHin16/skyward  （一加平板 2 Pro / erhai 的移植）
                      └── 本仓库  （一加平板 3 Pro / iceland）
```

平板形态的部分（横屏双栏界面、触摸旋转、WLAN 冷启动重试）来自 `AHin16/skyward` 的 `erhai` 移植；本仓库在其基础上完成 `iceland` 适配，并修复了 KTZ8869 LED 控制器未被 `backlight.rs` 识别、导致亮度不可调的问题（`oplus,bl-use-ktz8869-ic-ctrl`，与 Pad 2 Pro 的 KTZ8868 同族）。

<p align="center">
  <img src="assets/home.png" width="30%" alt="首页">
  <img src="assets/settings-dark.png" width="30%" alt="深色模式下的设置">
  <img src="assets/time-zone.png" width="30%" alt="时区">
</p>

## 功能

| 功能 | 说明 |
| --- | --- |
| **双系统** | 在手机自身分区中的系统旁边装第二个系统，首页「双系统」切换。详见[双系统如何工作](#双系统如何工作) |
| **解密** | 用锁屏图案或密码解密 data 分区 |
| **安装** | 三种来源、四种安装包。刷机包脚本可用 `7za`、`zstd`、`avbctl`、`resetprop`；分区镜像按内容识别，sparse 自动展开 |
| **在线更新** | 系统和 Skyward 都能在线更新 |
| **备份和恢复** | 系统、应用、照片、IMEI 均可备份；可写名称与备注；跳过的文件会列出 |
| **文件管理** | 直接在 Skyward 里管理手机文件 |
| **终端** | 手机上运行 root shell |
| **连接电脑** | 数据线传文件、刷写分区（MTP / adb / fastbootd） |
| **清除数据** | 每一项都写明会清除哪些内容 |
| **替换原厂 recovery** | 系统发来的请求，Skyward 照常处理 |
| **搜索** | 输入拼音首字母就能找到功能 |
| **高级工具** | 系统出问题时的修复入口 |
| **关于本机** | 电池剩余容量、充电循环等 |
| **重启与槽位** | 重启到系统 / recovery / fastboot / bootloader / EDL，并切换启动槽位 |
| **外观与语言** | 浅色与深色模式；15 种语言（简繁中文、英、土、俄、乌、西、葡巴、印尼、越、德、法、意、波、日） |

系统语言在上述语言之内时，Skyward 启动后使用系统语言，否则用英文。

关于安装细节：

- 分区镜像按内容识别。boot、init_boot、vendor_boot、recovery、dtbo、vbmeta 和整个 super 的镜像各自刷入对应分区；含 erofs / ext4 / f2fs 文件系统的镜像可以刷入当前槽位在 super 中的任意逻辑分区，刷入前会先把这个逻辑分区调整为镜像大小（与 fastbootd 相同）。
- 内容无法识别的镜像按文件名刷入同名分区，例如 `modem.img` 刷入 modem —— 该分区必须在两个槽位各有一份，或者是 super 中的逻辑分区。
- 系统更新尚未合并时，暂不刷入 super 及其中的逻辑分区。

<details>
<summary><b>展开：15 张功能截图</b></summary>

**双系统**

![一台手机可以安装两个系统](slides/zh-CN/out/01-dual-boot.png)

![切换系统只改写两个分区](slides/zh-CN/out/02-dual-boot-partitions.png)

**解密**

![用锁屏图案或密码解密 data 分区](slides/zh-CN/out/03-decrypt.png)

**安装**

![从三个来源安装四种安装包](slides/zh-CN/out/04-install.png)

**在线更新**

![系统和 Skyward 都能在线更新](slides/zh-CN/out/05-updates.png)

**备份和恢复**

![系统、应用、照片和 IMEI 都可以备份](slides/zh-CN/out/06-backup.png)

**文件管理**

![在 Skyward 中管理手机里的文件](slides/zh-CN/out/07-files.png)

**终端**

![手机上就能运行 root shell](slides/zh-CN/out/08-terminal.png)

**连接电脑**

![用数据线连接电脑，传文件和刷写分区](slides/zh-CN/out/09-computer.png)

**清除数据**

![每一项都写明会清除哪些内容](slides/zh-CN/out/10-wipe.png)

**替换原厂 recovery**

![系统发来的请求，Skyward 照常处理](slides/zh-CN/out/11-requests.png)

**搜索**

![输入拼音首字母，就能找到功能](slides/zh-CN/out/12-search.png)

**高级**

![系统出了问题，可以先在这里修复](slides/zh-CN/out/13-tools.png)

**关于本机**

![电池剩余容量和充电循环都能查看](slides/zh-CN/out/14-specs.png)

**没有系统时**

![super 中没有系统，也能装回一个系统](slides/zh-CN/out/15-no-system.png)

</details>

## 支持的机型

| 机型 | 代号 | 测试的系统版本 |
| --- | --- | --- |
| 一加平板 3 Pro | `iceland`（OP6547L1 / OPD2513） | OPD2513_17.0.2.300(CN01) |

其他机型的配置见 `devices/`，支持情况以上游仓库为准。

## 安装

本仓库**只提供源码，不发布预编译镜像**，请先按[从源码构建](#从源码构建)自行构建。

前置条件：已解锁的 bootloader（或有其他刷入手段）。

设备进入 fastboot 模式后，把镜像刷入**当前运行槽位**的 recovery 分区：

```sh
fastboot flash recovery out/iceland-17.0.2.300/skyward-v0.6.1_iceland-OP6547L1-OPD2513_17.0.2.300-CN01.img
fastboot reboot recovery
```

刷入后连接 WLAN，即可在「设置 → Skyward 更新」中更新到新版本，也可以在「安装」页面直接安装新镜像。

打开 **自动重新刷入 Skyward** 后，当系统更新或刷机包覆盖 recovery 分区时，Skyward 会重新刷回这些分区。

> **ADB 调试**默认开启：电脑可通过 USB 使用无需设备端授权的 root shell。可在设置中关闭，重启后沿用该设置；文件传输、ADB sideload 和 fastbootd 不受影响。

## 双系统如何工作

Skyward 可以在手机自身分区中的系统旁边安装第二系统 —— 主系统是 ColorOS 或第三方 ROM 都可以 —— 并在首页「双系统」中切换。

**存储方式**：第二系统的根文件系统是 data 分区中的**一个文件**，文件系统不能移动或删除它，Skyward 直接通过分区读写其中内容；两个系统的启动镜像保存在另一个这样的文件中。

**切换过程**：切换系统只改写下次启动槽位的 boot 和 init_boot 分区。每一步先记录在 `/metadata` 中，切换过程中断电的话，Skyward 下次启动时会完成这次切换。vendor_boot、dtbo、recovery、vbmeta、固件和 super 都保持不变 —— 第二系统使用主系统的 vendor_boot 和 dtbo 启动。

**主系统镜像保护**：其他操作写入启动分区之前，Skyward 会先把主系统的启动镜像写回 —— 安装、切换启动槽位、fastboot、恢复出厂设置，以及备份或恢复启动分区。系统更新尚未合并时，暂不切换到第二系统；备份 data 分区时不包含第二系统。

### 第二系统的安装包

是 zip 文件，和其他安装包一样在「安装」页面安装：

| 文件 | 内容 |
| --- | --- |
| `system.toml` | `id`、`name`、`version`、`filesystem`；`init` 是根文件系统中第一个运行的程序（默认 `/sbin/init`）；`minimum` 是根文件系统至少需要的空间（字节） |
| `boot.img` | bootloader 启动的内核 |
| `rootfs.img` | 根文件系统镜像，格式由 `filesystem` 指定 |
| `init_boot.img` | 仅自带第一阶段 ramdisk 的系统需要 |

### 启动流程

没有自带 `init_boot` 镜像的系统，从 Skyward 生成的 init_boot 镜像启动。其中的程序：

1. 按主系统第一阶段的方式加载第一阶段内核模块，包括模块间的软依赖和内核命令行中给模块的参数；
2. 在 data 分区中找到根文件系统，挂载之后运行其中的 `init`。

启动过程中出现任何错误，都会进入 Skyward（和主系统启动失败时进入 recovery 一样）：它在 misc 中留下原因，把当前槽位 recovery 分区中的 ramdisk 按 bootloader 启动 recovery 时内核解包的方式解包到自己的 ramdisk 上，再交给 Skyward 的第一个程序运行 —— 所以无论 bootloader 怎样处理重启，都能进入 Skyward。

- Skyward 会显示原因；用户在「双系统」中切换之前，下次启动的仍是第二系统。
- 启动长时间没有进展时，该程序改为重启到 recovery；如果手机在交给第二系统之前重启，下次启动时它会在 misc 中看到同样的请求，先进入 Skyward。
- 两种方式都无法进入 Skyward 时，手机停留在出错的地方，不会反复启动同一个系统。

自带第一阶段 ramdisk 的系统可以运行 Skyward 放在 `/skyward/map` 的程序，它把根文件系统映射为块设备并输出设备节点路径。每次切换到第二系统，Skyward 都用自己的程序写入该系统的 init_boot 镜像，因此更新 Skyward 后，第二系统也用新程序启动。

### 从运行中的系统请求切换

在 misc 中写入 `boot-recovery` 和 `--switch_system=installed`（或 `--switch_system=<第二系统的 id>`），然后重启到 recovery。bootloader 仍启动这个槽位的话，Skyward 的程序会在下次启动时于 misc 中看到该请求，先进入 Skyward。

## 从源码构建

### 环境要求

- Python 3.11 或以上、Git
- `rust-toolchain.toml` 指定的 Rust 工具链及 Android 编译目标
- Android NDK **r29**
- `lz4` 命令

### 一加平板 3 Pro

准备 ColorOS `OPD2513_17.0.2.300(CN01)` 的原厂 `recovery.img`；构建脚本会按[固件来源记录](tools/iceland-17.0.2.300-sources.json)中的 SHA256 校验输入。

```sh
python tools/build-iceland-17.0.2.300.py \
  --stock "/path/to/recovery.img" \
  --ndk "/path/to/android-ndk-r29"
```

脚本会编译 `skyward`、`skyward-system-init`、`skyward-pack`，完成打包和静态校验后，把下列文件写入 `out/iceland-17.0.2.300/`：

- `skyward-v0.6.1_iceland-OP6547L1-OPD2513_17.0.2.300-CN01.img`
- `SHA256SUMS`
- `build.log`

设备配置在 [`devices/iceland.toml`](devices/iceland.toml)。

> **签名说明**：镜像按 `avbtool --algorithm NONE` 的格式铺 AVB footer，**不做签名**。仅可用于已关闭校验、或你有其他刷入手段的设备。

### 自动构建与发行

推送 `port` 时，[`build-iceland.yml`](.github/workflows/build-iceland.yml) 会自动编译、打包并校验镜像，
产物作为 artifact 挂在这次运行下（保留 7 天），只做验证，不发布。

发布由 [`release-iceland.yml`](.github/workflows/release-iceland.yml) 手动触发（Actions → Run workflow）：
它取下一个补丁号 `R<N>`，用 [`tools/release-iceland.py`](tools/release-iceland.py) 构建同名镜像，
然后创建 Release，附上镜像和 `SHA256SUMS`。

版本号分两段：

| 段 | 何时变 | 例 |
| --- | --- | --- |
| 基础版本 | 只在同步上游时改，取自 [`tools/iceland-17.0.2.300-sources.json`](tools/iceland-17.0.2.300-sources.json) 的 `upstream.version` | `0.6.1` |
| 补丁后缀 | 每次发行加一，从 `R2` 起（`R1` 是手工构建的那张） | `R2`、`R3`、`R4` |

发行的镜像名带补丁号，例如 `skyward-v0.6.1_iceland-R2-OP6547L1-OPD2513_17.0.2.300-CN01.img`，
界面「关于」显示同一个名字；构建版本写成 `0.6.1-iceland.2` 这样的预发行号，更新检查据此判断新旧。

### 手动打包与调试

不通过脚本时，分别构建打包工具、recovery 与静态的 system-init（以 `devices/iceland.toml` 为例）：

```sh
cargo build --release -p skyward-pack
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

再基于原厂 recovery 打包：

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

## 测试与预览

在电脑上运行测试与代码检查；只在手机上运行的代码按手机目标检查：

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

名称以 `on_the_phone` 开头的测试会创建文件系统、挂载分区、设置加密密钥 —— 这些操作只有手机能完成。把一台已进入 Skyward、数据分区已打开的手机通过 adb 连到电脑，`cargo ndk` 会把每个测试程序推送到手机上运行，测试逐个执行：

```sh
cargo ndk -t arm64-v8a --platform 30 \
  test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab \
  on_the_phone -- --test-threads=1
```

`skyward-preview` 无需手机，在电脑上把页面绘制成 PNG：每个页面完整绘制成长截图的样子，覆盖它可能处于的各种状态，另外还有触摸和动画过程中某些时刻的屏幕。`--lang` 按地区代码选择语言，例如 `en` 或 `zh-Hans`：

```sh
cargo run --release -p skyward-preview -- target/preview --lang zh-Hans
```

## 项目结构

| 路径 | 内容 |
| --- | --- |
| `crates/` | 23 个 crate 的 Cargo workspace（`skyward` 是主程序，其余按职责划分：`skyward-ui`、`skyward-install`、`skyward-backup`、`skyward-mtp`、`skyward-crypto`、`skyward-pack`、`skyward-preview` 等） |
| `devices/` | 各机型的设备配置，一加平板 3 Pro 为 `iceland.toml` |
| `resources/` | 字体与许可文件 |
| `slides/` | 各语言的截图源（`slides/zh-CN/out/`） |
| `tools/` | 构建脚本与固件来源记录 |

## 翻译

每种语言的文字是 `crates/skyward-ui/locales` 里的一个文件，以地区代码命名，例如 `tr.toml`、`pt-BR.toml`。`en.toml` 是参照文件，每条文字上方的注释说明它显示在哪里。

构建时会读取全部文件：缺少某条文字，或者花括号里的名称和英文不一致，构建就会停止。

修正翻译时，直接修改对应语言文件里的文字，再用 `skyward-preview --lang` 把页面按该语言绘制出来检查。每绘制完一个页面，它会列出显示不下的文字：

- `cut short in` —— 以省略号结尾的文字
- `set at 80% in` —— 为了放进按键、按钮或滑动条而缩小了字号的文字
- `past the edge in` —— 超出屏幕的文字
- `overlap in` —— 互相重叠的两段文字

## 致谢

- [kirklin/skyward](https://github.com/kirklin/skyward) —— 上游项目
- [AHin16/skyward](https://github.com/AHin16/skyward) —— 一加平板 2 Pro（`erhai`）的平板移植
- [Goldzxcbug/skyward](https://github.com/Goldzxcbug/skyward) —— 早期适配

## 许可证

[AGPL-3.0-or-later](LICENSE)
