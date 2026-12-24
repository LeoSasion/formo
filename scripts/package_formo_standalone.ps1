# SPDX-License-Identifier: GPL-3.0-or-later
# Offline-capable Windows packaging. No install, Python host, tags or publication.
[CmdletBinding()]
param(
    [ValidatePattern('^[A-Za-z0-9](?:[A-Za-z0-9_.-]{0,75}[A-Za-z0-9_-])?$')]
    [string] $Label,
    [switch] $WithPlugins,
    [switch] $RequireClean,
    [switch] $Candidate
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
function Get-PreviewRevision([string] $Expected) {
    $head = & git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $head -ne $Expected) { throw 'HEAD changed while preparing the preview.' }
    $dirty = & git status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -ne 0) { throw 'Cannot check source status.' }
    if ($dirty -and $RequireClean) { throw 'Use a clean checkout of the intended commit for the release candidate.' }
    if ($dirty) { return "$head (local changes)" }
    return $head
}

Push-Location -LiteralPath $root
try {
    $target = 'x86_64-pc-windows-gnu'
    if ((& rustc -vV) -notcontains "host: $target" -or ($env:CARGO_BUILD_TARGET -and $env:CARGO_BUILD_TARGET -ne $target)) {
        throw "This preview and its notices target $target."
    }
    $revision = & git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine source revision.' }
    $version = (Get-Content -LiteralPath 'rust/standalone-version.txt' -Raw).Trim()
    if ($version -cnotmatch '^\d+\.\d+\.\d+ Alpha$') { throw 'Review the product version and release notes.' }
    $product = "FORMO $version"
    if ($Candidate) {
        if ($Label) { throw 'A candidate uses its actual product version and commit.' }
        $RequireClean = $true
        $Label = "$($version.Replace(' ', '-'))-Windows-x64-$($revision.Substring(0, 8))"
    }
    $source = Get-PreviewRevision $revision
    $tree = & git rev-parse 'HEAD^{tree}'
    if ($LASTEXITCODE -ne 0 -or $tree -notmatch '^[a-f0-9]{40}$') { throw 'Cannot determine the Git tree.' }
    if (!$Label) { $Label = $revision.Substring(0, 8) }
    $output = Join-Path $root "dist/FORMO-Rust-$Label"
    $zip = "$output.zip"
    $sourceZip = "$output-source.zip"
    $checks = "$output-SHA256SUMS.txt"
    if ((Test-Path -LiteralPath $output) -or (Test-Path -LiteralPath $zip) -or
        ($Candidate -and ((Test-Path -LiteralPath $sourceZip) -or (Test-Path -LiteralPath $checks)))) {
        throw 'Output already exists. Pick a new -Label.'
    }
    $exe = & "$PSScriptRoot/build_formo_workbench.ps1" -Target Desktop -Release -Standalone
    $bin = Split-Path -Parent $exe.Path
    $cli = Join-Path $bin 'tools/formo-cli.exe'
    if ((& $cli --version) -cne $product -or $LASTEXITCODE) { throw 'CLI product version mismatch.' }
    $notices = @('rust/THIRD_PARTY.txt', 'rust/formo_workbench/THIRD_PARTY.txt')
    $covered = @{}
    foreach ($line in (Get-Content -LiteralPath $notices -Encoding UTF8)) {
        if ($line -match '^(\S+) \| ') { $covered[$Matches[1]] = $true }
    }
    $local = @('formo_api', 'formo_core', 'formo_plugin_api', 'formo_plugin_host', 'formo_workbench', 'formo')
    $packages = @(& cargo tree --manifest-path rust/formo_workbench/Cargo.toml --locked --offline --target $target --features standalone --edges 'normal,build' --prefix none --format '{p}')
    if ($LASTEXITCODE -ne 0) { throw 'Cannot verify desktop dependencies.' }
    $packages += @(& cargo tree --manifest-path rust/Cargo.toml -p formo --locked --offline --target $target --edges 'normal,build' --prefix none --format '{p}')
    if ($LASTEXITCODE -ne 0) { throw 'Cannot verify CLI dependencies.' }
    $targetRoot = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $bin))
    $guests = @()
    if ($WithPlugins) {
        $modules = @('formo_wall', 'formo_inspector', 'formo_levels', 'formo_solids', 'formo_wall_tool', 'formo_survey', 'formo_model_info')
        $local += $modules
        $moduleArgs = foreach ($module in $modules) { '-p'; $module }
        $guestTarget = 'wasm32-unknown-unknown'
        & cargo build --manifest-path rust/Cargo.toml --locked --release --target $guestTarget --target-dir $targetRoot @moduleArgs
        if ($LASTEXITCODE -ne 0) { throw 'Cannot build SDK examples.' }
        $packages += @(& cargo tree --manifest-path rust/Cargo.toml --locked --offline --target $guestTarget @moduleArgs --edges 'normal,build' --prefix none --format '{p}')
        if ($LASTEXITCODE -ne 0) { throw 'Cannot verify SDK example dependencies.' }
        # Never include unselected modules that happen to share a build directory.
        $guests = foreach ($module in $modules) {
            (Resolve-Path -LiteralPath (Join-Path $targetRoot "$guestTarget/release/$module.wasm")).Path
        }
        $pluginArgs = foreach ($guest in $guests) { '--plugin'; $guest }
        foreach ($command in 'formo.solid.inset', 'formo.solid.pull', 'formo.solid.divide', 'formo.solid.resize_opening', 'formo.solid.move_partition', 'formo.solid.move_element', 'formo.solid.fill_loops') {
            $found = & $cli schema @pluginArgs --command $command | ConvertFrom-Json
            if ($LASTEXITCODE -ne 0 -or $found.name -ne $command) {
                throw "Check the SDK examples and their build revision. Missing $command."
            }
        }
    }
    foreach ($pkg in ($packages | Where-Object { $_ } | Sort-Object -Unique)) {
        if ($pkg -match '^(?:pyo3(?:-\S+)?|numpy|cpython) v') {
            throw "Unexpected Python dependency in the standalone build: $pkg"
        }
        if ($pkg -notmatch '^(\S+) v(\S+)') { throw "Unknown package $pkg" }
        $key = "$($Matches[1])-$($Matches[2])"
        if ($Matches[1] -notin $local -and !$covered[$key]) {
            throw "Review missing notice for $key in scripts/rust_notices.py."
        }
    }

    [void](New-Item -ItemType Directory -Path $output)
    $examples = Join-Path $output 'examples'
    $info = Join-Path $output 'info'
    $licenses = Join-Path $output 'licenses'
    $tools = Join-Path $output 'tools'
    [void](New-Item -ItemType Directory -Path $examples, $info, $licenses, $tools)
    Copy-Item -LiteralPath $exe.Path -Destination $output
    Copy-Item -LiteralPath $cli -Destination $tools
    $packagedCli = Join-Path $tools 'formo-cli.exe'
    Copy-Item -LiteralPath 'docs/standalone-quickstart.txt' -Destination (Join-Path $output 'START.txt')
    Copy-Item -LiteralPath 'docs/standalone-release.txt' -Destination (Join-Path $info 'RELEASE.txt')
    if ($WithPlugins) {
        $plugins = New-Item -ItemType Directory -Path (Join-Path $output 'plugins')
        Copy-Item -LiteralPath $guests -Destination $plugins.FullName
        Copy-Item -LiteralPath 'docs/standalone-plugins.txt' -Destination (Join-Path $plugins.FullName 'PLUGINS.txt')
        Copy-Item -LiteralPath 'examples/model/tool-wall.json' -Destination $examples
    }
    Copy-Item -LiteralPath 'LICENSE', $notices[0] -Destination $licenses
    Copy-Item -LiteralPath $notices[1] -Destination (Join-Path $licenses 'DESKTOP_THIRD_PARTY.txt')
    Copy-Item -LiteralPath 'resources/components/COMPONENTS.txt' -Destination $licenses
    Copy-Item -Path 'resources/fonts/*-OFL.txt' -Destination $licenses
    Copy-Item -LiteralPath 'tests/data/standalone/painted-profile.fm', 'tests/data/standalone/painted-perimeter.fm',
        'examples/model/pull-down.json', 'examples/model/perimeter-walls.json', 'examples/model/drawn-gable.json',
        'examples/model/divide-face.json' -Destination $examples
    foreach ($name in 'standalone-building', 'free-window', 'two-windows', 'window-niche', 'join-wires', 'span-panels', 'inclined-grid', 'inclined-wire', 'raised-profile', 'sloped-through', 'oblique-placement',
            'directed-rotation', 'inclined-profile', 'scaled-profile') {
        $recipe = Join-Path $examples "$name.json"
        $sample = Join-Path $examples "$name.fm"
        Copy-Item -LiteralPath "examples/model/$name.json" -Destination $recipe
        & $packagedCli run $recipe --output $sample | Out-Null
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $sample)) { throw "Sample failed: $name" }
    }

    # Provide the unedited sheet from each modeling sequence for desktop input.
    foreach ($entry in @(
        @{Recipe='oblique-placement'; Sheet='flat-panel'},
        @{Recipe='inclined-profile'; Sheet='inclined-sheet'},
        @{Recipe='raised-profile'; Sheet='sloping-sheet'}
    )) {
        $recipe = Get-Content -LiteralPath (Join-Path $examples "$($entry.Recipe).json") -Raw | ConvertFrom-Json
        $recipe.steps = @($recipe.steps[0])
        $sheet = Join-Path $examples "$($entry.Sheet).fm"
        $recipe | ConvertTo-Json -Depth 24 -Compress | & $packagedCli run --output $sheet | Out-Null
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $sheet)) { throw "Could not prepare $sheet" }
    }

    # Record the actual ray and rim picks with the public Rust API, then
    # replay the generated recipe in a fresh process of the bundled CLI.
    $room = Join-Path $examples 'connected-room.json'
    $sample = Join-Path $examples 'connected-room.fm'
    & cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml -p formo --release --target $target --target-dir $targetRoot --example connected_room -- $room
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $room)) { throw 'Could not record the connected room.' }
    & $packagedCli run $room --output $sample | Out-Null
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $sample)) { throw 'Connected room replay failed.' }

    $end = Get-PreviewRevision $revision
    if ($end -ne $revision) { $source = $end }
    $profile = if ($WithPlugins) { 'standalone release + optional Rust SDK examples' } else { 'standalone release' }
    @($source, (& rustc --version), $target, $profile, $product, "Tree $tree",
        "Source https://github.com/LeoSasion/formo/tree/$revision") |
        Set-Content -LiteralPath (Join-Path $info 'BUILD.txt') -Encoding ASCII
    # Paths in the checksum file are relative to the extracted package root.
    $entries = Get-ChildItem -LiteralPath $output -Recurse -File | Sort-Object FullName | ForEach-Object {
        $relative = [IO.Path]::GetRelativePath($output, $_.FullName).Replace('\', '/')
        "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $relative"
    }
    $entries | Set-Content -LiteralPath (Join-Path $info 'SHA256SUMS') -Encoding ASCII
    Compress-Archive -LiteralPath $output -DestinationPath $zip
    if ($Candidate) {
        # Source and checksums travel beside the binary. Do not modify Git refs.
        # Keep the build, tests and licenses. The legacy Linux executable and
        # archived benchmark/screenshot evidence are unrelated to this target.
        & git -c core.autocrlf=false archive --format=zip "--prefix=FORMO-$Label-source/" "--output=$sourceZip" $revision -- . `
            ':(exclude)vendor/libredwg/bin' ':(glob,exclude)benchmarks/**/*.zip' ':(glob,exclude)qa/foldline/**/*.zip'
        if ($LASTEXITCODE) { throw 'Could not export the matching source.' }
        $pairs = foreach ($file in ($zip, $sourceZip)) {
            "$((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($file))"
        }
        $pairs | Set-Content -LiteralPath $checks -Encoding ASCII
        Get-Item -LiteralPath $sourceZip, $checks
    }
    Get-Item -LiteralPath (Join-Path $output 'FORMO.exe'), $zip
} finally {
    Pop-Location
}
