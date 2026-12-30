# SPDX-License-Identifier: GPL-3.0-or-later
#Requires -Version 7.2
# Exercise a trusted local Windows release ZIP. This script never opens a GUI.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Archive,
    [Parameter(Mandatory)] [ValidatePattern('^[0-9a-f]{40}$')] [string] $Revision,
    [ValidatePattern('^[0-9a-f]{64}$')] [string] $Sha256,
    [switch] $WithPlugins
)

$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'The standalone preview targets Windows x64.' }
$zip = (Resolve-Path -LiteralPath $Archive).Path
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
if ($Sha256 -and $Sha256 -ne $hash) { throw 'Archive digest mismatch.' }
$trial = Join-Path ([IO.Path]::GetTempPath()) "formo-smoke-$([guid]::NewGuid().ToString('N'))"
[void](New-Item -ItemType Directory -Path $trial)
Expand-Archive -LiteralPath $zip -DestinationPath $trial
$roots = @(Get-ChildItem -LiteralPath $trial -Force)
if ($roots.Count -ne 1 -or !$roots[0].PSIsContainer) { throw 'Expected one release directory.' }
$bundle = $roots[0].FullName
$manifest = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $bundle 'info/SHA256SUMS')) {
    if ($line -notmatch '^([0-9a-f]{64})  ((?:[a-z]+/)?[a-z0-9_-][a-z0-9_.-]*)$') { throw 'Invalid checksum line.' }
    $manifest.Add($Matches[2], $Matches[1])
}
$files = @(Get-ChildItem -LiteralPath $bundle -Force -File -Recurse)
$paths = @($files | ForEach-Object { [IO.Path]::GetRelativePath($bundle, $_.FullName).Replace('\', '/') })
$paths = @($paths | Where-Object { $_ -cne 'info/SHA256SUMS' })
if ($paths.Count -ne $manifest.Count) { throw 'Unexpected release inventory.' }
foreach ($path in $paths) {
    $file = Get-Item -LiteralPath (Join-Path $bundle $path)
    if ($file.PSIsContainer -or $file.Length -eq 0 -or
        (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $manifest[$path]) {
        throw "Unlisted, empty or damaged entry $path"
    }
}
$expected = @(
    'info/BUILD.txt', 'START.txt', 'info/RELEASE.txt', 'licenses/LICENSE', 'licenses/THIRD_PARTY.txt', 'licenses/DESKTOP_THIRD_PARTY.txt',
    'licenses/COMPONENTS.txt', 'licenses/Inter-OFL.txt', 'licenses/Source-Han-Sans-OFL.txt', 'licenses/Source-Han-Serif-OFL.txt',
    'FORMO.exe', 'tools/formo-cli.exe', 'examples/standalone-building.json', 'examples/standalone-building.fm',
    'examples/painted-perimeter.fm', 'examples/painted-profile.fm', 'examples/perimeter-walls.json', 'examples/drawn-gable.json',
    'examples/pull-down.json', 'examples/divide-face.json', 'examples/free-window.json', 'examples/free-window.fm', 'examples/two-windows.json', 'examples/two-windows.fm',
    'examples/window-niche.json', 'examples/window-niche.fm', 'examples/connected-room.json', 'examples/connected-room.fm',
    'examples/join-wires.json', 'examples/join-wires.fm', 'examples/raised-profile.json', 'examples/raised-profile.fm', 'examples/sloping-sheet.fm',
    'examples/sloped-through.json', 'examples/sloped-through.fm', 'examples/span-panels.json', 'examples/span-panels.fm',
    'examples/inclined-grid.json', 'examples/inclined-grid.fm', 'examples/flat-panel.fm', 'examples/oblique-placement.json', 'examples/oblique-placement.fm',
    'examples/directed-rotation.json', 'examples/directed-rotation.fm', 'examples/inclined-profile.json', 'examples/inclined-profile.fm', 'examples/inclined-sheet.fm',
    'examples/scaled-profile.json', 'examples/scaled-profile.fm', 'examples/inclined-wire.json', 'examples/inclined-wire.fm'
)
$profile = 'standalone release'
if ($WithPlugins) {
    $profile += ' + optional Rust SDK examples'
    $expected += @('examples/tool-wall.json', 'plugins/PLUGINS.txt', 'plugins/formo_wall_tool.wasm', 'plugins/formo_wall.wasm',
        'plugins/formo_inspector.wasm', 'plugins/formo_solids.wasm', 'plugins/formo_levels.wasm', 'plugins/formo_survey.wasm',
        'plugins/formo_model_info.wasm')
}
# Check the PE subsystem before launching anything. A swapped GUI would hang a CLI test.
foreach ($pair in @(@('FORMO.exe', 2), @('tools/formo-cli.exe', 3))) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead((Join-Path $bundle $pair[0])))
    try {
        $reader.BaseStream.Position = 60
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected Windows x64 executable.' }
        $reader.BaseStream.Position += 18 + 68
        if ($reader.ReadUInt16() -ne $pair[1]) { throw "Wrong Windows subsystem for $($pair[0])" }
    } finally { $reader.Dispose() }
}
if (Compare-Object -CaseSensitive $expected $paths) { throw 'Release contents differ from the expected profile.' }
$credits = Get-Content -Raw -LiteralPath (Join-Path $bundle 'licenses/COMPONENTS.txt') -Encoding utf8
foreach ($entry in 'sofa.png', 'banco.png', 'fuente.png', 'arbol.png', 'abedul.png', 'chica.png', 'pickup.png', 'suv.png',
    'Blend Swap', 'Kator Legaz', 'Pndrdm & Emmanuel Puybaret', 'Ola-Kristian Hoff', 'Reallusion', 'Scopia',
    'https://creativecommons.org/publicdomain/zero/1.0/', 'https://creativecommons.org/licenses/by/4.0/',
    'https://artlibre.org/licence/lal/en/') {
    if (!$credits.Contains($entry)) { throw "Missing component notice entry: $entry" }
}
$version = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../rust/standalone-version.txt') -Raw).Trim()
if ($version -cnotmatch '^\d+\.\d+\.\d+ Alpha$') { throw 'Invalid standalone version.' }
$build = @(Get-Content -LiteralPath (Join-Path $bundle 'info/BUILD.txt'))
if ($build.Count -ne 7 -or $build[0] -ne $Revision -or $build[1] -notmatch '^rustc ' -or
    $build[2] -ne 'x86_64-pc-windows-gnu' -or $build[3] -ne $profile -or
    $build[4] -cne "FORMO $version" -or $build[5] -notmatch '^Tree [0-9a-f]{40}$' -or
    $build[6] -cne "Source https://github.com/LeoSasion/formo/tree/$Revision") { throw 'Wrong release identity.' }
foreach ($guide in 'START.txt', 'info/RELEASE.txt') {
    $content = Get-Content -Raw -LiteralPath (Join-Path $bundle $guide) -Encoding utf8
    if (!$content.StartsWith($build[4]) -or $content -notmatch 'Windows x64' -or $content -notmatch '独立') {
        throw "Missing product and bilingual guidance in $guide."
    }
}

# Restrict only child processes. Avoid inheriting a developer's plugin list,
# credentials, Python paths, network settings or compiler runtime directories.
function Start-PreviewProcess([string[]] $Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new((Join-Path $bundle 'tools/formo-cli.exe'))
    $start.WorkingDirectory = $bundle
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.Environment.Clear()
    $start.Environment['Path'] = "$env:SystemRoot\System32;$env:SystemRoot"
    $start.Environment['SystemRoot'] = $env:SystemRoot
    $start.Environment['WINDIR'] = $env:SystemRoot
    foreach ($key in @('USERPROFILE','LOCALAPPDATA','APPDATA','TEMP','TMP','FORMO_WORKBENCH_DATA_DIR')) {
        $start.Environment[$key] = $trial
    }
    foreach ($item in $Arguments) { $start.ArgumentList.Add($item) }
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    return [Diagnostics.Process]::Start($start)
}

function Invoke-PreviewCommand {
    param([string[]] $Arguments, [string] $InputJson, [ValidateSet(0, 1, 2)] [int] $ExpectedStatus = 0)
    $process = Start-PreviewProcess -Arguments $Arguments
    try {
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        if ($InputJson) { $process.StandardInput.WriteLine($InputJson) }
        $process.StandardInput.Close()
        $process.WaitForExit()
        $body = $output.GetAwaiter().GetResult()
        $message = $errors.GetAwaiter().GetResult()
        if ($process.ExitCode -ne $ExpectedStatus) {
            throw "Unexpected CLI status $($process.ExitCode) for $Arguments"
        }
        if ($ExpectedStatus -eq 2) {
            if ($body -or $message -notmatch 'Unsupported or damaged FORMO file') {
                throw 'Expected a document read error before command execution.'
            }
            return
        }
        if ($Arguments[0] -in '--version', '--help') { return $body.Trim() }
        $reply = $body | ConvertFrom-Json
        if ($reply.ok -ne ($ExpectedStatus -eq 0)) { throw "Unexpected reply for $Arguments" }
        return $reply
    } finally {
        $process.Dispose()
    }
}

function Invoke-PreviewRpc($Client, [int] $Id, [string] $Name, [hashtable] $Body) {
    $request = @{
        jsonrpc='2.0'; id=$Id; method='tools/call'
        params=@{name=$Name; arguments=$Body}
    } | ConvertTo-Json -Compress -Depth 16
    $Client.StandardInput.WriteLine($request)
    $Client.StandardInput.Flush()
    $line = $Client.StandardOutput.ReadLineAsync()
    if (!$line.Wait(30000)) { throw "MCP request $Id timed out." }
    $reply = $line.Result | ConvertFrom-Json
    if ($reply.id -ne $Id -or !$reply.result.structuredContent) { throw "MCP request $Id failed." }
    return $reply.result.structuredContent
}

function Test-PreviewMcp([bool] $Writable, [string] $File) {
    $arguments = @('mcp')
    if ($Writable) { $arguments += @('--allow-modeling','--allow-save','--output',$File) }
    $client = Start-PreviewProcess -Arguments $arguments
    try {
        $errors = $client.StandardError.ReadToEndAsync()
        $list = @{version=1; action='query'; steps=@(@{op='list'})}
        $before = Invoke-PreviewRpc $client 1 formo_model $list
        if (!$before.ok -or !$before.revision -or $before.results[0].items.Count) { throw 'Expected an empty MCP session.' }
        $edit = @{version=1; action='apply'; base=$before.revision; unit='mm'
            steps=@(@{op='rectangle'; size=@(8000,6000); 'as'='base'})}
        $applied = Invoke-PreviewRpc $client 2 formo_model $edit
        if (!$Writable) {
            $denied = Invoke-PreviewRpc $client 3 save_document @{base=$before.revision}
            $after = Invoke-PreviewRpc $client 4 formo_model $list
            if ($applied.error.code -ne 'permission' -or $denied.error.code -ne 'permission' -or
                $after.revision -ne $before.revision -or $after.results[0].items.Count -or (Test-Path -LiteralPath $File)) {
                throw 'Default MCP session was not read-only.'
            }
        } else {
            if (!$applied.ok -or $applied.events.Count -ne 1 -or $applied.events[0].changes.created.Count -ne 1) {
                throw 'Expected a single committed MCP edit.'
            }
            $conflict = Invoke-PreviewRpc $client 3 formo_model $edit
            $saved = Invoke-PreviewRpc $client 4 save_document @{base=$applied.revision}
            $again = Invoke-PreviewRpc $client 5 save_document @{base=$applied.revision}
            if ($conflict.ok -or $conflict.events.Count -or !$saved.saved -or
                $saved.revision -ne $applied.revision -or $again.error.code -ne 'already_saved') {
                throw 'MCP did not preserve its revision and one-output grant.'
            }
        }
    } finally {
        $client.StandardInput.Close()
        $exited = $client.WaitForExit(30000)
        if (!$exited) { $client.Kill(); $client.WaitForExit() }
        $status = $client.ExitCode
        $client.Dispose()
        if (!$exited -or $status -ne 0) { throw "MCP process failed ($status)." }
    }
}

if ((Invoke-PreviewCommand -Arguments '--version') -cne $build[4]) { throw 'CLI product identity mismatch.' }
if ((Invoke-PreviewCommand -Arguments '--help') -cnotmatch '^formo-cli run ') {
    throw 'Packaged CLI help should identify formo-cli.'
}
$fromMcp = Join-Path $trial 'agent.fm'
Test-PreviewMcp $false $fromMcp
Test-PreviewMcp $true $fromMcp
$checked = Invoke-PreviewCommand -Arguments 'run','--open',$fromMcp -InputJson '{"version":1,"action":"query","steps":[{"op":"list"}]}'
if ($checked.results[0].items.Count -ne 1) { throw 'CLI could not reopen the MCP output.' }

$copy = Join-Path $trial 'copy.fm'
$built = Invoke-PreviewCommand -Arguments 'run','examples/standalone-building.json','--output',$copy
if ($built.events.Count -ne 1 -or $built.events[0].changes.created.Count -ne 8) {
    throw 'Building recipe must commit exactly once and create eight objects.'
}
$query = '{"version":1,"action":"query","steps":[{"op":"list"},{"op":"list_dimensions","limit":8}]}'
foreach ($path in @($copy, (Join-Path $bundle 'examples/standalone-building.fm'))) {
    $opened = Invoke-PreviewCommand -Arguments 'run','--open',$path -InputJson $query
    $items = $opened.results[0].items
    $dims = @($opened.results[1].items.length_m | Sort-Object)
    $columns = @($items | Where-Object prototype_id)
    if ($items.Count -ne 8 -or $dims.Count -ne 3 -or [Math]::Abs($dims[0] - 3.2) -gt 0.00005 -or
        $dims[1] -ne 6 -or $dims[2] -ne 8 -or $columns.Count -ne 3 -or
        @($columns.prototype_id | Sort-Object -Unique).Count -ne 1 -or
        @($items | Where-Object { $_.layer -and $_.material }).Count -ne 8) {
        throw 'Reopened sample lost geometry, dimensions, paint, layers or sharing.'
    }
}
$reject = Join-Path $trial 'rejected.fm'
$broken = Join-Path $trial 'incomplete.fm'
[IO.File]::WriteAllText($broken, '{"scene":')
$before = (Get-FileHash -LiteralPath $broken).Hash
Invoke-PreviewCommand -Arguments 'run','examples/divide-face.json','--open',$broken,'--output',$reject -ExpectedStatus 2
if ((Test-Path -LiteralPath $reject) -or (Get-FileHash -LiteralPath $broken).Hash -ne $before) {
    throw 'Opening damaged input modified a file.'
}
$bad = '{"version":1,"action":"apply","steps":[{"op":"rectangle","size":[8000,6000],"as":"a"},{"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"cut_face","face":0,"ends":[{"edge":0,"parameter":0.5},{"edge":0,"parameter":0.7}]}}]}'
$failed = Invoke-PreviewCommand -Arguments 'run','--output',$reject -InputJson $bad -ExpectedStatus 1
if ($failed.error.code -ne 'diagonal' -or $failed.events.Count -or (Test-Path -LiteralPath $reject)) {
    throw 'Failed batch did not roll back.'
}
$divided = Invoke-PreviewCommand -Arguments 'run','examples/divide-face.json','--output',(Join-Path $trial 'divided.fm')
$mesh = $divided.results[2].geometry
if ($mesh.vertices -ne 6 -or $mesh.edges -ne 7 -or $mesh.faces -ne 2 -or
    $divided.results[3].topology.area_m2 -ne 48) { throw 'Unexpected face division.' }
if ($WithPlugins) {
    $wall = Invoke-PreviewCommand -Arguments 'run','examples/tool-wall.json','--plugin','plugins/formo_wall_tool.wasm','--command','formo.tools.wall'
    if ($wall.events.Count -or $wall.results[-1].geometry.faces -ne 6) { throw 'Unexpected SDK preview.' }
}

# A free extrusion, face partition and through cut share a single object.
$generated = Join-Path $trial 'generated-window.fm'
$window = Invoke-PreviewCommand -Arguments 'run','examples/free-window.json','--output',$generated
$rays = $window.results[7].items
if ($window.events.Count -ne 1 -or $window.events[0].changes.created.Count -ne 1 -or
    $rays.Count -ne 3 -or $null -ne $rays[0] -or $rays[1].face -ne 2 -or
    $rays[2].normal[0] -ne -1 -or [Math]::Abs($rays[2].point[0] - 2.9) -gt 0.00005) {
    throw 'Expected clear opening, solid wall and inward facing reveal.'
}
function Read-OpeningBlock($file, $vertices, $edges, $faces, $volume, $area) {
    $sample = Invoke-PreviewCommand -Arguments 'run','--open',$file -InputJson $query
    $id = $sample.results[0].items[0].id
    if (!$id -or $sample.results[0].items.Count -ne 1) { throw 'Expected a single window block.' }
    $target = @{id = $id}
    $request = @{version=1; action='query'; steps=@(
        @{op='read_meshes'; targets=@($target)}, @{op='inspect'; target=$target}
    )} | ConvertTo-Json -Depth 8 -Compress
    $geometry = Invoke-PreviewCommand -Arguments 'run','--open',$file -InputJson $request
    $mesh = $geometry.results[0].definitions[0]
    $solid = $geometry.results[1].topology
    if ($mesh.points.Count -ne $vertices -or $mesh.edges.Count -ne $edges -or $mesh.faces.Count -ne $faces -or
        !$solid.watertight -or !$solid.consistent_winding -or
        [Math]::Abs($solid.volume_m3 - $volume) -gt 0.00005 -or [Math]::Abs($solid.area_m2 - $area) -gt 0.00005) {
        throw "Window geometry changed on reopen: $file"
    }
    [pscustomobject]@{ Id=$id; Handle=$geometry.results[0].instances[0].handle; Inspect=$request }
}
$packaged = Join-Path $bundle 'examples/free-window.fm'
$null = Read-OpeningBlock $generated 16 24 10 1.95 23.5
$single = Read-OpeningBlock $packaged 16 24 10 1.95 23.5
$windowId = $single.Id
$handle = $single.Handle
$inspectWindow = $single.Inspect
$continued = Join-Path $trial 'continued-window.fm'
$resize = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='edit_topology'; target=@{id=$windowId}; expected=$handle; edit=@{kind='move_opening_edge'; edge=13; distance=-100}}
)}
$argsContinue = @('run','--open',$packaged,'--output')
$success = Invoke-PreviewCommand -Arguments ($argsContinue + $continued) -InputJson ($resize | ConvertTo-Json -Depth 12 -Compress)
$reopened = Invoke-PreviewCommand -Arguments 'run','--open',$continued -InputJson $inspectWindow
if ($success.events.Count -ne 1 -or $success.events[0].changes.updated[0] -ne $windowId -or
    [Math]::Abs($reopened.results[1].topology.volume_m3 - 1.98) -gt 0.00005) {
    throw 'Continued opening edit did not preserve the original block.'
}
$resize.steps[0].edit.distance = -1600
$failed = Invoke-PreviewCommand -Arguments ($argsContinue + $reject) -InputJson ($resize | ConvertTo-Json -Depth 12 -Compress) -ExpectedStatus 1
if ($failed.error.code -ne 'opening_size' -or $failed.events.Count -or (Test-Path -LiteralPath $reject)) {
    throw 'Out-of-bounds opening edit did not roll back.'
}
if ($WithPlugins) {
    $alternative = Join-Path $trial 'sdk-window.fm'
    $plugin = @{action='apply'; arguments=@{handle=$handle; point_mm=@(2900,0,1650); distance_mm=-100}}
    $sdkArgs = $argsContinue + @($alternative,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.resize_opening')
    $result = Invoke-PreviewCommand -Arguments $sdkArgs -InputJson ($plugin | ConvertTo-Json -Depth 12 -Compress)
    if ($result.events.Count -ne 1 -or
        (Get-FileHash -LiteralPath $alternative).Hash -ne (Get-FileHash -LiteralPath $continued).Hash) {
        throw 'Plugin and direct opening edits differ.'
    }
}

# Both rectangular voids belong to one object. The wall between them must
# survive the edit. The edge ordinal below belongs to the packaged example.
$other = Join-Path $trial 'generated-pair.fm'
$pair = Invoke-PreviewCommand -Arguments 'run','examples/two-windows.json','--output',$other
$hits = $pair.results[9].items
if ($pair.events.Count -ne 1 -or $pair.events[0].changes.created.Count -ne 1 -or
    $hits.Count -ne 5 -or $null -ne $hits[0] -or $hits[1].face -ne 2 -or $null -ne $hits[2] -or
    [Math]::Abs($hits[3].point[0] - 1) -gt 0.00005 -or [Math]::Abs($hits[4].point[0] - 2.9) -gt 0.00005) {
    throw 'Expected two clear windows with an intact pier.'
}
$null = Read-OpeningBlock $other 24 36 14 1.71 22.02
$two = Join-Path $bundle 'examples/two-windows.fm'
$block = Read-OpeningBlock $two 24 36 14 1.71 22.02
$move = @{op='edit_topology'; target=@{id=$block.Id}; expected=$block.Handle; edit=@{kind='move_opening_edge'; edge=15; distance=400}}
$body = @{version=1; action='apply'; unit='mm'; steps=@($move)} | ConvertTo-Json -Depth 12 -Compress
$bad = Invoke-PreviewCommand -Arguments 'run','--open',$two,'--output',$reject -InputJson $body -ExpectedStatus 1
if ($bad.error.code -ne 'opening_gap' -or $bad.events.Count -or (Test-Path -LiteralPath $reject)) {
    throw 'The edit across the pier did not roll back.'
}
if ($WithPlugins) {
    $widened = Join-Path $trial 'sdk-pair.fm'
    $modify = @{action='apply'; arguments=@{handle=$block.Handle; point_mm=@(1000,200,1650); distance_mm=100}}
    $changePair = @('run','--open',$two,'--output',$widened,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.resize_opening')
    $result = Invoke-PreviewCommand -Arguments $changePair -InputJson ($modify | ConvertTo-Json -Depth 12 -Compress)
    $moved = Read-OpeningBlock $widened 24 36 14 1.68 21.76
    if ($result.events.Count -ne 1 -or $moved.Id -ne $block.Id) { throw 'Plugin replaced the block.' }
}

# An 80 mm niche in the same block as a through window. After reopening
# the remaining material is 120 mm, not the original 200 mm.
$newNiche = Join-Path $trial 'niche.fm'
$created = Invoke-PreviewCommand -Arguments 'run','examples/window-niche.json','--output',$newNiche
$probes = $created.results[8].items
if ($created.events.Count -ne 1 -or $created.events[0].changes.created.Count -ne 1 -or
    $probes.Count -ne 4 -or $probes[0].face -ne 10 -or $probes[1].face -ne 3 -or
    [Math]::Abs($probes[0].point[1] - 0.08) -gt 0.00005 -or [Math]::Abs($probes[1].point[1] - 0.2) -gt 0.00005 -or
    $null -ne $probes[2] -or $probes[3].normal[0] -ne -1) { throw 'Expected a niche next to a clear window.' }
$null = Read-OpeningBlock $newNiche 24 36 15 1.944 24.648
$niche = Join-Path $bundle 'examples/window-niche.fm'
$item = Read-OpeningBlock $niche 24 36 15 1.944 24.648
$pullPanel = @{op='edit_topology'; target=@{id=$item.Id}; expected=$item.Handle; edit=@{kind='pull_face'; face=10; distance=-130}}
$body = @{version=1; action='apply'; unit='mm'; steps=@($pullPanel)}
$miss = Invoke-PreviewCommand -Arguments 'run','--open',$niche,'--output',$reject -InputJson ($body | ConvertTo-Json -Depth 12 -Compress) -ExpectedStatus 1
if ($miss.error.code -ne 'pull_depth' -or $miss.events.Count -or (Test-Path -LiteralPath $reject)) {
    throw 'Overshooting the rear face changed the document.'
}
$pullPanel.edit.distance = -120
$cut = Join-Path $trial 'through.fm'
$finished = Invoke-PreviewCommand -Arguments 'run','--open',$niche,'--output',$cut -InputJson ($body | ConvertTo-Json -Depth 12 -Compress)
$open = Read-OpeningBlock $cut 24 36 14 1.8 22.8
if ($finished.events.Count -ne 1 -or $open.Id -ne $item.Id) { throw 'Resuming the push replaced the block.' }

# Check the same open floor seam before and after an independent reload.
function Read-ConnectedRoom([string]$File, [int]$DoorWidth) {
    $one = Invoke-PreviewCommand -Arguments 'run','--open',$File -InputJson $query
    $id = $one.results[0].items[0].id
    if (!$id -or $one.results[0].items.Count -ne 1) { throw 'Expected one connected room.' }
    $target = @{id=$id}
    $request = @{version=1; action='query'; unit='mm'; steps=@(
        @{op='read_meshes'; targets=@($target)}, @{op='inspect'; target=$target},
        @{op='cast_rays'; targets=@($target); rays=@(
            @{origin=@(2750,-200,1100); direction=@(0,1,0); max_distance=1000},
            @{origin=@(8200,2100,50); direction=@(-1,0,0); max_distance=1000},
            @{origin=@(7900,1600,500); direction=@(0,0,-1); max_distance=1000},
            @{origin=@(7400,1600,500); direction=@(0,0,-1); max_distance=1000},
            @{origin=@(2000,100,1000); direction=@(1,0,0); max_distance=1000},
            @{origin=@(7900,1600,500); direction=@(0,1,0); max_distance=1000}
        )},
        @{op='snap_points'; targets=@($target); points=,@(7800,(1200+$DoorWidth),1200); feature='edge'; tolerance=0.05}
    )} | ConvertTo-Json -Depth 12 -Compress
    $opened = Invoke-PreviewCommand -Arguments 'run','--open',$File -InputJson $request
    $state, $audit, $rays, $snap = $opened.results
    $m = $state.definitions[0]
    $t = $audit.topology
    $p = $rays.items
    if ($m.points.Count -ne 32 -or $m.edges.Count -ne 49 -or $m.faces.Count -ne 18 -or
        $t.loose_edges -or $t.degenerate_faces -or $t.boundary_edges -ne 1 -or $t.non_manifold_edges -ne 5 -or
        $t.shells -ne 1 -or $t.watertight -or $null -ne $t.volume_m3 -or
        $p.Count -ne 6 -or $p[0] -or $p[1] -or $p[2] -or $p[3].normal[2] -ne 1 -or
        [Math]::Abs($p[4].point[0] - 2.9) -gt 0.00005 -or
        [Math]::Abs($p[5].point[1] - (1200+$DoorWidth)/1000.0) -gt 0.00005 -or
        $null -eq $snap.items[0].edge) { throw "Connected room did not survive reopen: $File" }
    [pscustomobject]@{ Id=$id; Handle=$state.instances[0].handle; Grip=$snap.items[0].edge }
}
$recorded = Join-Path $trial 'new-room.fm'
$created = Invoke-PreviewCommand -Arguments 'run','examples/connected-room.json','--output',$recorded
if ($created.events.Count -ne 1 -or $created.events[0].changes.created.Count -ne 1) {
    throw 'Connected room must commit as one object in one revision.'
}
$null = Read-ConnectedRoom $recorded 1000
$room = Join-Path $bundle 'examples/connected-room.fm'
$info = Read-ConnectedRoom $room 1000
$continued = Join-Path $trial 'continued-room.fm'
$shrink = @{op='edit_topology'; target=@{id=$info.Id}; expected=$info.Handle; edit=@{
    kind='move_opening_edge'; edge=$info.Grip; distance=-50
}}
$resume = @{version=1; action='apply'; unit='mm'; steps=@($shrink)} | ConvertTo-Json -Depth 12 -Compress
$done = Invoke-PreviewCommand -Arguments 'run','--open',$room,'--output',$continued -InputJson $resume
if ($done.events.Count -ne 1 -or (Read-ConnectedRoom $continued 950).Id -ne $info.Id) {
    throw 'Adjusting the opening replaced the room.'
}
if ($WithPlugins) {
    $otherRoom = Join-Path $trial 'sdk-room.fm'
    $argsJson = @{action='apply'; arguments=@{handle=$info.Handle; point_mm=@(7800,2200,1200); distance_mm=-50}}
    $operation = @('run','--open',$room,'--output',$otherRoom,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.resize_opening')
    $run = Invoke-PreviewCommand -Arguments $operation -InputJson ($argsJson | ConvertTo-Json -Depth 12 -Compress)
    if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $otherRoom).Hash -ne (Get-FileHash -LiteralPath $continued).Hash) {
        throw 'SDK door width differs from the native command.'
    }
}

# Divide the inclined face through X, T and collinear wires. Reopen the
# result in another process and compare the same operation from a WASM guest.
$slope = Join-Path $bundle 'examples/join-wires.fm'
$listed = Invoke-PreviewCommand -Arguments 'run','--open',$slope -InputJson $query
$slopeId = $listed.results[0].items[0].id
$readSlope = @{version=1; action='query'; unit='mm'; steps=@(
    @{op='read_meshes'; targets=@(@{id=$slopeId}); with_attributes=$true}
)} | ConvertTo-Json -Depth 12 -Compress
$state = (Invoke-PreviewCommand -Arguments 'run','--open',$slope -InputJson $readSlope).results[0]
$handle = $state.instances[0].handle
$ends = @(@(2000,0,0),@(2000,3000,1500))
$locate = @{version=1; action='query'; unit='mm'; steps=@(
    @{op='cast_rays'; targets=@(@{id=$slopeId}); rays=@(
        @{origin=@(2000,1500,3000); direction=@(0,0,-1); max_distance=4000}
    )},
    @{op='snap_points'; targets=@(@{id=$slopeId}); points=$ends; feature='midpoint'; tolerance=0.05}
)} | ConvertTo-Json -Depth 12 -Compress
$picked = Invoke-PreviewCommand -Arguments 'run','--open',$slope -InputJson $locate
$face = $picked.results[0].items[0].face
$hits = $picked.results[1].items
if ($null -eq $face -or $hits.Count -ne 2 -or $null -eq $hits[0] -or $null -eq $hits[1]) {
    throw 'Could not locate the visible slope and the two eaves.'
}
$cut = @{kind='cut_face'; face=$face; ends=@($hits | ForEach-Object { @{edge=$_.edge; parameter=$_.parameter} })}
$divide = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='edit_topology'; target=@{id=$slopeId}; expected=$handle; edit=$cut}
)}
$strict = Invoke-PreviewCommand -Arguments 'run','--open',$slope,'--output',$reject -ExpectedStatus 1 -InputJson ($divide | ConvertTo-Json -Depth 12 -Compress)
if ($strict.error.code -ne 'crossing' -or $strict.events.Count -or (Test-Path -LiteralPath $reject)) {
    throw 'An implicit change to the wires was accepted.'
}
$cut.join_crossings = $true
$connected = Join-Path $trial 'joined-slope.fm'
$made = Invoke-PreviewCommand -Arguments 'run','--open',$slope,'--output',$connected -InputJson ($divide | ConvertTo-Json -Depth 12 -Compress)
$joined = (Invoke-PreviewCommand -Arguments 'run','--open',$connected -InputJson $readSlope).results[0]
$m = $joined.definitions[0]
$paint = $joined.attributes[0]
if ($made.events.Count -ne 1 -or $made.events[0].changes.updated[0] -ne $slopeId -or
    $m.points.Count -ne 16 -or $m.edges.Count -ne 18 -or $m.faces.Count -ne 3 -or
    $m.faces[1][0].Count -ne 8 -or $m.faces[2][0].Count -ne 8 -or
    $paint.edges[-1].edge -ne 13 -or $paint.edges[-1].layer -ne 'Dividers' -or
    $paint.edges[-1].material -ne 'Ink' -or $paint.faces[-1].back_material -ne 'Ink') {
    throw 'Joining the seam changed the wrong graph or paint.'
}
if ($WithPlugins) {
    $other = Join-Path $trial 'sdk-slope.fm'
    $op = @('run','--open',$slope,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.divide')
    $argsJson = @{action='apply'; arguments=@{handle=$handle; face=$face; join_crossings=$true;
        points_mm=$ends}} | ConvertTo-Json -Depth 12 -Compress
    $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
    if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $connected).Hash) {
        throw 'SDK seam differs from the native command.'
    }
}

# Derive the complete path from the original sheet, never from sample
# ordinals. All three faces and both seams must remain in one operation.
foreach ($name in 'span-panels', 'inclined-grid') {
    $panels = Join-Path $bundle "examples/$name.fm"
    if ($name -eq 'span-panels') {
        $ends = @(@(0,1500,750),@(6000,1500,750))
        $samples = @(@(1000,1500),@(3000,1500),@(5000,1500))
        $feature = 'midpoint'
        $joints = @(@(2,1.5),@(4,1.5))
        $degree = 4
        $counts = 12,17,6
    } else {
        $ends = @(@(0,0,0),@(5000,4000,2000))
        $samples = @(@(625,500),@(1875,1500),@(3750,3000))
        $feature = 'vertex'
        $joints = @(@(1.25,1),@(2.5,2))
        $degree = 6
        $counts = 16,27,12
    }
    $listed = Invoke-PreviewCommand -Arguments 'run','--open',$panels -InputJson $query
    $target = @{id=$listed.results[0].items[0].id}
    $rays = @($samples | ForEach-Object { @{origin=@($_[0],$_[1],4000); direction=@(0,0,-1); max_distance=5000} })
    $read = @{op='read_meshes'; targets=@($target)}
    $look = @{version=1; action='query'; unit='mm'; steps=@(
        $read,
        @{op='cast_rays'; targets=@($target); rays=$rays},
        @{op='snap_points'; targets=@($target); points=$ends; feature=$feature; tolerance=0.05}
    )}
    $seen = (Invoke-PreviewCommand -Arguments 'run','--open',$panels -InputJson ($look | ConvertTo-Json -Depth 12 -Compress)).results
    $handle = $seen[0].instances[0].handle
    $faces = @($seen[1].items | ForEach-Object { $_.face })
    $hits = $seen[2].items
    if (($faces | Sort-Object -Unique).Count -ne 3 -or $hits.Count -ne 2 -or $null -eq $hits[0] -or $null -eq $hits[1]) {
        throw 'Could not identify the adjacent panels and original outer edges.'
    }
    $cut = @{kind='cut_across'; faces=@($faces[0],$faces[2]); join_crossings=$true;
        ends=@($hits | ForEach-Object { @{edge=$_.edge; parameter=$_.parameter} })}
    $stroke = @{version=1; action='apply'; unit='mm'; steps=@(
        @{op='edit_topology'; target=$target; expected=$handle; edit=$cut}
    )}
    $blocked = Invoke-PreviewCommand -Arguments 'run','--open',$panels,'--output',$reject -ExpectedStatus 1 -InputJson ($stroke | ConvertTo-Json -Depth 12 -Compress)
    if ($blocked.error.code -ne 'partition' -or $blocked.events.Count -or (Test-Path -LiteralPath $reject)) {
        throw 'A missing middle panel was accepted.'
    }
    $cut.faces = $faces
    $split = Join-Path $trial "split-$name.fm"
    $made = Invoke-PreviewCommand -Arguments 'run','--open',$panels,'--output',$split -InputJson ($stroke | ConvertTo-Json -Depth 12 -Compress)
    $look.steps = @($read)
    $graph = (Invoke-PreviewCommand -Arguments 'run','--open',$split -InputJson ($look | ConvertTo-Json -Depth 12 -Compress)).results[0]
    $m = $graph.definitions[0]
    if ($made.events.Count -ne 1 -or $made.events[0].changes.updated[0] -ne $target.id -or
        $m.points.Count -ne $counts[0] -or $m.edges.Count -ne $counts[1] -or $m.faces.Count -ne $counts[2]) {
        throw 'Dividing the three panels changed the wrong object or graph.'
    }
    foreach ($joint in $joints) {
        $v = @(0..($m.points.Count-1) | Where-Object {
            $m.points[$_][0] -eq $joint[0] -and $m.points[$_][1] -eq $joint[1] -and $m.points[$_][2] -eq $joint[1]/2
        })
        if ($v.Count -ne 1 -or @($m.edges | Where-Object { $_ -contains $v[0] }).Count -ne $degree -or
            @($m.faces | Where-Object { $_[0] -contains $v[0] }).Count -ne $degree) {
            throw 'A crossing did not yield one shared vertex of the expected degree.'
        }
    }
    if ($WithPlugins) {
        $other = Join-Path $trial "sdk-$name.fm"
        $op = @('run','--open',$panels,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.divide')
        $argsJson = @{action='apply'; arguments=@{handle=$handle; face=$faces[0]; across=$faces[1..2]; join_crossings=$true;
            points_mm=$ends}} | ConvertTo-Json -Depth 12 -Compress
        $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
        if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $split).Hash) {
            throw 'SDK stroke differs from the native command.'
        }
    }
}

# Rotate the same seed and re-open the file without a desktop session.
# A non-right turn uses f64 orientation columns and must not be read by
# clients that would silently narrow them when resaving a dimension.
$turned = Join-Path $bundle 'examples/oblique-placement.fm'
$seed = Join-Path $bundle 'examples/flat-panel.fm'
$items = (Invoke-PreviewCommand -Arguments 'run','--open',$turned -InputJson $query).results[0].items
$angle = 37.125 * [Math]::PI / 180
if ($items.Count -ne 2 -or $items[0].id -eq $items[1].id -or
    [Math]::Abs($items[1].frame[0][0] - [Math]::Cos($angle)) -gt 1e-12 -or
    [Math]::Abs($items[1].frame[1][0] - [Math]::Sin($angle)) -gt 1e-12 -or
    (Get-Content -Raw -LiteralPath $turned | ConvertFrom-Json).igz_format -ne 4 -or
    (Get-Content -Raw -LiteralPath $seed | ConvertFrom-Json).igz_format -ne 1) {
    throw 'Missing or rounded rigid placement.'
}
$first = (Invoke-PreviewCommand -Arguments 'run','--open',$seed -InputJson $query).results[0].items[0]
$targets = @(@{id=$first.id})
$rot = @{axis='x'; degrees=-12.5; pivot=@(250,-500,1250)}
$single = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='edit_objects'; targets=$targets; edit=(@{op='rotate'} + $rot)}
)} | ConvertTo-Json -Depth 12 -Compress
$continued = Join-Path $trial 'angled.fm'
$done = Invoke-PreviewCommand -Arguments 'run','--open',$seed,'--output',$continued -InputJson $single
$reopened = (Invoke-PreviewCommand -Arguments 'run','--open',$continued -InputJson $query).results[0].items[0]
if ($done.events.Count -ne 1 -or $reopened.id -ne $first.id -or
    [Math]::Abs($reopened.frame[2][1] - [Math]::Sin(-12.5 * [Math]::PI / 180)) -gt 1e-12) {
    throw 'Reopened panel has a different tilt or ID.'
}
if ($WithPlugins) {
    $other = Join-Path $trial 'angled-guest.fm'
    $guest = @{action='apply'; arguments=@{
        targets=$targets; axis=$rot.axis; degrees=$rot.degrees; pivot_mm=$rot.pivot
    }} | ConvertTo-Json -Depth 12 -Compress
    $op = @('run','--open',$seed,'--output',$other,'--plugin','plugins/formo_wall.wasm','--command','formo.example.rotate_instances')
    $sdk = Invoke-PreviewCommand -Arguments $op -InputJson $guest
    if ($sdk.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $continued).Hash) {
        throw 'SDK rotation differs from the native command.'
    }
}

# Draw on the shipped seed. Both operations must obtain the current handle
# and the actual hit, even when a reopened face has a different local index.
function Get-SheetHit([string] $Path, [hashtable] $Ray = @{origin=@(1000,1000,4000); direction=@(0,0,-1); max_distance=5000}) {
    $objects = Invoke-PreviewCommand -Arguments 'run','--open',$Path -InputJson $query
    $target = @{id=$objects.results[0].items[0].id}
    $probe = @{version=1; action='query'; unit='mm'; steps=@(
        @{op='read_meshes'; targets=@($target)},
        @{op='cast_rays'; targets=@($target); rays=@($Ray)},
        @{op='inspect'; target=$target}
    )} | ConvertTo-Json -Depth 12 -Compress
    $seen = (Invoke-PreviewCommand -Arguments 'run','--open',$Path -InputJson $probe).results
    if ($null -eq $seen[1].items[0].face) { throw 'Expected a visible face on the test sheet.' }
    return @{Target=$target; Handle=$seen[0].instances[0].handle; Face=$seen[1].items[0].face;
        Mesh=$seen[0].definitions[0]; Area=$seen[2].topology.area_m2}
}
# Directed rotation and first placement on an arbitrary work plane.
$tilt = Join-Path $bundle 'examples/directed-rotation.fm'
$panel = Join-Path $bundle 'examples/inclined-profile.fm'
$planeSeed = Join-Path $bundle 'examples/inclined-sheet.fm'
$tilted = (Invoke-PreviewCommand -Arguments 'run','--open',$tilt -InputJson $query).results[0].items[0]
if ([Math]::Abs($tilted.frame[2][0] - 0.5 * [Math]::Sin($angle)) -gt 1e-12 -or
    [Math]::Abs($tilted.frame[1][2] + 0.5) -gt 1e-12) {
    throw 'The directed rotation lost its reference frame.'
}
$planeRay = @{origin=@(4000,3800,4000); direction=@(0,0,-1); max_distance=5000}
$unraised = Get-SheetHit $planeSeed $planeRay
$raised = Get-SheetHit $panel $planeRay
if ($unraised.Mesh.points.Count -ne 4 -or $raised.Mesh.points.Count -ne 8 -or
    [Math]::Abs($unraised.Area - 8) -gt 1e-6 -or [Math]::Abs($raised.Area - 19) -gt 1e-6) {
    throw 'The sample did not keep its local dimensions after extrusion.'
}
$onPlane = Join-Path $trial 'work-plane-continued.fm'
$lift = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='extrude'; target=$unraised.Target; height=250}
)} | ConvertTo-Json -Depth 12 -Compress
$lifted = Invoke-PreviewCommand -Arguments 'run','--open',$planeSeed,'--output',$onPlane -InputJson $lift
$reloaded = Get-SheetHit $onPlane $planeRay
if ($lifted.events.Count -ne 1 -or $reloaded.Target.id -ne $unraised.Target.id -or
    ($reloaded.Mesh.points | ConvertTo-Json -Compress) -ne ($raised.Mesh.points | ConvertTo-Json -Compress)) {
    throw 'Editing the reopened work plane changed the profile or its identity.'
}
if ($WithPlugins) {
    $built = Join-Path $trial 'work-plane-plugin.fm'
    $recipe = @{action='apply'; arguments=@{
        length_mm=4000; thickness_mm=2000; height_mm=250; origin_mm=@(2000,3000,1000)
        plane=@{normal=@(0,-3,4)}
    }} | ConvertTo-Json -Depth 12 -Compress
    $op = @('run','--output',$built,'--plugin','plugins/formo_wall.wasm','--command','formo.example.wall')
    $created = Invoke-PreviewCommand -Arguments $op -InputJson $recipe
    $guestPlane = (Invoke-PreviewCommand -Arguments 'run','--open',$built -InputJson $query).results[0].items[0]
    $guestShape = Get-SheetHit $built $planeRay
    if ($created.events.Count -ne 1 -or [Math]::Abs($guestPlane.frame[1][2] + 0.6) -gt 1e-12 -or
        [Math]::Abs($guestPlane.frame[2][2] - 0.8) -gt 1e-12 -or
        ($guestShape.Mesh.points | ConvertTo-Json -Compress) -ne ($raised.Mesh.points | ConvertTo-Json -Compress)) {
        throw 'The public Rust plugin changed the work plane or the local mesh.'
    }
}

# Scale the reopened plate on its own axes, then compare the packaged
# sample and the optional guest using the same original file and object ID.
$scaledPlate = Join-Path $trial 'scaled-local.fm'
$scaleArguments = @{target=$raised.Target; factors=@(1.25,1.5,2); anchor=@(1,0,0.5)}
$scaleRequest = @{version=1; action='apply'; unit='mm'; steps=@(@{op='scale'} + $scaleArguments)} |
    ConvertTo-Json -Depth 12 -Compress
$changed = Invoke-PreviewCommand -Arguments 'run','--open',$panel,'--output',$scaledPlate -InputJson $scaleRequest
$sized = Get-SheetHit $scaledPlate $planeRay
$sample = Get-SheetHit (Join-Path $bundle 'examples/scaled-profile.fm') $planeRay
$record = (Invoke-PreviewCommand -Arguments 'run','--open',$scaledPlate -InputJson $query).results[0].items[0]
if ($changed.events.Count -ne 1 -or $sized.Target.id -ne $raised.Target.id -or
    [Math]::Abs($sized.Area - 38) -gt 1e-5 -or
    [Math]::Abs($record.translation[0] - 1) -gt 1e-6 -or
    [Math]::Abs($record.translation[1] - 3.075) -gt 1e-6 -or
    [Math]::Abs($record.translation[2] - 0.9) -gt 1e-6 -or
    ($sized.Mesh.points | ConvertTo-Json -Compress) -ne ($sample.Mesh.points | ConvertTo-Json -Compress)) {
    throw 'The reopened scaled plate lost its shape, pivot or object identity.'
}
if ($WithPlugins) {
    $guestPlate = Join-Path $trial 'scaled-guest.fm'
    $callScale = @{action='apply'; arguments=$scaleArguments} | ConvertTo-Json -Depth 12 -Compress
    $op = @('run','--open',$panel,'--output',$guestPlate,'--plugin','plugins/formo_wall.wasm','--command','formo.example.scale')
    $viaGuest = Invoke-PreviewCommand -Arguments $op -InputJson $callScale
    if ($viaGuest.events.Count -ne 1 -or
        (Get-FileHash -LiteralPath $guestPlate).Hash -ne (Get-FileHash -LiteralPath $scaledPlate).Hash) {
        throw 'The public scale command and direct file differ.'
    }
}

# Read the current wire handle on each open and compare both command
# paths. The first loop is a hole. Edge order is deliberately unrelated to it.
$wire = Join-Path $bundle 'examples/inclined-wire.fm'
$targetWire = @{id=(Invoke-PreviewCommand -Arguments 'run','--open',$wire -InputJson $query).results[0].items[0].id}
$probeWire = @{version=1; action='query'; unit='mm'; steps=@(
    @{op='read_meshes';targets=@($targetWire)},
    @{op='snap_points';targets=@($targetWire);feature='edge';points=,@(3000,1000,500);tolerance=0.05}
)} | ConvertTo-Json -Depth 10 -Compress
foreach ($name in 'move_element','fill_loops') {
    $stateWire = (Invoke-PreviewCommand -Arguments 'run','--open',$wire -InputJson $probeWire).results
    $hWire = $stateWire[0].instances[0].handle
    $argWire = @{handle=$hWire}
    $operation = @{kind=$name}
    if ($name -eq 'move_element') {
        $edge = $stateWire[1].items[0].edge
        if ($null -eq $edge) { throw 'Missing wire edge.' }
        $operation.element = @{kind='edge';index=$edge}
        $operation.delta = @(250,0,0)
        $argWire.element = $operation.element
        $argWire.delta_mm = $operation.delta
    }
    $job = @{version=1; action='apply'; unit='mm'; steps=@(
        @{op='edit_topology'; target=$targetWire; expected=$hWire; edit=$operation}
    )} | ConvertTo-Json -Depth 12 -Compress
    $resultWire = Join-Path $trial "$name.fm"
    $replyWire = Invoke-PreviewCommand -Arguments 'run','--open',$wire,'--output',$resultWire -InputJson $job
    if ($replyWire.events.Count -ne 1) { throw 'Wrong event count on wire edit.' }
    if ($WithPlugins) {
        $guestCopy = Join-Path $trial "sdk-$name.fm"
        $op = @('run','--open',$wire,'--output',$guestCopy,'--plugin','plugins/formo_solids.wasm','--command',"formo.solid.$name")
        $guestJob = @{action='apply'; arguments=$argWire} | ConvertTo-Json -Depth 12 -Compress
        $replyGuest = Invoke-PreviewCommand -Arguments $op -InputJson $guestJob
        if ($replyGuest.events.Count -ne 1 -or (Get-FileHash -LiteralPath $guestCopy).Hash -ne (Get-FileHash -LiteralPath $resultWire).Hash) {
            throw 'SDK wire edit differs from the native command.'
        }
    }
    $wire = $resultWire
}
$formed = Get-SheetHit $wire @{origin=@(500,1000,4000); direction=@(0,0,-1); max_distance=5000}
if ($formed.Target.id -ne $targetWire.id -or $formed.Mesh.points.Count -ne 8 -or
    $formed.Mesh.edges.Count -ne 8 -or $formed.Mesh.faces.Count -ne 1 -or
    $formed.Mesh.faces[0].Count -ne 2 -or [Math]::Abs($formed.Area - 5.5 * [Math]::Sqrt(1.25)) -gt 0.000001) {
    throw 'Wrong owner, hole or boundary on the filled wire.'
}

# Slide two intersecting lines. Resolve the hit on each freshly opened
# drawing and compare the SDK and direct commands on the same input FM.
$sourceGrid = Join-Path $bundle 'examples/inclined-grid.fm'
$inside = @{origin=@(2000,1500,4000); direction=@(0,0,-1); max_distance=5000}
$start = Get-SheetHit $sourceGrid $inside
foreach ($stroke in @(
    @{axis=0; point=@(2500,1500,750); distance=350; shift=@(0.35,0,0)},
    @{axis=1; point=@(2000,1000,500); distance=223.6068; shift=@(0,0.2,0.1)}
)) {
    $probe = @{version=1; action='query'; unit='mm'; steps=@(
        @{op='snap_points'; targets=@($start.Target); points=,@($stroke.point); feature='edge'; tolerance=0.05}
    )} | ConvertTo-Json -Depth 12 -Compress
    $seen = Invoke-PreviewCommand -Arguments 'run','--open',$sourceGrid -InputJson $probe
    $edge = $seen.results[0].items[0].edge
    if ($null -eq $edge) { throw 'Expected a unique subdivision edge.' }
    $dest = Join-Path $trial "divider-$($stroke.axis).fm"
    $editGrid = @{version=1; action='apply'; unit='mm'; steps=@(
        @{op='edit_topology'; target=$start.Target; expected=$start.Handle; edit=@{
            kind='move_partition_edge'; edge=$edge; distance=$stroke.distance}}
    )} | ConvertTo-Json -Depth 12 -Compress
    $done = Invoke-PreviewCommand -Arguments 'run','--open',$sourceGrid,'--output',$dest -InputJson $editGrid
    $finish = Get-SheetHit $dest $inside
    if ($done.events.Count -ne 1 -or $finish.Target.id -ne $start.Target.id -or
        $finish.Face -ne $start.Face -or $finish.Mesh.points.Count -ne 16 -or
        $finish.Mesh.edges.Count -ne 24 -or $finish.Mesh.faces.Count -ne 9 -or
        [Math]::Abs($start.Area - $finish.Area) -gt 0.00005) {
        throw 'Sliding a divider changed the owner, area or connectivity.'
    }
    $moved = 0
    foreach ($v in 0..15) {
        $pt = $start.Mesh.points[$v]
        $onLine = $pt[$stroke.axis] -eq ($stroke.point[$stroke.axis] / 1000.0)
        if ($onLine) { $moved++ }
        foreach ($k in 0..2) {
            $expected = if ($onLine) { $pt[$k] + $stroke.shift[$k] } else { $pt[$k] }
            if ([Math]::Abs($finish.Mesh.points[$v][$k] - $expected) -gt 0.000001) {
                throw 'Moved the wrong divider station.'
            }
        }
    }
    if ($moved -ne 4) { throw 'Wrong divider station count.' }
    if ($WithPlugins) {
        $other = Join-Path $trial "sdk-divider-$($stroke.axis).fm"
        $op = @('run','--open',$sourceGrid,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.move_partition')
        $argsJson = @{action='apply'; arguments=@{handle=$start.Handle;
            point_mm=$stroke.point; distance_mm=$stroke.distance}} | ConvertTo-Json -Depth 12 -Compress
        $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
        if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $dest).Hash) {
            throw 'SDK divider slide differs from the native edit.'
        }
    }
    $start = $finish
    $sourceGrid = $dest
}

# Always resolve the two picks on the current FM. Use the direct edit and
# the public Rust plugin on independent copies of that same starting state.
function Invoke-GridPull([string] $Grid, [hashtable] $GridRay, [double] $Delta, [string] $Name) {
    $beforeGrid = Get-SheetHit $Grid $GridRay
    $next = Join-Path $trial "grid-$Name.fm"
    $move = @{version=1; action='apply'; unit='mm'; steps=@(
        @{op='edit_topology'; target=$beforeGrid.Target; expected=$beforeGrid.Handle; edit=@{
            kind='pull_face'; face=$beforeGrid.Face; distance=$delta}}
    )} | ConvertTo-Json -Depth 12 -Compress
    $done = Invoke-PreviewCommand -Arguments 'run','--open',$grid,'--output',$next -InputJson $move
    $afterGrid = Get-SheetHit $next $gridRay
    if ($done.events.Count -ne 1 -or $beforeGrid.Target.id -ne $afterGrid.Target.id) {
        throw 'Expected one committed pull on the picked object.'
    }
    if ($WithPlugins) {
        $other = Join-Path $trial "sdk-grid-$Name.fm"
        $op = @('run','--open',$grid,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.pull')
        $argsJson = @{action='apply'; arguments=@{handle=$beforeGrid.Handle;
            ray_mm=$gridRay; distance_mm=$delta}} | ConvertTo-Json -Depth 12 -Compress
        $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
        if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $next).Hash) {
            throw 'SDK pull differs from the native partition edit.'
        }
    }
    return @{Before=$beforeGrid; After=$afterGrid; File=$next}
}

# Match the actual panel picks across independent FM loads. The second
# stroke moves the existing four vertices rather than creating new walls.
$grid = Join-Path $bundle 'examples/inclined-grid.fm'
$gridRay = @{origin=@(1875,1500,4000); direction=@(0,0,-1); max_distance=5000}
$height = 0.0
foreach ($delta in 223.6068, -111.8034) {
    $height += $delta / 1000
    $stroke = Invoke-GridPull $grid $gridRay $delta "$delta"
    $beforeGrid = $stroke.Before
    $afterGrid = $stroke.After
    $mesh = $afterGrid.Mesh
    $area = 20 * [Math]::Sqrt(1.25) + $height * 2 * (1.25 + [Math]::Sqrt(1.25))
    if ($beforeGrid.Face -ne $afterGrid.Face -or $mesh.points.Count -ne 20 -or
        $mesh.edges.Count -ne 32 -or $mesh.faces.Count -ne 13 -or
        [Math]::Abs($afterGrid.Area - $area) -gt 0.00005) {
        throw 'Unexpected shape or area after lifting the selected region.'
    }
    foreach ($id in $mesh.faces[$afterGrid.Face][0]) {
        $p = $mesh.points[$id]
        if ([Math]::Abs((2 * $p[2] - $p[1]) / [Math]::Sqrt(5) - $height) -gt 0.000001) {
            throw 'Reopened panel height differs from the signed distance.'
        }
    }
    $grid = $stroke.File
}

# The second patch shares only the old foot. The third touches both
# walls. Reopen before continuing the middle cap at the same junction.
$cornerRays = @(
    @{origin=@(1875,3000,4000); direction=@(0,0,-1); max_distance=5000},
    @{origin=@(625,1500,4000); direction=@(0,0,-1); max_distance=5000},
    $gridRay, $gridRay
)
foreach ($plan in @(
    @{Name='corner'; Moves=@(447.2136,223.6068,335.4102,55.9017); Counts=@(@(20,32,14),@(24,40,19),@(28,48,23),@(28,48,23))},
    @{Name='flush-corner'; Moves=@(223.6068,223.6068,223.6068,-55.9017); Counts=@(@(20,32,14),@(23,39,19),@(24,42,21),@(27,47,23))}
)) {
    $cornerFile = Join-Path $bundle 'examples/inclined-grid.fm'
    $heights = @(0.0,0.0,0.0)
    foreach ($i in 0..3) {
        $index = [Math]::Min($i,2)
        $heights[$index] += $plan.Moves[$i] / 1000
        $stroke = Invoke-GridPull $cornerFile $cornerRays[$i] $plan.Moves[$i] "$($plan.Name)-$i"
        $cornerFile = $stroke.File
        $mesh = $stroke.After.Mesh
        $n = $plan.Counts[$i]
        if ($mesh.points.Count -ne $n[0] -or $mesh.edges.Count -ne $n[1] -or $mesh.faces.Count -ne $n[2]) {
            throw 'Unexpected shared corner topology.'
        }
        $stops = @(@(0.0) + $heights | Sort-Object -Unique)
        $previous = $null
        foreach ($z in $stops) {
            $at = @(for ($v = 0; $v -lt $mesh.points.Count; $v++) {
                $p = $mesh.points[$v]
                if ([Math]::Abs($p[0] - 1.25) -lt 0.000001 -and
                    [Math]::Abs($p[1] + $p[2] * 0.5 - 2.5) -lt 0.000001 -and
                    [Math]::Abs((2 * $p[2] - $p[1]) / [Math]::Sqrt(5) - $z) -lt 0.000001) { $v }
            })
            if ($at.Count -ne 1) { throw "Missing or doubled station at $z m." }
            if ($null -ne $previous) {
                $spine = @($mesh.edges | Where-Object { $_ -contains $previous -and $_ -contains $at[0] })
                if ($spine.Count -ne 1) { throw 'Missing or doubled spine interval.' }
            }
            $previous = $at[0]
        }
    }
}

# Compare different first heights with a flush contact. Both runs use
# the same two picks, reopening the previous output before every stroke.
$rightRay = @{origin=@(3750,1500,4000); direction=@(0,0,-1); max_distance=5000}
foreach ($plan in @(
    @{Name='shared'; Moves=@(447.2136, 223.6068, -111.8034, -55.9017)},
    @{Name='level'; Moves=@(223.6068, 223.6068, -55.9017, 111.8034)}
)) {
    $grid = Join-Path $bundle 'examples/inclined-grid.fm'
    $leftHeight = 0.0
    $rightHeight = 0.0
    for ($i=0; $i -lt $plan.Moves.Count; $i++) {
        $delta = $plan.Moves[$i]
        if ($i % 2 -eq 0) {
            $leftHeight += $delta / 1000
            $pick = $gridRay
        } else {
            $rightHeight += $delta / 1000
            $pick = $rightRay
        }
        $stroke = Invoke-GridPull $grid $pick $delta "$($plan.Name)-$i"
        $grid = $stroke.File
        $profile = $stroke.After
        $mesh = $profile.Mesh
        if ($i -eq 0) { continue }
        $runLength = [Math]::Sqrt(1.25)
        $area = (20 + 2.5) * $runLength + 2 * (1.25 + $runLength) * $leftHeight +
            2 * (2.5 + $runLength) * $rightHeight - $runLength * [Math]::Min($leftHeight, $rightHeight)
        $shape = if ($leftHeight -eq $rightHeight) { 22,37,17 } else { 24,40,18 }
        if ($mesh.points.Count -ne $shape[0] -or $mesh.edges.Count -ne $shape[1] -or
            $mesh.faces.Count -ne $shape[2] -or [Math]::Abs($profile.Area - $area) -gt 0.00005) {
            throw 'Expected a retained perimeter base and only one copy of the common wall.'
        }
        foreach ($test in @(@{Ray=$gridRay; Level=$leftHeight}, @{Ray=$rightRay; Level=$rightHeight})) {
            $hit = Get-SheetHit $grid $test.Ray
            foreach ($id in $mesh.faces[$hit.Face][0]) {
                $p = $mesh.points[$id]
                if ([Math]::Abs((2 * $p[2] - $p[1]) / [Math]::Sqrt(5) - $test.Level) -gt 0.000001) {
                    throw 'A neighboring step moved the wrong cap.'
                }
            }
        }
    }
}

# Two independent contacts. Close the gap with one stroke, lower the
# common panel, then pick and lift the outer panels independently.
$grid = Join-Path $bundle 'examples/inclined-grid.fm'
$rays = @(@{origin=@(625,1500,4000); direction=@(0,0,-1); max_distance=5000}, $gridRay, $rightRay)
$levels = @(0.0,0.0,0.0)
$widths = @(1.25,1.25,2.5)
$runLength = [Math]::Sqrt(1.25)
$index = 0
foreach ($step in @(
    @{Pick=0; Delta=223.6068; Shape=@(20,32,14)},
    @{Pick=2; Delta=223.6068; Shape=@(24,40,19)},
    @{Pick=1; Delta=223.6068; Shape=@(24,42,21)},
    @{Pick=1; Delta=-55.9017; Shape=@(28,48,23)},
    @{Pick=2; Delta=111.8034; Shape=@(28,48,23)},
    @{Pick=0; Delta=55.9017; Shape=@(28,48,23)}
)) {
    $stroke = Invoke-GridPull $grid $rays[$step.Pick] $step.Delta "row-$index"
    $grid = $stroke.File
    $mesh = $stroke.After.Mesh
    $levels[$step.Pick] += $step.Delta / 1000
    $area = 20 * $runLength
    for ($i=0; $i -lt 3; $i++) {
        if ($i -ne 1 -and $levels[$i] -gt 0) { $area += $widths[$i] * $runLength }
        $area += 2 * ($widths[$i] + $runLength) * $levels[$i]
        if ($i -gt 0) { $area -= $runLength * [Math]::Min($levels[$i-1], $levels[$i]) }
        $hit = Get-SheetHit $grid $rays[$i]
        foreach ($id in $mesh.faces[$hit.Face][0]) {
            $p = $mesh.points[$id]
            if ([Math]::Abs((2 * $p[2] - $p[1]) / [Math]::Sqrt(5) - $levels[$i]) -gt 0.000001) {
                throw "Row stroke $index changed the wrong panel at pick $i."
            }
        }
    }
    if ($mesh.points.Count -ne $step.Shape[0] -or $mesh.edges.Count -ne $step.Shape[1] -or
        $mesh.faces.Count -ne $step.Shape[2] -or [Math]::Abs($stroke.After.Area - $area) -gt 0.00005) {
        throw "Row stroke $index left an unexpected seam or base."
    }
    $index++
}

$sheet = Join-Path $bundle 'examples/sloping-sheet.fm'
$hit = Get-SheetHit $sheet
$drawing = Get-Content -LiteralPath (Join-Path $bundle 'examples/raised-profile.json') -Raw | ConvertFrom-Json
$points = $drawing.steps[1].edit.points
$outline = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='edit_topology'; target=$hit.Target; expected=$hit.Handle; edit=@{
        kind='inset_loop'; face=$hit.Face; points=$points}}
)} | ConvertTo-Json -Depth 14 -Compress
$split = Join-Path $trial 'partitioned.fm'
$done = Invoke-PreviewCommand -Arguments 'run','--open',$sheet,'--output',$split -InputJson $outline
$panel = Get-SheetHit $split
if ($done.events.Count -ne 1 -or $panel.Mesh.faces.Count -ne 2 -or $panel.Target.id -ne $hit.Target.id) {
    throw 'The outline did not divide one face in place.'
}
if ($WithPlugins) {
    $other = Join-Path $trial 'sdk-partitioned.fm'
    $op = @('run','--open',$sheet,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.inset')
    $argsJson = @{action='apply'; arguments=@{handle=$hit.Handle; face=$hit.Face;
        points_mm=$points}} | ConvertTo-Json -Depth 14 -Compress
    $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
    if ($run.events.Count -ne 1 -or (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $split).Hash) {
        throw 'The SDK and native polygon edits produced different files.'
    }
}
$lift = @{version=1; action='apply'; unit='mm'; steps=@(
    @{op='edit_topology'; target=$panel.Target; expected=$panel.Handle; edit=@{
        kind='pull_face'; face=$panel.Face; distance=300}}
)} | ConvertTo-Json -Depth 14 -Compress
$raised = Join-Path $trial 'lifted.fm'
$done = Invoke-PreviewCommand -Arguments 'run','--open',$split,'--output',$raised -InputJson $lift
$after = Get-SheetHit $raised
$sample = Get-SheetHit (Join-Path $bundle 'examples/raised-profile.fm')
$area = 20 * [Math]::Sqrt(1.25) + 0.3 * (6 + 5 * [Math]::Sqrt(1.25))
if ($done.events.Count -ne 1 -or $after.Target.id -ne $hit.Target.id -or
    $after.Mesh.points.Count -ne 16 -or $after.Mesh.edges.Count -ne 22 -or $after.Mesh.faces.Count -ne 8 -or
    [Math]::Abs($after.Area - $area) -gt 0.00005 -or
    ($after.Mesh | ConvertTo-Json -Depth 14 -Compress) -ne ($sample.Mesh | ConvertTo-Json -Depth 14 -Compress)) {
    throw 'The saved sloping panel differs from the original recipe.'
}
if ($WithPlugins) {
    $other = Join-Path $trial 'sdk-raised.fm'
    $op = @('run','--open',$split,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.pull')
    $argsJson = @{action='apply'; arguments=@{handle=$panel.Handle; distance_mm=300;
        ray_mm=@{origin=@(1000,1000,4000); direction=@(0,0,-1); max_distance=5000}
    }} | ConvertTo-Json -Depth 14 -Compress
    $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
    if ($run.events.Count -ne 1 -or $run.plugin.data.face -ne $panel.Face -or
        (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $raised).Hash) {
        throw 'Ray-driven SDK pull differs from the native command.'
    }
}

# Resolve the current hit again after the first cap disappears. There is
# no stored face number or precomputed thickness in the pull commands.
$incline = Join-Path $bundle 'examples/sloped-through.fm'
$inputRecipe = Get-Content -LiteralPath (Join-Path $bundle 'examples/sloped-through.json') -Raw | ConvertFrom-Json
$rays = $inputRecipe.steps[-1].rays
$root = (Invoke-PreviewCommand -Arguments 'run','--open',$incline -InputJson $query).results[0].items[0].id
$node = @{id=$root}
$scope = @{version=1; action='query'; unit='mm'; steps=@(
    @{op='trace_rays'; targets=@($node); rays=$rays; limit=8; with_handles=$true},
    @{op='inspect'; target=$node}
)} | ConvertTo-Json -Depth 12 -Compress
$now = (Invoke-PreviewCommand -Arguments 'run','--open',$incline -InputJson $scope).results
for ($i=0; $i -lt 2; $i++) {
    $handle = $now[0].targets[0]
    $hit = $now[0].items[$i]
    if ($hit.total -ne 2 -or $null -eq $hit.hits[0].face) { throw 'The pre-cut ray must cross both skins.' }
    $face = $hit.hits[0].face
    $ask = @{version=1; action='query'; steps=@(
        @{op='pull_target'; target=$node; expected=$handle; face=$face}
    )} | ConvertTo-Json -Depth 16 -Compress
    $stop = (Invoke-PreviewCommand -Arguments 'run','--open',$incline -InputJson $ask).results[0].stop
    if (!$stop -or [Math]::Abs($stop.depth_m - 0.1 * [Math]::Sqrt(5)) -gt 0.000001) {
        throw 'No verified stop across the inclined sheet.'
    }
    $cut = @{version=1; action='apply'; unit='m'; steps=@(
        @{op='edit_topology'; target=$node; expected=$handle; edit=@{
            kind='pull_face'; face=$face; distance=(-$stop.depth_m)}}
    )} | ConvertTo-Json -Depth 16 -Compress
    $file = Join-Path $trial "cut-$i.fm"
    $done = Invoke-PreviewCommand -Arguments 'run','--open',$incline,'--output',$file -InputJson $cut
    $now = (Invoke-PreviewCommand -Arguments 'run','--open',$file -InputJson $scope).results
    $solid = $now[1].topology
    $expected = @(4.72375, 3.99125)[$i]
    if ($done.events.Count -ne 1 -or !$solid.watertight -or !$solid.consistent_winding -or
        [Math]::Abs($solid.volume_m3 - $expected) -gt 0.00001 -or $now[0].items[0].total -ne 0 -or
        $now[0].items[$i].total -ne 0) {
        throw 'The through-cut changed a previous opening or produced the wrong solid.'
    }
    if ($WithPlugins) {
        $other = Join-Path $trial "sdk-cut-$i.fm"
        $op = @('run','--open',$incline,'--output',$other,'--plugin','plugins/formo_solids.wasm','--command','formo.solid.pull')
        $argsJson = @{action='apply'; arguments=@{handle=$handle; ray_mm=$rays[$i]; through=$true}
        } | ConvertTo-Json -Depth 16 -Compress
        $run = Invoke-PreviewCommand -Arguments $op -InputJson $argsJson
        if ($run.events.Count -ne 1 -or $run.plugin.data.face -ne $face -or
            (Get-FileHash -LiteralPath $other).Hash -ne (Get-FileHash -LiteralPath $file).Hash) {
            throw 'The SDK and the native through-cut produced different files.'
        }
    }
    $incline = $file
}
[pscustomobject]@{ Revision = $Revision; SHA256 = $hash; Files = $files.Count; Extracted = $bundle }
