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
if (-not @(Invoke-Git $src @('status','--porcelain')).Count) {
    Invoke-Git $src @('apply','--check',$patch)
    Invoke-Git $src @('apply',$patch)
}
$expected = @{}
foreach ($line in Get-Content -LiteralPath $manifest) {
    if ($line -notmatch '^([a-f0-9]{40}) (.+)$') { throw 'Invalid GPUI source manifest.' }
    $expected[$Matches[2]] = $Matches[1]
}
$paths = @(Invoke-Git $src @('diff','--name-only','HEAD'))
if (($paths.Count -ne $expected.Count) -or @(Invoke-Git $src @('ls-files','--others','--exclude-standard')).Count) {
    throw 'GPUI checkout changed outside expected optical sources; preserving it.'
}
foreach ($path in $paths) {
    if (-not $expected.ContainsKey($path) -or (Invoke-Git $src @('hash-object','--no-filters',$path)) -ne $expected[$path]) {
        throw "Unexpected GPUI source $path; preserving it. Prepare a fresh generated checkout."
    }
}
Write-Host "GPUI optics source verified at $rev."
