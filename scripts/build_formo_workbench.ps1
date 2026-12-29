param(
    [ValidateSet('Web', 'Desktop', 'Both')]
    [string] $Target = 'Both',
    [switch] $Release,
    [switch] $Standalone,
    [switch] $Benchmark
)

$ErrorActionPreference = 'Stop'
$workbench = Join-Path $PSScriptRoot '../rust/formo_workbench'
$profile = if ($Release) { 'release' } else { 'debug' }
[string[]] $profileArgs = if ($Release) { '--release' } else { @() }
if ($Benchmark) { $profileArgs += @('--features', 'qa-benchmark') }
if ($Standalone) {
    if ($Target -ne 'Desktop') { throw 'Use -Target Desktop for the standalone build.' }
    $profileArgs += @('--features', 'standalone', '--bin', 'formo_workbench')
}
$originalPath = $env:Path
$originalStrip = $env:CARGO_PROFILE_RELEASE_STRIP
$originalCheckout = $env:FORMO_CHECKOUT_ROOT

Push-Location -LiteralPath $workbench
try {
    # Also cover worktrees using an explicit target directory without .cargo/config.toml.
    $env:FORMO_CHECKOUT_ROOT = (Resolve-Path -LiteralPath '../..').Path
    if ($IsWindows -or $env:OS -eq 'Windows_NT') {
        $hostTriple = (& rustc -vV | Select-String '^host: (.+)$').Matches.Groups[1].Value
        if ($hostTriple -like '*-windows-gnu') {
            $sysroot = & rustc --print sysroot
            $bin = Join-Path $sysroot "lib/rustlib/$hostTriple/bin/self-contained"
            # Prefer the configured MinGW toolchain. A bundled dlltool
            # without its assembler cannot link the native MCP dependencies.
            $env:Path = "$env:Path;$bin"
        }
    }
    # Follow Cargo's project configuration and any explicit build override.
    $metadata = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve the Cargo output directory.' }
    $targetDirectory = ($metadata | ConvertFrom-Json).target_directory
    if (!$targetDirectory) { throw 'Cargo returned no output directory.' }
    if ($Target -in @('Desktop', 'Both')) {
        # The CLI and desktop use different manifests. Keep their binaries together.
        $nativeTarget = $env:CARGO_BUILD_TARGET
        if ($Standalone -and !$nativeTarget) { $nativeTarget = $hostTriple }
        $nativeArgs = @('--target-dir', $targetDirectory)
        if ($nativeTarget) { $nativeArgs += @('--target', $nativeTarget) }
        if ($Standalone -and $Release) {
            # Omit COFF symbols only from standalone release binaries.
            $env:CARGO_PROFILE_RELEASE_STRIP = 'symbols'
        }
        & cargo build --locked @nativeArgs @profileArgs
        if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed.' }
        # Keep the native MCP host next to the desktop binary. The benchmark
        # feature belongs to the GUI alone.
        [string[]] $cliArgs = if ($Release) { '--release' } else { @() }
        & cargo build --locked --manifest-path ../Cargo.toml -p formo @nativeArgs @cliArgs
        if ($LASTEXITCODE -ne 0) { throw 'Native MCP host build failed.' }
        $nativeDirectory = if ($nativeTarget) {
            Join-Path $targetDirectory $nativeTarget
        } else { $targetDirectory }
        # A Windows GNU link can succeed while the CLI fails at startup.
        # Only execute locally runnable builds. Do not start a desktop session.
        if ($hostTriple -and (!$env:CARGO_BUILD_TARGET -or $env:CARGO_BUILD_TARGET -eq $hostTriple)) {
            $nativeCli = (Resolve-Path -LiteralPath (Join-Path $nativeDirectory "$profile/formo.exe")).Path
            & $nativeCli --help | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Native MCP host startup failed ($LASTEXITCODE). Check the Windows linker and dlltool." }
        }
        $desktop = Join-Path $nativeDirectory "$profile/formo_workbench.exe"
        if ($Standalone) {
            # Cargo's formo.exe is the CLI. Keep the Windows desktop name in a
            # separate directory because the filesystem folds case.
            $stage = Join-Path $nativeDirectory "$profile/standalone"
            [void](New-Item -ItemType Directory -Path (Join-Path $stage 'tools') -Force)
            Copy-Item -LiteralPath (Join-Path $nativeDirectory "$profile/formo.exe") -Destination (Join-Path $stage 'tools/formo-cli.exe')
            Copy-Item -LiteralPath $desktop -Destination (Join-Path $stage 'FORMO.exe')
            $desktop = Join-Path $stage 'FORMO.exe'
        }
        Write-Output (Resolve-Path -LiteralPath $desktop)
    }
    if ($Target -in @('Web', 'Both')) {
        # Prepare the embedded subset before cargo reads it and publish the
        # remaining glyphs alongside the Web bundle. Desktop needs no fontTools.
        $python = if ($env:FORMO_PYTHON) { $env:FORMO_PYTHON }
            elseif (Test-Path -LiteralPath '../../.venv/Scripts/python.exe') { '../../.venv/Scripts/python.exe' }
            elseif (Test-Path -LiteralPath '../../.venv/bin/python') { '../../.venv/bin/python' }
            elseif ($IsWindows -or $env:OS -eq 'Windows_NT') { 'python' }
            else { 'python3' }
        & $python (Join-Path $PSScriptRoot 'workbench_web_fonts.py') | Out-Host
        if ($LASTEXITCODE -ne 0) { throw 'Web font generation failed.' }
        # Keep the dev profile's diagnostics and optimize the Web workbench code.
        $wasmCodegenArgs = if ($Release) { @() } else { @('--', '-C', 'opt-level=2') }
        & cargo rustc --locked --lib --crate-type cdylib --target wasm32-unknown-unknown @profileArgs @wasmCodegenArgs
        if ($LASTEXITCODE -ne 0) { throw 'WebAssembly build failed.' }
        New-Item -Path dist -ItemType Directory -Force | Out-Null
        $wasm = Join-Path $targetDirectory "wasm32-unknown-unknown/$profile/formo_workbench.wasm"
        & wasm-bindgen --target web --remove-name-section --out-dir dist $wasm
        if ($LASTEXITCODE -ne 0) { throw 'wasm-bindgen failed. Use the version in Cargo.lock.' }
        Copy-Item -LiteralPath index.html -Destination dist
        Copy-Item -LiteralPath '../../resources/icons/formo.ico' -Destination dist
        Copy-Item -Path '../../resources/fonts/*-OFL.txt' -Destination dist
    }
} finally {
    $env:Path = $originalPath
    $env:CARGO_PROFILE_RELEASE_STRIP = $originalStrip
    $env:FORMO_CHECKOUT_ROOT = $originalCheckout
    Pop-Location
}
