param(
    [ValidateSet('Web', 'Desktop', 'Both')]
    [string] $Target = 'Both',
    [switch] $Release
)

$ErrorActionPreference = 'Stop'
$workbench = Join-Path $PSScriptRoot '../rust/formo_workbench'
$profile = if ($Release) { 'release' } else { 'debug' }
[string[]] $profileArgs = if ($Release) { '--release' } else { @() }
$originalPath = $env:Path

Push-Location -LiteralPath $workbench
try {
    if ($IsWindows -or $env:OS -eq 'Windows_NT') {
        $hostTriple = (& rustc -vV | Select-String '^host: (.+)$').Matches.Groups[1].Value
        if ($hostTriple -like '*-windows-gnu') {
            $sysroot = & rustc --print sysroot
            $bin = Join-Path $sysroot "lib/rustlib/$hostTriple/bin/self-contained"
            $env:Path = "$bin;$env:Path"
        }
    }
    $targetDirectory = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    if ($Target -in @('Desktop', 'Both')) {
        & cargo build --locked @profileArgs
        if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed.' }
        $nativeDirectory = if ($env:CARGO_BUILD_TARGET) {
            Join-Path $targetDirectory $env:CARGO_BUILD_TARGET
        } else { $targetDirectory }
        Write-Output (Resolve-Path -LiteralPath (Join-Path $nativeDirectory "$profile/formo_workbench.exe"))
    }
    if ($Target -in @('Web', 'Both')) {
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
    Pop-Location
}
