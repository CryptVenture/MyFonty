<#
.SYNOPSIS
  MyFonty CLI installer for Windows (optional convenience; see docs/INSTALLERS.md).
.DESCRIPTION
  Downloads myfonty-<version>-<arch>-pc-windows-msvc.zip, verifies its SHA-256 against the release's
  SHA256SUMS and installs myfonty.exe to %LOCALAPPDATA%\MyFonty\bin. No administrator rights needed.
  PATH is only changed for the current user and only with -AddToPath.
.EXAMPLE
  irm https://github.com/CryptVenture/MyFonty/releases/latest/download/install.ps1 | iex
.EXAMPLE
  .\install.ps1 -Version 0.1.0 -AddToPath
#>
[CmdletBinding()]
param(
  [string]$Version = $env:MYFONTY_VERSION,
  [string]$InstallDir = $(Join-Path $env:LOCALAPPDATA 'MyFonty\bin'),
  [string]$Repo = $(if ($env:MYFONTY_REPO) { $env:MYFONTY_REPO } else { 'CryptVenture/MyFonty' }),
  [switch]$AddToPath
)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
if (-not $Version) {
  $final = (Invoke-WebRequest -Uri "https://github.com/$Repo/releases/latest" -MaximumRedirection 5 -UseBasicParsing).BaseResponse
  $Version = ([string]$final.ResponseUri.AbsoluteUri -replace '.*/tag/v', '')
}
$Version = $Version.TrimStart('v')
if (-not $Version) { throw 'could not determine the version' }

$name = "myfonty-$Version-$arch-pc-windows-msvc"
$base = "https://github.com/$Repo/releases/download/v$Version"
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("myfonty-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  Write-Host "Downloading $name.zip ..."
  Invoke-WebRequest -Uri "$base/$name.zip" -OutFile "$tmp\$name.zip" -UseBasicParsing
  Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile "$tmp\SHA256SUMS" -UseBasicParsing

  $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { ($_ -split '\s+')[1].TrimStart('*') -eq "$name.zip" } | Select-Object -First 1
  if (-not $line) { throw "$name.zip is not listed in SHA256SUMS" }
  $expected = ($line -split '\s+')[0].ToLowerInvariant()
  $actual = (Get-FileHash "$tmp\$name.zip" -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($expected -ne $actual) { throw "checksum mismatch (expected $expected, got $actual); nothing installed" }
  Write-Host "Checksum OK ($actual)"

  Expand-Archive -Path "$tmp\$name.zip" -DestinationPath $tmp -Force
  New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
  Copy-Item "$tmp\$name\myfonty.exe" (Join-Path $InstallDir 'myfonty.exe') -Force
  Write-Host "Installed $InstallDir\myfonty.exe"
  & (Join-Path $InstallDir 'myfonty.exe') --version
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($userPath -split ';') -notcontains $InstallDir) {
  if ($AddToPath) {
    [Environment]::SetEnvironmentVariable('Path', ($userPath.TrimEnd(';') + ';' + $InstallDir), 'User')
    Write-Host "Added $InstallDir to your user PATH (open a new terminal)."
  } else {
    Write-Host "Note: $InstallDir is not on your PATH. Re-run with -AddToPath, or add it in Settings > System > About > Advanced system settings."
  }
}
