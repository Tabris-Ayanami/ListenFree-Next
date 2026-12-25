# Hydrate and validate the single pinned optical GPUI dependency.
[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$vendor = Join-Path $root 'rust/listenfree/vendor'
$src = Join-Path $vendor 'gpui-ce'
$patch = Join-Path $vendor 'gpui-ce-optics/optics.patch'
$manifest = Join-Path $vendor 'gpui-ce-optics/files.gitsha'
$rev = 'ae7c41157feb180ce096cd1afdb2d6b48850b539'
function Invoke-Git([string]$Directory,[string[]]$Arguments) {
    $result = & git.exe -C $Directory @Arguments
    if ($LASTEXITCODE -ne 0) { throw "GPUI preparation: git failed ($LASTEXITCODE)." }
    $result
}
if (-not (Test-Path -LiteralPath $src)) {
    if ($Offline) { throw 'Missing GPUI source; run prepare-listenfree-gpui.ps1 once online.' }
    $tmp = Join-Path $vendor ('.gpui-fetch-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        Invoke-Git $tmp @('init','-q','--template=')
        Invoke-Git $tmp @('config','core.autocrlf','false')
        Invoke-Git $tmp @('fetch','--quiet','--depth=1','--no-tags','https://github.com/gpui-ce/gpui-ce',$rev)
        if ((Invoke-Git $tmp @('rev-parse','FETCH_HEAD')) -ne $rev) { throw 'Unexpected fetched revision.' }
        Invoke-Git $tmp @('checkout','--quiet','--detach','FETCH_HEAD')
        if (Test-Path -LiteralPath $src) { throw 'GPUI source appeared concurrently; preserving it.' }
        Move-Item -LiteralPath $tmp -Destination $src
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    }
}
if (-not (Test-Path -LiteralPath (Join-Path $src '.git') -PathType Container) -or (Invoke-Git $src @('rev-parse','HEAD')) -ne $rev) {
    throw 'Unexpected GPUI checkout; preserving it.'
}
if ((Get-Item -LiteralPath $src).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Refusing reparse-point GPUI worktree.' }
function Test-GPUIManifest([string]$Fingerprint) {
    if (-not (Test-Path -LiteralPath $Fingerprint -PathType Leaf)) { return $false }
    $expected = @{}
    foreach ($line in Get-Content -LiteralPath $Fingerprint) {
        if ($line -notmatch '^([a-f0-9]{40}) (.+)$') { return $false }
        $expected[$Matches[2]] = $Matches[1]
    }
    $paths = @(Invoke-Git $src @('diff','--name-only','HEAD'))
    if (($paths.Count -ne $expected.Count) -or @(Invoke-Git $src @('ls-files','--others','--exclude-standard')).Count) { return $false }
    foreach ($path in $paths) {
        if (-not $expected.ContainsKey($path) -or (Invoke-Git $src @('hash-object','--no-filters',$path)) -ne $expected[$path]) { return $false }
    }
    return $true
}
$savedManifest = Join-Path $src '.git/listenfree-optics.manifest'
$savedPatch = Join-Path $src '.git/listenfree-optics.patch'
if (Test-GPUIManifest $manifest) {
    # Current source already matches.
} elseif (-not @(Invoke-Git $src @('status','--porcelain')).Count) {
    Invoke-Git $src @('apply','--check',$patch)
    Invoke-Git $src @('apply',$patch)
} elseif ((Test-Path -LiteralPath $savedPatch -PathType Leaf) -and (Test-GPUIManifest $savedManifest)) {
    # Reverse only a fully verified previous generated patch, never reset worktrees.
    Invoke-Git $src @('apply','--reverse','--check',$savedPatch)
    Invoke-Git $src @('apply','--reverse',$savedPatch)
    try {
        Invoke-Git $src @('apply','--check',$patch)
        Invoke-Git $src @('apply',$patch)
    } catch {
        Invoke-Git $src @('apply',$savedPatch)
        throw 'New GPUI patch failed; prior generated source restored.'
    }
    if (-not (Test-GPUIManifest $manifest)) {
        Invoke-Git $src @('apply','--reverse',$patch)
        Invoke-Git $src @('apply',$savedPatch)
        throw 'New GPUI manifest mismatch; prior generated source restored.'
    }
} else {
    throw 'GPUI source has independent edits or unknown provenance; preserving it. Prepare a fresh generated checkout.'
}
if (-not (Test-GPUIManifest $manifest)) { throw 'GPUI source blob verification failed.' }
Copy-Item -LiteralPath $manifest -Destination $savedManifest -Force
Copy-Item -LiteralPath $patch -Destination $savedPatch -Force
Write-Host "GPUI optics source verified at $rev."
