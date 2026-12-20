# Genera el icono de Grabador Pro a partir del logotipo de la app:
#   assets\icon.ico   - multi-tamaño (16-256) para el ejecutable e instalador
#   assets\icon.rgba  - 64×64 RGBA para el icono de la ventana (egui)
#   assets\icon.png   - 256×256 para documentación
#
# Uso:  pwsh -File scripts\make-icon.ps1

Add-Type -AssemblyName System.Drawing

$root = Split-Path $PSScriptRoot -Parent
$assets = Join-Path $root "assets"
New-Item -ItemType Directory -Force $assets | Out-Null

function New-LogoBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    $pad = [float][math]::Max(0.5, $size * 0.03)
    $w = [float]($size - 2 * $pad)
    $radius = [float]($size * 0.22)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $radius * 2
    $path.AddArc($pad, $pad, $d, $d, 180, 90)
    $path.AddArc(($pad + $w - $d), $pad, $d, $d, 270, 90)
    $path.AddArc(($pad + $w - $d), ($pad + $w - $d), $d, $d, 0, 90)
    $path.AddArc($pad, ($pad + $w - $d), $d, $d, 90, 90)
    $path.CloseFigure()

    $bg = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 14, 20, 28))
    $g.FillPath($bg, $path)
    $border = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 35, 48, 64), [float][math]::Max(1.0, $size * 0.025))
    $g.DrawPath($border, $path)

    $red = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 255, 70, 84))
    $outer = [float]($size * 0.58)
    $g.FillEllipse($red, [float](($size - $outer) / 2), [float](($size - $outer) / 2), $outer, $outer)
    $white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
    $inner = [float]($size * 0.18)
    $g.FillEllipse($white, [float](($size - $inner) / 2), [float](($size - $inner) / 2), $inner, $inner)

    $g.Dispose()
    return $bmp
}

function Get-IconEntry($bmp) {
    $w = $bmp.Width
    $h = $bmp.Height
    $stride = $w * 4
    $pixels = New-Object byte[] ($stride * $h)
    $maskStride = [int]([math]::Ceiling($w / 32.0) * 4)
    $mask = New-Object byte[] ($maskStride * $h)
    for ($y = 0; $y -lt $h; $y++) {
        $row = $h - 1 - $y
        for ($x = 0; $x -lt $w; $x++) {
            $c = $bmp.GetPixel($x, $row)
            $i = $y * $stride + $x * 4
            $pixels[$i] = $c.B
            $pixels[$i + 1] = $c.G
            $pixels[$i + 2] = $c.R
            $pixels[$i + 3] = $c.A
            if ($c.A -eq 0) {
                $m = $y * $maskStride + [math]::Floor($x / 8)
                $mask[$m] = $mask[$m] -bor (0x80 -shr ($x % 8))
            }
        }
    }
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([uint32]40)
    $bw.Write([int32]$w)
    $bw.Write([int32]($h * 2))
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]0)
    $bw.Write([uint32]($pixels.Length + $mask.Length))
    $bw.Write([int32]0)
    $bw.Write([int32]0)
    $bw.Write([uint32]0)
    $bw.Write([uint32]0)
    $bw.Write($pixels)
    $bw.Write($mask)
    $bw.Flush()
    return , $ms.ToArray()
}

$sizes = @(16, 24, 32, 48, 64, 128, 256)
$entries = @()
foreach ($size in $sizes) {
    $bmp = New-LogoBitmap $size
    $entries += , @{ Size = $size; Data = (Get-IconEntry $bmp) }
    $bmp.Dispose()
}

$icoPath = Join-Path $assets "icon.ico"
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]$entries.Count)
$offset = 6 + 16 * $entries.Count
foreach ($entry in $entries) {
    $size = $entry.Size
    $dim = if ($size -ge 256) { 0 } else { $size }
    $bw.Write([byte]$dim)
    $bw.Write([byte]$dim)
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$entry.Data.Length)
    $bw.Write([uint32]$offset)
    $offset += $entry.Data.Length
}
foreach ($entry in $entries) {
    $bw.Write($entry.Data)
}
$bw.Flush()
$bw.Dispose()
$fs.Dispose()
Write-Host "Icono generado: assets\icon.ico ($((Get-Item $icoPath).Length) bytes)"

# RGBA 64×64 para el icono de la ventana
$bmp = New-LogoBitmap 64
$rgba = New-Object byte[] (64 * 64 * 4)
for ($y = 0; $y -lt 64; $y++) {
    for ($x = 0; $x -lt 64; $x++) {
        $c = $bmp.GetPixel($x, $y)
        $i = ($y * 64 + $x) * 4
        $rgba[$i] = $c.R
        $rgba[$i + 1] = $c.G
        $rgba[$i + 2] = $c.B
        $rgba[$i + 3] = $c.A
    }
}
$bmp.Dispose()
[System.IO.File]::WriteAllBytes((Join-Path $assets "icon.rgba"), $rgba)

$png = New-LogoBitmap 256
$png.Save((Join-Path $assets "icon.png"), [System.Drawing.Imaging.ImageFormat]::Png)
$png.Dispose()
Write-Host "Icono de ventana generado: assets\icon.rgba y assets\icon.png"
