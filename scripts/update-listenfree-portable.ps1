# Promote a verified local Release into the single fixed F: portable folder
# without importing a test profile, preserving ListenFreeNextPreview-data and
# pruning superseded staging/backup copies once verification passes.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Bundle,
    [string]$Destination = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot '..')).Path 'artifacts\ListenFree-Next'),
    [switch]$DesktopShortcut,
    [switch]$KeepBackup
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$source = (Get-Item -LiteralPath $Bundle).FullName
$target = [IO.Path]::GetFullPath($Destination).TrimEnd('\')
$parent = Split-Path -Parent $target
$marker = 'ListenFreeNext.portable'
$profile = 'ListenFreeNextPreview-data'
$programs = @('ListenFreeNext.exe','listenfree-sourcehost.exe','listenfree-core.exe')
$files = @($marker,'BUILD.txt','UPSTREAM.md','LICENSE-Meliora.txt','third-party-notices') + $programs

function Assert-PlainPath([string]$Path) {
    if ((Get-Item -LiteralPath $Path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Refusing redirected path: $Path"
    }
}
function Assert-Portable([string]$Dir) {
    Assert-PlainPath $Dir
    $flag = Join-Path $Dir $marker
    Assert-PlainPath $flag
    if ([IO.File]::ReadAllText($flag) -cne "ListenFree Next Preview portable v1`n") {
        throw "Not a ListenFree Next portable directory: $Dir"
    }
}
function Assert-Release([string]$Dir) {
    Assert-Portable $Dir
    $manifest = Get-Content -LiteralPath (Join-Path $Dir 'BUILD.txt')
    if ($manifest -notcontains 'Profile: release' -or $manifest -notcontains 'Target: x86_64-pc-windows-msvc') {
        throw 'Expected a Windows x64 MSVC Release.'
    }
    $keys = 'SHA256','SourceHost SHA256','PlaybackCore SHA256'
    for ($i=0; $i -lt $programs.Count; $i++) {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Dir $programs[$i])).Hash
        if ($manifest -notcontains "$($keys[$i]): $hash") { throw "Hash mismatch: $($programs[$i])" }
    }
}
function Assert-Stopped {
    foreach ($process in Get-Process -Name 'ListenFreeNext','listenfree-core','listenfree-sourcehost' -ErrorAction SilentlyContinue) {
        if (!$process.Path -or (Split-Path $process.Path -Parent) -eq $target) {
            throw "Exit the running Next bundle before updating ($($process.Id))."
        }
    }
}
function Assert-LocalTree([string]$Path) {
    Assert-PlainPath $Path
    if (Test-Path -LiteralPath $Path -PathType Container) {
        foreach ($entry in Get-ChildItem -LiteralPath $Path -Force) { Assert-LocalTree $entry.FullName }
    }
}
if (!$parent -or $target -eq $source -or $target.StartsWith("$source\",[StringComparison]::OrdinalIgnoreCase) -or
    $source.StartsWith("$target\",[StringComparison]::OrdinalIgnoreCase)) { throw 'Use separate bundle directories.' }
Assert-Release $source
Assert-Stopped
$exe = Join-Path $target $programs[0]
if ($DesktopShortcut) {
    $link = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'ListenFree Next.lnk'
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    if (Test-Path -LiteralPath $link) {
        $existingLeaf = if ($shortcut.TargetPath) { Split-Path -Leaf $shortcut.TargetPath } else { '' }
        if ($shortcut.Arguments -or ($shortcut.TargetPath -ne $exe -and $existingLeaf -ine $programs[0])) {
            throw 'The existing desktop shortcut has an unrelated target or custom arguments.'
        }
    }
}
if (Test-Path -LiteralPath $target) {
    Assert-Portable $target
    foreach ($item in $files + $profile) {
        $path = Join-Path $target $item
        if (Test-Path -LiteralPath $path) { Assert-LocalTree $path }
    }
    $data = Join-Path $target $profile
    if ((Test-Path -LiteralPath $data) -and
        [IO.File]::ReadAllText((Join-Path $data '.listenfree-next-preview-profile')) -cne "ListenFree Next Preview profile v1`n") {
        throw 'Unrecognized portable profile.'
    }
}
$txn = Join-Path $parent ('.listenfree-next-' + [Guid]::NewGuid().ToString('N'))
$stage = Join-Path $txn 'stage'
$backup = Join-Path $txn 'previous'
[void][IO.Directory]::CreateDirectory($stage)
[void][IO.Directory]::CreateDirectory($backup)
foreach ($name in $files) {
    $path = Join-Path $source $name
    Assert-LocalTree $path
    Copy-Item -LiteralPath $path -Destination $stage -Recurse -Force
}
Assert-Release $stage
[void][IO.Directory]::CreateDirectory($target)
$installed = @()
$saved = @()
try {
    # Remove the launcher first and restore it last. Leave all unrelated user files in place.
    Assert-Stopped
    foreach ($name in @($programs[0]) + ($files | Where-Object { $_ -ne $programs[0] })) {
        $path = Join-Path $target $name
        if (Test-Path -LiteralPath $path) {
            Move-Item -LiteralPath $path -Destination $backup
            $saved += $name
        }
    }
    Assert-Stopped
    $data = Join-Path $target $profile
    if (Test-Path -LiteralPath $data) {
        Copy-Item -LiteralPath $data -Destination $backup -Recurse -Force
    }
    foreach ($name in @($files | Where-Object { $_ -ne $programs[0] }) + $programs[0]) {
        Move-Item -LiteralPath (Join-Path $stage $name) -Destination $target
        $installed += $name
    }
    Assert-Release $target
} catch {
    [array]::Reverse($installed)
    foreach ($name in $installed) { Move-Item -LiteralPath (Join-Path $target $name) -Destination $stage }
    [array]::Reverse($saved)
    foreach ($name in $saved) { Move-Item -LiteralPath (Join-Path $backup $name) -Destination $target }
    throw
}
if ($DesktopShortcut) {
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $target
    $shortcut.IconLocation = "$exe,0"
    $shortcut.Save()
}
$previousOut = $backup
if (-not $KeepBackup) {
    if (Test-Path -LiteralPath $txn) {
        Remove-Item -LiteralPath $txn -Recurse -Force
    }
    $previousOut = $null
    $sourceLeaf = Split-Path -Leaf $source
    $artifactsRoot = Join-Path (Resolve-Path (Join-Path $PSScriptRoot '..')).Path 'artifacts'
    if ($source.StartsWith("$artifactsRoot\", [StringComparison]::OrdinalIgnoreCase) -and
        $sourceLeaf -like 'windows-x64-local-*') {
        Remove-Item -LiteralPath $source -Recurse -Force
    }
}
[pscustomobject]@{ Executable=$exe; Previous=$previousOut }
