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

Add-Type -AssemblyName System.Drawing

$PngSrc = Join-Path $Root "assets\ZenIcon.png"
$IcoOut = Join-Path $Root "assets\ZenApp.ico"
$ManifestSrc = Join-Path $Root "msix\AppxManifest.xml"

if (-not (Test-Path $PngSrc)) { throw "Master 512px PNG icon not found: $PngSrc" }
if (-not (Test-Path $ManifestSrc)) { throw "Manifest not found: $ManifestSrc" }

function New-ResizedPngBytes {
    param([System.Drawing.Image]$SrcImg, [int]$Size)
    $dstBmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $dstBmp.SetResolution(96, 96)
    $g = [System.Drawing.Graphics]::FromImage($dstBmp)
    $g.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $wrapAttrs = New-Object System.Drawing.Imaging.ImageAttributes
    $wrapAttrs.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $destRect = New-Object System.Drawing.Rectangle(0, 0, $Size, $Size)
    $g.DrawImage($SrcImg, $destRect, 0, 0, $SrcImg.Width, $SrcImg.Height, [System.Drawing.GraphicsUnit]::Pixel, $wrapAttrs)

    $ms = New-Object System.IO.MemoryStream
    $dstBmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()

    $ms.Dispose()
    $wrapAttrs.Dispose()
    $g.Dispose()
    $dstBmp.Dispose()
    return ,$bytes
}

function Save-ResizedPngFromMaster {
    param([System.Drawing.Image]$SrcImg, [string]$OutPng, [int]$Size)
    $bytes = New-ResizedPngBytes -SrcImg $SrcImg -Size $Size
    [System.IO.File]::WriteAllBytes($OutPng, $bytes)
}

function Save-MultiResIcoFromMaster {
    param([System.Drawing.Image]$SrcImg, [string]$OutIcoPath, [int[]]$Sizes)
    $frames = @()
    foreach ($sz in $Sizes) {
        $frames += ,@($sz, (New-ResizedPngBytes -SrcImg $SrcImg -Size $sz))
    }

    $fs = [System.IO.File]::Create($OutIcoPath)
    $bw = New-Object System.IO.BinaryWriter($fs)
    try {
        # ICONDIR header: reserved(2)=0, type(2)=1 (ICO), count(2)
        $bw.Write([UInt16]0)
        $bw.Write([UInt16]1)
        $bw.Write([UInt16]$frames.Count)

        $offset = 6 + (16 * $frames.Count)
        foreach ($f in $frames) {
            $sz = [int]$f[0]
            $png = [byte[]]$f[1]
            $dim = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
            $bw.Write($dim)              # width
            $bw.Write($dim)              # height
            $bw.Write([byte]0)           # color count
            $bw.Write([byte]0)           # reserved
            $bw.Write([UInt16]1)         # planes
            $bw.Write([UInt16]32)        # bit count
            $bw.Write([UInt32]$png.Length)
            $bw.Write([UInt32]$offset)
            $offset += $png.Length
        }
        foreach ($f in $frames) {
            $bw.Write([byte[]]$f[1])
        }
    } finally {
        $bw.Dispose()
        $fs.Dispose()
    }
}

Write-Host "[1/5] Generating razor-sharp multi-res ZenApp.ico from ZenIcon.png..." -ForegroundColor Cyan
$MasterImg = [System.Drawing.Image]::FromFile($PngSrc)
try {
    Save-MultiResIcoFromMaster -SrcImg $MasterImg -OutIcoPath $IcoOut -Sizes @(16, 24, 32, 48, 64, 128, 256)

    if (-not $SkipCargoBuild) {
        Write-Host "[2/5] Building release binaries (ProcessZenForge.exe & ZenForgeService.exe)..." -ForegroundColor Cyan
        Get-Process -Name "ProcessZenForge","processzen-ui","Process Zen - Forge","ZenForgeService" -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 300
        cargo build --release --workspace
        if ($LASTEXITCODE -ne 0) { throw "Cargo release build failed." }
    }

    $UiExe = Join-Path $Root "target\release\ProcessZenForge.exe"
    $SvcExe = Join-Path $Root "target\release\ZenForgeService.exe"
    foreach ($f in @($UiExe, $SvcExe)) {
        if (-not (Test-Path $f)) { throw "Required binary not found: $f" }
    }

    $DistDir = Join-Path $Root "dist"
    $StageDir = Join-Path $DistDir "msix-staging"
    $StageBin = Join-Path $StageDir "bin"
    $StageAssets = Join-Path $StageDir "assets"

    Write-Host "[3/5] Preparing clean production folder structure & crisp Store/Taskbar PNGs..." -ForegroundColor Cyan
    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    New-Item -ItemType Directory -Path $StageBin, $StageAssets -Force | Out-Null

    Copy-Item $ManifestSrc (Join-Path $StageDir "AppxManifest.xml") -Force
    Copy-Item $UiExe (Join-Path $StageDir "Process Zen - Forge.exe") -Force
    Copy-Item $SvcExe (Join-Path $StageBin "ZenForgeService.exe") -Force

    Save-ResizedPngFromMaster -SrcImg $MasterImg -OutPng (Join-Path $StageAssets "StoreLogo.png") -Size 50
    Save-ResizedPngFromMaster -SrcImg $MasterImg -OutPng (Join-Path $StageAssets "Square44x44Logo.png") -Size 44
    Save-ResizedPngFromMaster -SrcImg $MasterImg -OutPng (Join-Path $StageAssets "Square150x150Logo.png") -Size 150

    foreach ($sz in @(16, 24, 32, 44, 48, 256)) {
        Save-ResizedPngFromMaster -SrcImg $MasterImg -OutPng (Join-Path $StageAssets "Square44x44Logo.targetsize-$($sz)_altform-unplated.png") -Size $sz
        Save-ResizedPngFromMaster -SrcImg $MasterImg -OutPng (Join-Path $StageAssets "Square44x44Logo.targetsize-$($sz)_altform-lightunplated.png") -Size $sz
    }
} finally {
    $MasterImg.Dispose()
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

$MsixOut = Join-Path $DistDir "Process Zen - Forge_1.0.3.0_x64.msix"
if ($MakeAppx) {
    if (Test-Path $MsixOut) { Remove-Item -Force $MsixOut }
    & $MakeAppx.FullName pack /d $StageDir /p $MsixOut /o
    if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed." }
    Write-Host "MSIX created successfully: $MsixOut" -ForegroundColor Green
} else {
    Write-Host "Staging folder ready at: $StageDir" -ForegroundColor Yellow
}
