# Use the current x64 Developer PowerShell, or discover Visual Studio for this process only.
# No installation, elevated rights, user music scanning, account access, automatic launch, or publication.
[CmdletBinding()]
param(
    [string]$OutputDirectory = '',
    [ValidateSet('release','dev')][string]$Profile = 'release',
    [switch]$Stable,
    [ValidateRange(1,16)][int]$Jobs = 2,
    [switch]$Offline,
    [switch]$RunTests
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Run-Native([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed (exit $LASTEXITCODE)." }
}
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'This script requires Windows x64.'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$source = Join-Path $root 'rust/listenfree'
if (-not (Test-Path -LiteralPath (Join-Path $source 'Cargo.toml') -PathType Leaf)) { throw 'Formal Rust workspace missing; expected rust/listenfree on codex/local-next.' }
if (Test-Path -LiteralPath (Join-Path $source '.env')) { throw 'Refusing to build with a .env file in the source workspace.' }
if (!$env:VSCMD_ARG_TGT_ARCH) {
    $locator = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $locator -PathType Leaf) {
        $vs = & $locator -latest -prerelease -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($vs) {
            Import-Module (Join-Path $vs 'Common7\Tools\Microsoft.VisualStudio.DevShell.dll')
            Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -no_logo'
        }
    }
}
foreach ($program in @('git.exe','rustup.exe','cargo.exe','cl.exe','rc.exe','cmake.exe')) {
    if (-not (Get-Command $program -ErrorAction SilentlyContinue)) { throw "Missing $program. Use x64 Developer PowerShell with MSVC, Windows SDK, CMake, Git and Rustup installed." }
}
if ($env:VSCMD_ARG_TGT_ARCH -and $env:VSCMD_ARG_TGT_ARCH -ne 'x64') { throw 'Use an x64 developer shell, not x86/ARM64.' }
if ($env:WindowsSdkVerBinPath) {
    $sdk = Join-Path $env:WindowsSdkVerBinPath 'x64'
    $rc = Join-Path $sdk 'rc.exe'
    if ((Test-Path -LiteralPath $rc) -and (Get-Command rc.exe).Source -ne [IO.Path]::GetFullPath($rc)) {
        $env:PATH = "$sdk;$env:PATH"
    }
    $fxc = Join-Path $sdk 'fxc.exe'
    if (!$env:GPUI_FXC_PATH -and (Test-Path -LiteralPath $fxc)) { $env:GPUI_FXC_PATH = $fxc }
}
Write-Host "MSVC: $((Get-Command cl.exe).Source) | SDK: $((Get-Command rc.exe).Source)"
& (Join-Path $PSScriptRoot 'prepare-listenfree-gpui.ps1') -Offline:$Offline
$target = 'x86_64-pc-windows-msvc'
$toolchain = '1.100.1-x86_64-pc-windows-msvc'
$installed = & rustup.exe toolchain list
if ($LASTEXITCODE -ne 0 -or -not ($installed -match "^$([regex]::Escape($toolchain))(\s|$)")) { throw "Install the explicit toolchain first: rustup toolchain install $toolchain --profile minimal" }
$targets = & rustup.exe target list --installed --toolchain $toolchain
if ($LASTEXITCODE -ne 0 -or $targets -notcontains $target) { throw "Install target: rustup target add $target --toolchain $toolchain" }
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root ('artifacts/windows-x64-local-' + [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss')) }
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) { throw 'Output directory must not already exist; choose a fresh directory.' }
# Use a dedicated worktree-relative target directory; Cargo resumes its dependency cache.
$targetDir = Join-Path $source 'target'
$env:CARGO_TARGET_DIR = $targetDir
$sha = (& git.exe -C $root rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $sha -notmatch '^[0-9a-f]{40}$') { throw 'Unable to identify source checkout.' }
# Avoid upstream build.rs requiring its own .git directory; use this source revision.
if ($Stable -and $Profile -ne 'release') { throw 'Stable packages require the release profile.' }
$env:MELIORA_RELEASE_CHANNEL = if ($Stable) { 'stable' } else { 'dev' }
$env:MELIORA_VERSION_ID = if ($Stable) { '' } else { $sha.Substring(0, 12) }
$common = @("+$toolchain", '--locked', '--no-default-features', '--features', 'online_sources', '--target', $target, '-j', [string]$Jobs)
if ($Offline) { $common += '--offline' }
$hostSource = Join-Path $root 'rust/sourcehost'
if (-not (Test-Path -LiteralPath (Join-Path $hostSource 'Cargo.lock') -PathType Leaf)) { throw 'Locked SourceHost workspace missing.' }
$hostCommon = @("+$toolchain", 'build', '--manifest-path', (Join-Path $hostSource 'Cargo.toml'), '--locked', '--target', $target, '-j', [string]$Jobs, '--bin', 'listenfree-sourcehost')
if ($Offline) { $hostCommon += '--offline' }
if ($Profile -eq 'release') { $hostCommon += '--release'; $hostProfile = 'release' } else { $hostProfile = 'debug' }
Run-Native 'cargo.exe' $hostCommon
$hostExe = Join-Path $targetDir "$target/$hostProfile/listenfree-sourcehost.exe"
if (-not (Test-Path -LiteralPath $hostExe -PathType Leaf)) { throw 'SourceHost executable missing.' }
$hostStream = [IO.File]::OpenRead($hostExe)
try {
    $reader = New-Object IO.BinaryReader($hostStream)
    if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'SourceHost is not PE.' }
    $hostStream.Position = 0x3c
    $off = $reader.ReadInt32()
    if ($off -lt 0x40 -or $off -gt ($hostStream.Length - 26)) { throw 'Invalid SourceHost PE header.' }
    $hostStream.Position = $off
    if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected AMD64 SourceHost PE.' }
} finally { $hostStream.Dispose() }
$previousTestHost = [Environment]::GetEnvironmentVariable('LISTENFREE_TEST_SOURCEHOST','Process')
Push-Location -LiteralPath $source
try {
    if ($RunTests) {
        $env:LISTENFREE_TEST_SOURCEHOST = $hostExe
        $hostTests = @("+$toolchain",'test','--manifest-path',(Join-Path $hostSource 'Cargo.toml'),'--locked','--target',$target,'-j',[string]$Jobs)
        if ($Offline) { $hostTests += '--offline' }
        Run-Native 'cargo.exe' $hostTests
        Run-Native 'cargo.exe' (@($common[0], 'test') + $common[1..($common.Length-1)] + @('--workspace','--lib'))
        Run-Native 'cargo.exe' (@($common[0], 'test') + $common[1..($common.Length-1)] + @('--bin','meliora'))
    }
    $build = @($common[0], 'build') + $common[1..($common.Length-1)] + @('--bin','meliora')
    if ($Profile -eq 'release') { $build += '--release'; $profileFolder = 'release' } else { $profileFolder = 'debug' }
    Run-Native 'cargo.exe' $build
    $coreBuild = @($common[0], 'build') + $common[1..($common.Length-1)] + @('-p','meliora-playback','--bin','listenfree-core')
    if ($Profile -eq 'release') { $coreBuild += '--release' }
    Run-Native 'cargo.exe' $coreBuild
    $coreExe = Join-Path $targetDir "$target/$profileFolder/listenfree-core.exe"
    if (-not (Test-Path -LiteralPath $coreExe -PathType Leaf)) { throw 'Playback core executable missing.' }
    $coreStream = [IO.File]::OpenRead($coreExe)
    try {
        $reader = New-Object IO.BinaryReader($coreStream)
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Playback core is not PE.' }
        $coreStream.Position = 0x3c
        $off = $reader.ReadInt32()
        if ($off -lt 0x40 -or $off -gt ($coreStream.Length - 26)) { throw 'Invalid playback core PE header.' }
        $coreStream.Position = $off
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected Windows AMD64 playback core.' }
    } finally { $coreStream.Dispose() }
    $exe = Join-Path $targetDir "$target/$profileFolder/meliora.exe"
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'No executable generated.' }
    $stream = [IO.File]::OpenRead($exe)
    try {
        $reader = New-Object IO.BinaryReader($stream)
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Not a PE file.' }
        $stream.Position = 0x3c
        $peOffset = $reader.ReadInt32()
        if ($peOffset -lt 0x40 -or $peOffset -gt ($stream.Length - 26)) { throw 'Invalid PE header.' }
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected Windows AMD64 PE executable.' }
    } finally { $stream.Dispose() }
    # Only create the user-facing directory after successful build. Do not replace an existing one.
    if (Test-Path -LiteralPath $out) { throw 'Output directory appeared during build; preserving it.' }
    New-Item -ItemType Directory -Path $out | Out-Null
    $destination = Join-Path $out 'ListenFreeNext.exe'
    Copy-Item -LiteralPath $exe -Destination $destination
    $hostDestination = Join-Path $out "listenfree-sourcehost.exe"
    Copy-Item -LiteralPath $hostExe -Destination $hostDestination
    $coreDestination = Join-Path $out "listenfree-core.exe"
    Copy-Item -LiteralPath $coreExe -Destination $coreDestination
    [IO.File]::WriteAllText((Join-Path $out 'ListenFreeNext.portable'), "ListenFree Next Preview portable v1`n", (New-Object Text.UTF8Encoding($false)))
    Copy-Item -LiteralPath (Join-Path $source 'LICENSE') -Destination (Join-Path $out 'LICENSE-Meliora.txt')
    Copy-Item -LiteralPath (Join-Path $source 'UPSTREAM.md') -Destination $out
    $notices = Join-Path $out 'third-party-notices'
    New-Item -ItemType Directory -Path $notices | Out-Null
    foreach ($file in @('assets/fonts/ATTRIBUTION.md','assets/fonts/LICENSE-Inter-OFL.txt','assets/fonts/LICENSE-Lexend-OFL.txt','assets/fonts/LICENSE-RobotoMono-APACHE.txt','assets/icons/LICENSE','assets/icons/LICENSE-meliora-icons','assets/icons/ATTRIBUTION-ListenFree.md','vendor/ATTRIBUTION.md','vendor/image-trim/LICENSE-APACHE','vendor/image-trim/LICENSE-MIT','vendor/gpui-unofficial-shim/LICENSE-APACHE')) {
        $noticeName = $file.Replace('/','-')
        Copy-Item -LiteralPath (Join-Path $source $file) -Destination (Join-Path $notices $noticeName)
    }
    Copy-Item -LiteralPath (Join-Path $source "vendor/gpui-ce/LICENSE.md") -Destination (Join-Path $notices "GPUI-CE-LICENSE.md")
    Copy-Item -LiteralPath (Join-Path $source "vendor/gpui-ce-optics/README.md") -Destination (Join-Path $notices "GPUI-CE-OPTICS.md")
    Copy-Item -LiteralPath (Join-Path $hostSource "DEPENDENCIES.md") -Destination (Join-Path $notices "SourceHost-DEPENDENCIES.md")
    # Keep the complete nested attribution directories (relative references in
    # the upstream notices remain valid). This is not distribution clearance.
    Copy-Item -LiteralPath (Join-Path $source 'vendor/notices/opencc-fmmseg-0.13.3') -Destination $notices -Recurse
    Copy-Item -LiteralPath (Join-Path $source 'vendor/notices/folia') -Destination $notices -Recurse
    Copy-Item -LiteralPath (Join-Path $root 'docs/third-party/account-crypto') -Destination $notices -Recurse
    Copy-Item -LiteralPath (Join-Path $root 'docs/third-party/quick-xml-0.41.0-LICENSE-MIT.md') -Destination $notices
    [IO.File]::WriteAllText((Join-Path $out 'BUILD.txt'), "Source: $sha`nTarget: $target`nProfile: $Profile`nChannel: $env:MELIORA_RELEASE_CHANNEL`nSHA256: $((Get-FileHash -Algorithm SHA256 -LiteralPath $destination).Hash)`nSourceHost SHA256: $((Get-FileHash -Algorithm SHA256 -LiteralPath $hostDestination).Hash)`nPlaybackCore SHA256: $((Get-FileHash -Algorithm SHA256 -LiteralPath $coreDestination).Hash)`nPrivate developer build; no redistribution clearance.`n", (New-Object Text.UTF8Encoding($false)))
    Write-Host "Built $destination. No application was launched. See docs/windows-local-acceptance.md."
} finally {
    [Environment]::SetEnvironmentVariable('LISTENFREE_TEST_SOURCEHOST',$previousTestHost,'Process')
    Pop-Location
}
