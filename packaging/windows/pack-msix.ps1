<#
.SYNOPSIS
Packs an already built sortwren.exe as an unsigned MSIX for the Microsoft Store.

.DESCRIPTION
Tauri does not build MSIX packages. This script stages the release executable
and icons, fills in AppxManifest.template.xml and runs MakeAppx from the Windows
SDK. The Store signs the package after certification, so it is not signed here.

The identity values are public. Copy them exactly from Partner Center > your
app > Product identity, and pass them as parameters or environment variables.

.EXAMPLE
pnpm tauri build --no-bundle
./packaging/windows/pack-msix.ps1 -IdentityName '12345Example.Sortwren' `
  -Publisher 'CN=00000000-0000-0000-0000-000000000000' -PublisherDisplayName 'Example Ltd'
#>
[CmdletBinding()]
param(
    [string] $IdentityName = $env:MSIX_IDENTITY_NAME,
    [string] $Publisher = $env:MSIX_PUBLISHER,
    [string] $PublisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME,
    # Defaults to the version in Cargo.toml.
    [string] $Version,
    [ValidateSet('x64', 'arm64')]
    [string] $Architecture = 'x64',
    [string] $Executable,
    [string] $OutputDirectory,
    # Found in the Windows SDK when not given.
    [string] $MakeAppx
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$icons = Join-Path $root 'src-tauri/icons'
if (-not $Executable) { $Executable = Join-Path $root 'target/release/sortwren.exe' }
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'target/release/bundle/msix' }

function Get-CargoVersion {
    $manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
    if ($manifest -notmatch '(?ms)^\[workspace\.package\]\s*$.*?^version\s*=\s*"([^"]+)"') {
        throw 'No version found under [workspace.package] in Cargo.toml. Pass -Version instead.'
    }
    return $Matches[1]
}

function ConvertTo-PackageVersion([string] $AppVersion) {
    if ($AppVersion -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
        throw "Version '$AppVersion' cannot be used for the Store. Use three numbers, for example 1.2.0."
    }
    $parts = $Matches[1..3] | ForEach-Object { [long] $_ }
    if ($parts[0] -eq 0) {
        throw "Version '$AppVersion' cannot be used for the Store, which does not accept 0 as the first number. Release 1.0.0 or later, or pass -Version for a test package."
    }
    if ($parts | Where-Object { $_ -gt 65535 }) {
        throw "Version '$AppVersion' cannot be used for the Store. Each number must be 65535 or lower."
    }
    # The Store reserves the fourth number and requires 0.
    return ($parts -join '.') + '.0'
}

function Find-MakeAppx {
    $kits = if (${env:ProgramFiles(x86)}) { Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin' }
    $found = if ($kits -and (Test-Path $kits)) {
        Get-ChildItem $kits -Directory |
            Where-Object { $_.Name -match '^\d+(\.\d+){3}$' } |
            Sort-Object { [version] $_.Name } -Descending |
            ForEach-Object { Join-Path $_.FullName 'x64/makeappx.exe' } |
            Where-Object { Test-Path $_ } |
            Select-Object -First 1
    }
    if (-not $found) {
        throw 'MakeAppx.exe was not found. Install the Windows SDK, or pass its path with -MakeAppx.'
    }
    return $found
}

$identity = [ordered]@{
    MSIX_IDENTITY_NAME          = $IdentityName
    MSIX_PUBLISHER              = $Publisher
    MSIX_PUBLISHER_DISPLAY_NAME = $PublisherDisplayName
}
$missing = @($identity.Keys | Where-Object { [string]::IsNullOrWhiteSpace($identity[$_]) })
if ($missing) {
    throw "Missing Store identity: $($missing -join ', '). Copy the values from Partner Center > your app > Product identity."
}
if ($Publisher -notmatch '^CN=') {
    throw "The publisher must start with 'CN='. Copy 'Package/Identity/Publisher' from Partner Center exactly."
}
if (-not (Test-Path $Executable -PathType Leaf)) {
    throw "No executable at '$Executable'. Run 'pnpm tauri build --no-bundle' first."
}

if (-not $Version) { $Version = Get-CargoVersion }
$packageVersion = ConvertTo-PackageVersion $Version
if (-not $MakeAppx) { $MakeAppx = Find-MakeAppx }

$layout = Join-Path $OutputDirectory 'layout'
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
$assets = New-Item -ItemType Directory -Force (Join-Path $layout 'Assets')

Copy-Item $Executable (Join-Path $layout 'sortwren.exe')
foreach ($icon in 'StoreLogo', 'Square44x44Logo', 'Square71x71Logo', 'Square150x150Logo', 'Square310x310Logo') {
    Copy-Item (Join-Path $icons "$icon.png") $assets
}

$values = @{
    IdentityName         = $IdentityName
    Publisher            = $Publisher
    PublisherDisplayName = $PublisherDisplayName
    Version              = $packageVersion
    Architecture         = $Architecture
}
$manifest = Get-Content -Raw (Join-Path $PSScriptRoot 'AppxManifest.template.xml')
foreach ($key in $values.Keys) {
    $manifest = $manifest.Replace("{{$key}}", [System.Security.SecurityElement]::Escape($values[$key]))
}
Set-Content (Join-Path $layout 'AppxManifest.xml') $manifest -NoNewline -Encoding utf8

$package = Join-Path $OutputDirectory "Sortwren_${packageVersion}_$Architecture.msix"
& $MakeAppx pack /o /d $layout /p $package | Out-Host
if ($LASTEXITCODE -ne 0) {
    throw "MakeAppx failed with exit code $LASTEXITCODE. Its output above says which part of the package was rejected."
}
Write-Output $package
