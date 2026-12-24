# SPDX-License-Identifier: MPL-2.0
<#
.SYNOPSIS
Installs the TeamCraft add-in for Autodesk Inventor 2025 and later for this
user (plugins/cad-addins/README.md).

.DESCRIPTION
Builds the add-in against the Inventor installed on this computer and copies
the manifest and the add-in's own DLLs to
%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\ – the per-user, any-version
folder of registry-free add-ins. No Autodesk file is copied anywhere: the add-in
uses the Inventor API assembly where Inventor installed it. Inventor must be
closed, because it keeps a loaded add-in's DLLs open.

.PARAMETER Uninstall
Removes the add-in folder instead.

.PARAMETER StageTo
Installs nothing: copies the same files into this folder, for an installer of
the desktop app that carries the add-in (desktop/README.md, CAD add-in files
in the installer). Inventor may be running.

.PARAMETER NoBuild
Installs what bin\Release holds already.

.PARAMETER InventorInteropPath
Autodesk.Inventor.Interop.dll of another installation (default: the first of
Inventor 2025, 2026, 2027 under Program Files).

.EXAMPLE
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1
#>
param(
    [switch]$Uninstall,
    [switch]$NoBuild,
    [string]$StageTo = "",
    [string]$InventorInteropPath = ""
)
$ErrorActionPreference = 'Stop'

$target = Join-Path $env:APPDATA 'Autodesk\ApplicationPlugins\TeamCraft'
if ($StageTo -ne '') {
    if ($Uninstall) { throw '-StageTo and -Uninstall do not go together.' }
    $target = $StageTo
}

if ($StageTo -eq '' -and (Get-Process -Name 'Inventor' -ErrorAction SilentlyContinue)) {
    throw 'Inventor is running - close it first: it keeps the add-in loaded.'
}

if ($Uninstall) {
    if (Test-Path $target) {
        Remove-Item -Recurse -Force $target
        Write-Output "Removed $target"
    } else {
        Write-Output "Not installed ($target does not exist)."
    }
    return
}

$project = Join-Path $PSScriptRoot 'TeamCraft.Inventor.csproj'
$out = Join-Path $PSScriptRoot 'bin\Release\net8.0-windows'

if (-not $NoBuild) {
    $buildArgs = @('build', $project, '-c', 'Release', '--nologo')
    if ($InventorInteropPath -ne '') {
        $buildArgs += "-p:InventorInteropPath=$InventorInteropPath"
    }
    & dotnet @buildArgs
    if ($LASTEXITCODE -ne 0) {
        throw 'The add-in did not build.'
    }
}

# never an Autodesk assembly: it stays where Inventor installed it
$autodesk = Get-ChildItem -Path $out -Filter 'Autodesk*' -ErrorAction SilentlyContinue
if ($autodesk) {
    throw "Autodesk files in $out - refusing to install them: $($autodesk.Name -join ', ')"
}

$files = @(
    'TeamCraft.Inventor.addin',
    'TeamCraft.Inventor.dll',
    'TeamCraft.Inventor.deps.json',
    'TeamCraft.Inventor.pdb',
    'TeamCraft.Cad.Core.dll',
    'TeamCraft.Cad.Core.pdb',
    'TeamCraft.Cad.Windows.dll',
    'TeamCraft.Cad.Windows.pdb'
)
foreach ($f in $files) {
    if (-not (Test-Path (Join-Path $out $f))) {
        throw "$f is missing in $out - build first (without -NoBuild)."
    }
}

New-Item -ItemType Directory -Force -Path $target | Out-Null
foreach ($f in $files) {
    Copy-Item -Path (Join-Path $out $f) -Destination $target -Force
}
if ($StageTo -ne '') {
    Write-Output "Staged in $target"
    return
}
Write-Output "Installed to $target"
Write-Output 'Start Inventor: the TeamCraft tab and panel appear once a document is open.'
