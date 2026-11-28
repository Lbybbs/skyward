# 本 fork 的用法

这个 fork 在 `port` 分支上带着一加平板 3 Pro（`iceland`）的适配，以及适配过程中
发现的一组通用修复。上游是 [kirklin/skyward](https://github.com/kirklin/skyward)。

## 分支与远端

| 名字 | 指向 | 用途 |
| --- | --- | --- |
| `upstream` | `kirklin/skyward` | 上游，只读 |
| `origin` | 自己的 fork | 推自己的改动 |
| `port` | 本分支 | 平板适配 + 通用修复 |

## 同步上游

自动：`.github/workflows/sync-upstream.yml` 每天 03:17（北京时间）把上游 `main`
合并进 `port`，合并成功后再按需构建镜像。也可以手动触发（Actions → Sync upstream）。

手动（本地）：

```sh
git fetch upstream main
git checkout port
git merge upstream/main          # 冲突就解决后 commit
git push origin port
```

## 工作流一览

| 工作流 | 触发 | 作用 |
| --- | --- | --- |
| `build-iceland.yml` | 推送 `port`（只在该机型相关文件变动时）、手动、被同步工作流调用 | 只用仓库内的底包资产，构建 `skyward-iceland.img` 并上传 artifact |
| `sync-upstream.yml` | 每天 03:17（北京时间）、手动 | 把上游 `main` 合并进 `port`，然后触发一次 `build-iceland` |
| `build.yml`（上游自带） | 已停用 | 原本为 `devices/` 下每个机型构建；它依赖厂商的临时下载链接，会因过期而失败 |

取产物：Actions → 对应运行 → Artifacts，或

```sh
gh run download --repo Lbybbs/skyward --name skyward-iceland
```

## 底包（stock）从哪来

厂商的 OTA 下载链接是**带签名的临时链接**，过期就 403，所以 CI 不用它，而是用
本仓库 Release `stock-iceland` 里的资产 `recovery-stock-iceland.img`，构建前核对 SHA-256。

换底包时改三处：

1. 把新的原厂 recovery 传到该 Release（替换资产）；
2. `.github/workflows/build-iceland.yml` 里的 `STOCK_SHA256`；
3. `devices/iceland.toml` 的 `[stock] recovery`（本地 `skyward-pack stock` 仍按它校验）。

## 构建镜像

CI 已经包了这一步：`.github/workflows/build.yml`（上游自带）会从设备配置里的
`[stock] package` 只下载底包中的 recovery 分区并校验 SHA-256，然后构建装好的镜像，
作为 artifact 上传。

手动跑一次单机型：

```sh
gh workflow run build.yml --ref port -f device=iceland
```

本地构建：

```sh
export ANDROID_NDK_HOME=/path/to/android-ndk
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
cargo build --release -p skyward-pack

./target/release/skyward-pack stock --config devices/iceland.toml --out out/stock.img
./target/release/skyward-pack recovery \
  --stock out/stock.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/iceland.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out out/skyward-iceland.img
```

## 适配另一台设备

1. 照 `devices/iceland.toml` 写一份 `devices/<代号>.toml`，关键是 `[stock]` 里的
   底包地址与 recovery 分区的 SHA-256；
2. 推上来，CI 会自动为它构建；
3. 需要新能力（新的 weaver、新的 TEE、新的显示怪癖）时再改代码，改动集中在
   `crates/skyward-programs/src/secure.rs`（服务如何被找出并启动）与
   `crates/skyward/src/`（恢复环境本身）。

## 这一支与原版的行为差异

- 新增 `devices/iceland.toml`；
- 打包器能处理 `vendor_boot`（recovery 片段直接在里面的机型）；
- 打包器新增 `--prop`、`--account`、`--bootconfig` 与 `take`（从 OTA 里取单个分区）；
- binder 层会兼容「服务目录按另一份 libbinder 编译」的机型，并清掉驱动留下的
  过期应答；
- 高级设置里多了一个「详细日志」开关，用来排查钥匙服务为什么不答话。
