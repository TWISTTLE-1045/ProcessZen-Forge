<#
.SYNOPSIS
    Builds release binaries and packages a clean production MSIX layout for Process Zen - Forge.
#>
param(
    [switch]$SkipCargoBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not $SkipCargoBuild) {
    Write-Host "[1/4] Building release binaries (ProcessZenForge.exe & ZenForgeService.exe)..." -ForegroundColor Cyan
    Get-Process -Name "ProcessZenForge","processzen-ui" -ErrorAction SilentlyContinue | Stop-Process -Force
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw "Cargo release build failed." }
}

$UiExe = Join-Path $Root "target\release\ProcessZenForge.exe"
$SvcExe = Join-Path $Root "target\release\ZenForgeService.exe"
$ManifestSrc = Join-Path $Root "msix\AppxManifest.xml"
$IconSrc = Join-Path $Root "assets\ZenApp.ico"

foreach ($f in @($UiExe, $SvcExe, $ManifestSrc, $IconSrc)) {
    if (-not (Test-Path $f)) { throw "Required file not found: $f" }
}

$DistDir = Join-Path $Root "dist"
$StageDir = Join-Path $DistDir "msix-staging"
$StageBin = Join-Path $StageDir "bin"
$StageAssets = Join-Path $StageDir "assets"

Write-Host "[2/4] Preparing clean production folder structure..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Path $StageBin, $StageAssets -Force | Out-Null

Copy-Item $ManifestSrc (Join-Path $StageDir "AppxManifest.xml") -Force
Copy-Item $UiExe (Join-Path $StageDir "Process Zen - Forge.exe") -Force
Copy-Item $SvcExe (Join-Path $StageBin "ZenForgeService.exe") -Force

Write-Host "[3/4] Generating crisp Microsoft Store PNG logos from ZenApp.ico..." -ForegroundColor Cyan
Add-Type -AssemblyName System.Drawing

function Save-ResizedPng {
    param([string]$IcoPath, [string]$OutPng, [int]$Size)
    $icon = New-Object System.Drawing.Icon($IcoPath, $Size, $Size)
    $srcBmp = $icon.ToBitmap()
    $dstBmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($dstBmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.DrawImage($srcBmp, 0, 0, $Size, $Size)
    $dstBmp.Save($OutPng, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose()
    $dstBmp.Dispose()
    $srcBmp.Dispose()
    $icon.Dispose()
}

Save-ResizedPng -IcoPath $IconSrc -OutPng (Join-Path $StageAssets "StoreLogo.png") -Size 50
Save-ResizedPng -IcoPath $IconSrc -OutPng (Join-Path $StageAssets "Square44x44Logo.png") -Size 44
Save-ResizedPng -IcoPath $IconSrc -OutPng (Join-Path $StageAssets "Square150x150Logo.png") -Size 150

foreach ($sz in @(16, 24, 32, 44, 48, 256)) {
    Save-ResizedPng -IcoPath $IconSrc -OutPng (Join-Path $StageAssets "Square44x44Logo.targetsize-$($sz)_altform-unplated.png") -Size $sz
    Save-ResizedPng -IcoPath $IconSrc -OutPng (Join-Path $StageAssets "Square44x44Logo.targetsize-$($sz)_altform-lightunplated.png") -Size $sz
}

Write-Host "[4/5] Generating resources.pri for unplated Taskbar & Start Menu icons..." -ForegroundColor Cyan
$MakePri = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makepri.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1

if ($MakePri) {
    $PriCfg = Join-Path $DistDir "priconfig.xml"
    & $MakePri.FullName createconfig /cf $PriCfg /dq en-US /o
    if ($LASTEXITCODE -ne 0) { throw "MakePri createconfig failed." }
    & $MakePri.FullName new /pr $StageDir /cf $PriCfg /mn (Join-Path $StageDir "AppxManifest.xml") /of (Join-Path $StageDir "resources.pri") /o
    if ($LASTEXITCODE -ne 0) { throw "MakePri new failed." }
    Remove-Item $PriCfg -Force -ErrorAction SilentlyContinue
} else {
    Write-Host "Warning: makepri.exe not found; unplated icon qualifiers may not be indexed." -ForegroundColor Yellow
}

Write-Host "[5/5] Packaging MSIX..." -ForegroundColor Cyan
$MakeAppx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1

$MsixOut = Join-Path $DistDir "Process Zen - Forge_1.0.1.0_x64.msix"
if ($MakeAppx) {
    if (Test-Path $MsixOut) { Remove-Item -Force $MsixOut }
    & $MakeAppx.FullName pack /d $StageDir /p $MsixOut /o
    if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed." }
    Write-Host "MSIX created successfully: $MsixOut" -ForegroundColor Green
} else {
    Write-Host "Staging folder ready at: $StageDir" -ForegroundColor Yellow
    Write-Host "Install Windows 10/11 SDK to run makeappx.exe, then pack with:" -ForegroundColor Yellow
    Write-Host "  makeappx.exe pack /d `"$StageDir`" /p `"$MsixOut`" /o"
}
