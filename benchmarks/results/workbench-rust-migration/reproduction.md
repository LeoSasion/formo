# 复现步骤与交付校验

[验收索引](README.md) · [迁移路线图](../../../docs/workbench-rust-migration.md) · [下载复现包](../workbench-rust-migration-evidence.zip)

**本次交付有两个核对点。** `N143k` 是 250 项统一计时、Python 3.12 反序复测与 141 批迁移的验收点。当前工作区 `E145k` 在此基础上单独修复了两处批量删边逻辑。共用的 `formo_core` 指纹为 `0dcb80c6754ee592`。基线来自本地提交 `dd3ee08465f6594484164d5e25d95022fe6eb7d6`，扩展指纹为 `3226cde6517cb649`。

## 校验复现包

- 文件大小为 66,253,232 字节。ZIP 含 6,214 个有摘要的条目和 `SHA256SUMS`，共 367,103,455 字节的解压数据。测试和重建目录需要额外空间。新建一个较短的空目录解压。
- 整包 SHA-256 为 `a2bdd67990828fa1c3ab14563c395519c87037c2bf2e40675c393edbd85c5059`。先核对文件本身，再核对包内内容。包中没有编译好的扩展，构建时需要 Rust、开发环境依赖、maturin，以及包含基线提交的本地仓库。实际版本见[验收记录](README.md)和包内说明。
- 仓库与 ZIP 共有 139 份主表及相关报告。其中 137 份在统一换行后完全一致。两份报告仅更新了 7 个 `core/history.py` 链接及其对应行号，和当前代码逐行核实。删除修复的 17 份包内文件和 3 个基准驱动均与仓库相同。另有[补丁换行与撤回验证](erase/patch-check.tsv)、[本机 HTTP 复查](erase/http-erase.json)及本页链接的解压后复测记录，均由仓库单独提供。

**说明文件的版本更正。** 从空目录重建和回放时，包内说明误写了 IfcOpenShell 0.8.5。实际使用的是 [0.9.0.post1](runtime-checks.md)，另有 pypdf 6.21.4。交付包更正了这两项依赖说明并指向下方 Windows 检查。除 `README.md` 及其摘要外，其余 6,213 个文件与用于回放的文件逐字节一致。更正后重新解压，复核全部摘要、候选补丁、测试文件、报告和工作区源码。

## Windows GNU 构建前检查

已经能构建 `formo_core` 的环境可以直接进入下一节。下面只针对 `x86_64-pc-windows-gnu`。本次构建的 [Rust 数学函数](../../../rust/formo_core/src/lib.rs#L74)使用与 CPython 一致的 UCRT 入口。生成导入库时需要能正常运行的 `dlltool.exe`、汇编器 `as.exe` 及其运行库。其他 Rust 目标按各自工具链准备。

全新 PowerShell 中，本机默认路径缺少 `dlltool.exe`。只添加 Rust 的 `self-contained` 目录仍然无法启动汇编器。请将本机已安装的、与 64 位 MinGW 匹配的 GNU Binutils 和对应运行库放到本次会话的 PATH 前面，再检查版本。

```powershell
if (rustc -vV | Select-String '^host: x86_64-pc-windows-gnu$') {
    $rustBin = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained'
    $env:Path = "$env:Path;$rustBin"
    foreach ($tool in 'dlltool.exe','as.exe') {
        $exe = (Get-Command -Name $tool -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
        & $exe --version
        if ($LASTEXITCODE) { throw "Cannot run $exe" }
    }
}
```

本次用了本机既有的 `formo-project-store-binutils` 和 `formo-win64-binutils/ucrt64/bin` 两个目录。两项工具均报告版本 `2.47.20260726`。这些临时路径没有写进项目构建配置。复查时保留 Rust 依赖下载缓存，另建空的 Cargo 目标目录和虚拟环境，用 [路线图中的构建命令](../../../docs/workbench-rust-migration.md)直接编译当前源码。新环境导入的扩展指纹吻合，随后复用项目已有的 Python 测试依赖，确认加载的仍是新扩展，运行六个文件共 67 项，全部通过。

### 本机临时工具失效后的重建

上述两个临时目录中的工具后来已不齐全。当前项目的 `.venv/formo-gnu` 中放有从已校验的 ziglang 0.15.2 安装包提取的 `zig.exe`、许可、说明和一个构建用命令文件。它只让 Windows GNU 的 rustc 在生成导入库时使用 `zig dlltool`。默认应用路径和全局 PATH 均未修改。此目录属于本地虚拟环境，不进 Git、安装包或运行时依赖。

如果常规 GNU 工具能用，跳过本节。在本机激活项目虚拟环境后，用以下一行在本次 PowerShell 会话指定生成导入库的工具。建议在没有另设 Rust 编译参数的会话中运行。

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "-Cdlltool=$env:VIRTUAL_ENV\formo-gnu\zig-dlltool.cmd"
```

在其他机器或重新创建虚拟环境后，若也需要这条构建路径，先运行下列命令准备专用目录。命令不会覆盖已有的不同脚本。

```powershell
$toolDir = Join-Path $env:VIRTUAL_ENV 'formo-gnu'
$bridge = Join-Path $toolDir 'zig-dlltool.cmd'
if (!(Test-Path -LiteralPath (Join-Path $toolDir 'ziglang/zig.exe'))) {
    python -m pip install --only-binary=:all: --no-deps --target $toolDir 'ziglang==0.15.2'
    if ($LASTEXITCODE) { throw 'Zig installation failed' }
}
$command = '@"%~dp0ziglang\zig.exe" dlltool %*'
if (!(Test-Path -LiteralPath $bridge)) {
    Set-Content -LiteralPath $bridge -Encoding Ascii -Value $command
}
if ((Get-Content -LiteralPath $bridge -Raw).Trim() -cne $command) { throw 'Unexpected tool script' }
$env:CARGO_ENCODED_RUSTFLAGS = "-Cdlltool=$bridge"
```

在原有临时工具缺失的情况下，从新的空 Cargo 目标目录执行 `maturin build --locked --release -m rust/formo_core/Cargo.toml`。直接从新 wheel 解压并导入扩展，指纹和先前一致，六个文件 67 项通过。以上步骤只检查构建和功能，没有将两种构建工具的耗时拿来对比。

## 解压与重建

以下命令从项目根目录、已激活开发环境的 PowerShell 开始。完整验证桥需要 `rust-anything` 5.3.1。已有同名实验目录时改用新目录。不要在原始 Git 工作区内直接应用这些补丁。

```powershell
$repo = (Get-Location).Path
$file = Join-Path $repo 'benchmarks/results/workbench-rust-migration-evidence.zip'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -ne 'a2bdd67990828fa1c3ab14563c395519c87037c2bf2e40675c393edbd85c5059') { throw 'ZIP SHA-256 mismatch' }
$lab = Join-Path $env:TEMP ('formo-check-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
python -m zipfile -e $file $lab
Push-Location -LiteralPath $lab
python verify_archive.py
python tree_sanity.py --repo $repo
python check_evidence.py --repo $repo
python reproduce.py --repo $repo --build --with-tests A accepted
python prepare_fixtures.py
python verify_erase.py
```

`tree_sanity.py` 检查源树与已安装的扩展。如果只比较源码，追加 `--sources-only`。在全新检出、还没有本次迁移代码的仓库中，只要求能访问基线提交，可跳过工作区比对。构建脚本从 Git 归档恢复各版本，写到解压目录下。命令失败时先处理错误，再继续下一个阶段。

## 验证修改和回放

留在上述解压目录。先复现迁移期间单独授权的图层、材质修复，之后按需运行区域删除验证、生产回放和契约检查。计时需要单独串行执行，复测命令见包内 `README.md`。

```powershell
python verify_corrections.py --repo $repo
python erase_rotations.py --out local-rotations.json
python stacked_faces.py --out local-stacked
python reproduce.py --repo $repo A17d
python reproduce.py --repo $repo --build C68f P79i L80k F99c M121k
python production_checks.py N143k --out local-replays
python production_checks.py N143k --out local-replays --check
python production_checks.py E145k --out local-post-replays
python production_checks.py E145k --out local-post-replays --check
python verify_units.py --record-only
python verify_units.py
python verify_archive.py
Pop-Location
```

## 从空目录实际验证的结果

| 内容 | 交付时核对的范围 |
|---|---|
| 工作区与版本 | 671 个源码版本的补丁全部从 Git 基线还原并核对。迁移版另有 123 个测试与辅助文件。交付版为 125 个。工作区核对了 71 个 Python 文件、44 个 Rust 文件、两份 HTTP 驱动和独立修复。 |
| 原版和迁移版构建 | 以 release 方式编译两份扩展，分别导入核对指纹。另编译五个历史版本用于对照，从 A17d 读取目标解析源码。还原的迁移版选跑 10 个测试文件，207 项通过。 |
| 独立修复 | [图层和材质](standalone-combined.txt)在干净基线上验证。删除的两项修复在两个起点分别单独与叠加验证。重放[1,728 组边界操作与 96 次重合面重开](erase.md)，对照归档几何。 |
| 工作台及共用算法 | 迁移版和交付版各完成 179 组生产回放。逐组退出码、参数、用时见[解压重放](replay-release.tsv)。这些用时包括进程启动和校验，不表示操作耗时。 |
| 独立验证桥 | 91 个单元、99 个函数重新录制并通过完整门禁。172,431 条结果精确匹配，包括 25,387 条预期异常。交付包复跑另生成 4,134 条新输入、4,950 条扰动输入。[交付重验与种子](gate-release.tsv)和[上次重验](gate-recheck.tsv)分别保留，随机新输入的条数可能不同。 |
| 复核完整性 | 所有已列入清单的文件在生产回放和重新录制后再次核对。脚本、源码和归档观测值没有被实验结果覆盖。 |

**为什么要准备小格网和 A17d？** 在先前的空目录试跑中，三组回放缺少输入。绘制与重投影的测试首先访问了 `grid4.igz` 和 `grid8.igz`，目标解析测试还需要 A17d 的两个历史方法。当前脚本显式准备 16 种格网，说明列出 A17d 提取命令。最初的退出码与补齐后单项复跑结果在 `validation/fixture-replay/`。另外，冷导入时已有的 Python 语法警告曾混入回放的标准输出，现在按原样另存标准错误，继续严格核对标准输出。这些属于复现步骤问题，与[最初三项生产回放复核](production-review.md)分别记录。

完整集成环境的跳过项、旧 Qt 限制、DWG 工具版本及未启用的硬件检查仍按[验收范围](validation.md)和[后续复查](erase.md)列明。所有计数按验证范围分别阅读。跨版本与重跑记录有重叠。
