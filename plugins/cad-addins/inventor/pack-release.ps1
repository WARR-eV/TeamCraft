# SPDX-License-Identifier: MPL-2.0
<#
.SYNOPSIS
Builds the Inventor add-in for the released desktop installers and packs it
(docs/src/dev/release-checklist.md, "The CAD add-in in the installers").

.DESCRIPTION
Run on a Windows computer with Inventor 2025 or later, the .NET 8 SDK and Git.
CI cannot build the add-in: it has no Inventor API assembly. The script builds
the Release configuration from the committed source (install.ps1 -StageTo),
checks that exactly the add-in's files came out and none of Autodesk, packs
them into a zip and prints the SHA-256, the version, the commit and the git
tree of plugins/cad-addins. It refuses uncommitted changes there. It uploads
nothing: what is left to do by hand is printed.

.PARAMETER OutDir
Where the zip goes (default: desktop\cad-addins\release, ignored by git).

.PARAMETER InventorInteropPath
Autodesk.Inventor.Interop.dll of another installation (see install.ps1).

.EXAMPLE
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\pack-release.ps1
#>
param(
    [string]$OutDir = "",
    [string]$InventorInteropPath = ""
)
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
if ($OutDir -eq '') { $OutDir = Join-Path $root 'desktop\cad-addins\release' }

$changes = & git -C $root status --porcelain -- plugins/cad-addins
if ($LASTEXITCODE -ne 0) { throw 'git status failed: run the script in a clone of the repository.' }
if ($changes) {
    throw "Uncommitted changes under plugins/cad-addins - commit or remove them first:`n$($changes -join "`n")"
}
$commit = (& git -C $root rev-parse HEAD).Trim()
$tree = (& git -C $root rev-parse HEAD:plugins/cad-addins).Trim()

# nothing left over from an earlier build
foreach ($p in 'core', 'windows', 'inventor') {
    foreach ($d in 'bin', 'obj') {
        $path = Join-Path $root "plugins\cad-addins\$p\$d"
        if (Test-Path $path) { Remove-Item -Recurse -Force $path }
    }
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stage = Join-Path $OutDir ('stage-' + [guid]::NewGuid().ToString('N'))
$install = @{ StageTo = $stage }
if ($InventorInteropPath -ne '') { $install.InventorInteropPath = $InventorInteropPath }
& (Join-Path $PSScriptRoot 'install.ps1') @install

$expected = @(
    'TeamCraft.Inventor.addin',
    'TeamCraft.Inventor.dll',
    'TeamCraft.Inventor.deps.json',
    'TeamCraft.Inventor.pdb',
    'TeamCraft.Cad.Core.dll',
    'TeamCraft.Cad.Core.pdb',
    'TeamCraft.Cad.Windows.dll',
    'TeamCraft.Cad.Windows.pdb'
)
$found = @(Get-ChildItem -Path $stage -Recurse -Force)
$names = @($found | ForEach-Object { $_.Name })
$difference = @(Compare-Object -ReferenceObject $expected -DifferenceObject $names)
if ($difference) {
    throw "Not exactly the add-in's files in ${stage}: $(($difference | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join ', ')"
}
foreach ($f in $found) {
    if ($f.Name -like 'Autodesk*' -or $f.VersionInfo.CompanyName -like '*Autodesk*') {
        throw "An Autodesk file in the output: $($f.Name). It must never be passed on."
    }
}

$deps = Get-Content -Raw (Join-Path $stage 'TeamCraft.Inventor.deps.json') | ConvertFrom-Json
$library = @($deps.libraries.PSObject.Properties.Name | Where-Object { $_ -like 'TeamCraft.Inventor/*' })
if ($library.Count -ne 1) { throw 'TeamCraft.Inventor.deps.json names no version of the add-in.' }
$version = $library[0].Split('/')[1]

$short = $tree.Substring(0, 7)
$tag = "cad-addin-$version-$short"
$name = "teamcraft-inventor-addin-$version-$short.zip"
$zip = Join-Path $OutDir $name
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item -Recurse -Force $stage
$sha = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()

Write-Output ""
Write-Output "Zip:     $zip"
Write-Output "SHA-256: $sha"
Write-Output "Version: $version"
Write-Output "Commit:  $commit"
Write-Output "Tree:    $tree (plugins/cad-addins)"
Write-Output ""
Write-Output "Nothing was uploaded. By hand, only with a written confirmation of Autodesk or a fitting developer licence (release checklist):"
Write-Output "1. gh release create $tag `"$zip`" --repo WARR-eV/TeamCraft --target $commit --prerelease --latest=false --title `"Inventor add-in $version`" --notes `"Built from $commit. Not signed.`""
Write-Output "   (the commit must be on GitHub; the tag must not start with v)"
Write-Output "2. In packaging/cad-addin-pin.json, through a pull request:"
Write-Output "   `"addin`": {"
Write-Output "     `"url`": `"https://github.com/WARR-eV/TeamCraft/releases/download/$tag/$name`","
Write-Output "     `"sha256`": `"$sha`","
Write-Output "     `"version`": `"$version`","
Write-Output "     `"tree`": `"$tree`""
Write-Output "   }"
