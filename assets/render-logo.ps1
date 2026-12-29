$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-SquirclePath([float]$X, [float]$Y, [float]$Size, [float]$Radius) {
    $path = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $diameter = 2 * $Radius
    $end = $Size - $diameter
    $path.AddArc($X, $Y, $diameter, $diameter, 180, 90)
    $path.AddArc($X + $end, $Y, $diameter, $diameter, 270, 90)
    $path.AddArc($X + $end, $Y + $end, $diameter, $diameter, 0, 90)
    $path.AddArc($X, $Y + $end, $diameter, $diameter, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-SparklePath([float]$Cx, [float]$Cy, [float]$Radius) {
    $path = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $c = $Radius * 0.175
    $path.AddBezier($Cx, $Cy - $Radius, $Cx + $c, $Cy - $c, $Cx + $c, $Cy - $c, $Cx + $Radius, $Cy)
    $path.AddBezier($Cx + $Radius, $Cy, $Cx + $c, $Cy + $c, $Cx + $c, $Cy + $c, $Cx, $Cy + $Radius)
    $path.AddBezier($Cx, $Cy + $Radius, $Cx - $c, $Cy + $c, $Cx - $c, $Cy + $c, $Cx - $Radius, $Cy)
    $path.AddBezier($Cx - $Radius, $Cy, $Cx - $c, $Cy - $c, $Cx - $c, $Cy - $c, $Cx, $Cy - $Radius)
    $path.CloseFigure()
    return $path
}

function New-Argb([int]$Alpha, [string]$Hex) {
    $base = [System.Drawing.ColorTranslator]::FromHtml("#$Hex")
    return [System.Drawing.Color]::FromArgb($Alpha, $base.R, $base.G, $base.B)
}

function New-MasterLogo {
    $bitmap = [System.Drawing.Bitmap]::new(512, 512, 'Format32bppArgb')
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode = 'AntiAlias'
    $graphics.PixelOffsetMode = 'HighQuality'
    $graphics.Clear([System.Drawing.Color]::Transparent)
    $graphics.ScaleTransform(4, 4)

    $disposables = [System.Collections.Generic.List[object]]::new()

    # Flagship purple-to-magenta diagonal squircle body, centered cleanly for 16px-256px clarity.
    $squircle = New-SquirclePath 8 8 112 28
    $baseBrush = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.PointF]::new(8, 8),
        [System.Drawing.PointF]::new(120, 120),
        (New-Argb 255 'B058FC'),
        (New-Argb 255 'EC4EAE')
    )
    $graphics.FillPath($baseBrush, $squircle)
    $disposables.Add($baseBrush)

    # Clipped glass interior layers (bottom depth, subtle top dome sheen, center sparkle bloom).
    $state = $graphics.Save()
    $graphics.SetClip($squircle)

    $depthPath = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $depthPath.AddEllipse(42, 54, 96, 86)
    $depthBrush = [System.Drawing.Drawing2D.PathGradientBrush]::new($depthPath)
    $depthBrush.CenterColor = (New-Argb 110 'FF5CC0')
    $depthBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 236, 78, 174))
    $graphics.FillPath($depthBrush, $depthPath)
    $disposables.Add($depthPath)
    $disposables.Add($depthBrush)

    $sheenBrush = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.PointF]::new(64, 8),
        [System.Drawing.PointF]::new(64, 58),
        (New-Argb 82 'FFFFFF'),
        [System.Drawing.Color]::FromArgb(0, 255, 255, 255)
    )
    $graphics.FillEllipse($sheenBrush, 4, -18, 120, 74)
    $disposables.Add($sheenBrush)

    $bloomPath = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $bloomPath.AddEllipse(20, 20, 88, 88)
    $bloomBrush = [System.Drawing.Drawing2D.PathGradientBrush]::new($bloomPath)
    $bloomBrush.CenterColor = [System.Drawing.Color]::FromArgb(95, 255, 255, 255)
    $bloomBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 255, 255, 255))
    $graphics.FillPath($bloomBrush, $bloomPath)
    $disposables.Add($bloomPath)
    $disposables.Add($bloomBrush)

    $graphics.Restore($state)

    # Crisp glass inner rim hairline.
    $rimPen = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(128, 255, 255, 255), 1.8)
    $graphics.DrawPath($rimPen, $squircle)
    $disposables.Add($rimPen)

    # Soft halo behind the 4-point sparkle emblem.
    $haloSparkle = New-SparklePath 64 64 38
    $haloBrush = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(62, 255, 255, 255))
    $graphics.FillPath($haloBrush, $haloSparkle)
    $disposables.Add($haloSparkle)
    $disposables.Add($haloBrush)

    # Sharp pure-white 4-point sparkle emblem matching the app's flagship hero identity.
    $sparkle = New-SparklePath 64 64 33
    $sparkleBrush = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(255, 255, 255, 255))
    $graphics.FillPath($sparkleBrush, $sparkle)
    $disposables.Add($sparkle)
    $disposables.Add($sparkleBrush)

    $disposables.Add($squircle)
    foreach ($resource in $disposables) {
        $resource.Dispose()
    }
    $graphics.Dispose()
    return $bitmap
}

$master = New-MasterLogo
try {
    $master.Save((Join-Path $PSScriptRoot 'super-windows.png'), 'Png')
    $sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
    $frames = [System.Collections.Generic.List[byte[]]]::new()
    foreach ($size in $sizes) {
        $image = [System.Drawing.Bitmap]::new($size, $size, 'Format32bppArgb')
        $graphics = [System.Drawing.Graphics]::FromImage($image)
        $stream = [System.IO.MemoryStream]::new()
        try {
            $graphics.InterpolationMode = 'HighQualityBicubic'
            $graphics.PixelOffsetMode = 'HighQuality'
            $graphics.SmoothingMode = 'AntiAlias'
            $graphics.DrawImage($master, 0, 0, $size, $size)
            $image.Save($stream, 'Png')
            $frames.Add($stream.ToArray())
        } finally {
            $graphics.Dispose()
            $image.Dispose()
            $stream.Dispose()
        }
    }
    $file = [System.IO.File]::Create((Join-Path $PSScriptRoot 'super-windows.ico'))
    $writer = [System.IO.BinaryWriter]::new($file)
    try {
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]$sizes.Count)
        $offset = 6 + 16 * $sizes.Count
        for ($index = 0; $index -lt $sizes.Count; $index++) {
            $size = $sizes[$index] % 256
            $writer.Write([byte]$size)
            $writer.Write([byte]$size)
            $writer.Write([uint16]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([uint32]$frames[$index].Length)
            $writer.Write([uint32]$offset)
            $offset += $frames[$index].Length
        }
        foreach ($frame in $frames) {
            $writer.Write($frame)
        }
    } finally {
        $writer.Dispose()
    }
} finally {
    $master.Dispose()
}
