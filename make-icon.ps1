param(
    [string]$Source = '',
    [string]$PreviewDir = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2.0
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-SparkPath([float]$cx, [float]$cy, [float]$outer, [float]$waist) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $top    = New-Object System.Drawing.PointF($cx, ($cy - $outer))
    $right  = New-Object System.Drawing.PointF(($cx + $outer), $cy)
    $bottom = New-Object System.Drawing.PointF($cx, ($cy + $outer))
    $left   = New-Object System.Drawing.PointF(($cx - $outer), $cy)

    $cTR = New-Object System.Drawing.PointF(($cx + $waist), ($cy - $waist))
    $cBR = New-Object System.Drawing.PointF(($cx + $waist), ($cy + $waist))
    $cBL = New-Object System.Drawing.PointF(($cx - $waist), ($cy + $waist))
    $cTL = New-Object System.Drawing.PointF(($cx - $waist), ($cy - $waist))

    $path.AddBezier($top, $cTR, $cTR, $right)
    $path.AddBezier($right, $cBR, $cBR, $bottom)
    $path.AddBezier($bottom, $cBL, $cBL, $left)
    $path.AddBezier($left, $cTL, $cTL, $top)
    $path.CloseFigure()
    return $path
}

function Fill-SmoothRadialGlow($g, [float]$cx, [float]$cy, [float]$radius, [int]$maxAlpha, [int]$r, [int]$grn, [int]$b) {
    $ep = New-Object System.Drawing.Drawing2D.GraphicsPath
    $ep.AddEllipse($cx - $radius, $cy - $radius, $radius * 2.0, $radius * 2.0)
    $pgb = New-Object System.Drawing.Drawing2D.PathGradientBrush($ep)
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend(5)
    # Note: In PathGradientBrush, Position 0.0 is the outer boundary and 1.0 is the center point!
    $blend.Positions = @(0.0, 0.25, 0.55, 0.80, 1.0)
    $blend.Colors = @(
        [System.Drawing.Color]::FromArgb(0, $r, $grn, $b),
        [System.Drawing.Color]::FromArgb([int]($maxAlpha * 0.08), $r, $grn, $b),
        [System.Drawing.Color]::FromArgb([int]($maxAlpha * 0.30), $r, $grn, $b),
        [System.Drawing.Color]::FromArgb([int]($maxAlpha * 0.65), $r, $grn, $b),
        [System.Drawing.Color]::FromArgb($maxAlpha, $r, $grn, $b)
    )
    $pgb.InterpolationColors = $blend
    $pgb.CenterPoint = New-Object System.Drawing.PointF($cx, $cy)
    $g.FillPath($pgb, $ep)
    $pgb.Dispose()
    $ep.Dispose()
}

function Render-VectorLogo([int]$targetSize) {
    $ss = [Math]::Max(256, $targetSize * 4)
    $hi = New-Object System.Drawing.Bitmap($ss, $ss, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($hi)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::FromArgb(0, 0, 0, 0))

    $s = [float]$ss
    $small = ($targetSize -le 24)

    $pad = if ($small) { $s * 0.035 } else { $s * 0.055 }
    $box = $s - 2.0 * $pad
    $rad = $box * 0.235

    # Soft outer drop shadow
    if (-not $small) {
        $shadowPath = New-RoundedRectPath $pad ($pad + $s * 0.016) $box $box $rad
        $shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(60, 2, 6, 18))
        $g.FillPath($shadowBrush, $shadowPath)
        $shadowBrush.Dispose()
        $shadowPath.Dispose()
    }

    # Deep Obsidian-Sapphire Squircle Tile
    $tilePath = New-RoundedRectPath $pad $pad $box $box $rad
    $tileRect = New-Object System.Drawing.RectangleF($pad, $pad, $box, $box)
    $baseGrad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $tileRect,
        [System.Drawing.Color]::FromArgb(255, 20, 32, 58),
        [System.Drawing.Color]::FromArgb(255, 8, 13, 25),
        52.0
    )
    $g.FillPath($baseGrad, $tilePath)
    $baseGrad.Dispose()

    $oldClip = $g.Clip
    $g.SetClip($tilePath)
    Fill-SmoothRadialGlow $g ($s * 0.26) ($s * 0.76) ($s * 0.62) 64 6 182 212
    Fill-SmoothRadialGlow $g ($s * 0.76) ($s * 0.24) ($s * 0.56) 72 245 158 11
    $g.Clip = $oldClip

    # Frosted specular glass rim
    $rimGrad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $tileRect,
        [System.Drawing.Color]::FromArgb(105, 165, 243, 252),
        [System.Drawing.Color]::FromArgb(45, 51, 65, 85),
        55.0
    )
    $rimPen = New-Object System.Drawing.Pen($rimGrad, ($s * 0.013))
    $innerPad = $pad + $s * 0.0065
    $innerBox = $box - $s * 0.013
    $rimPath = New-RoundedRectPath $innerPad $innerPad $innerBox $innerBox ($rad - $s * 0.005)
    $g.DrawPath($rimPen, $rimPath)
    $rimPath.Dispose()
    $rimPen.Dispose()
    $rimGrad.Dispose()
    $tilePath.Dispose()

    # Chronometer Dial & Luminous Ring
    $cx = $s * 0.48
    $cy = $s * 0.52
    $ringR = if ($small) { $s * 0.305 } else { $s * 0.282 }
    $ringStroke = if ($small) { $s * 0.088 } else { $s * 0.072 }

    if (-not $small) {
        $dialR = $ringR * 0.84
        $dialBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(120, 6, 10, 20))
        $g.FillEllipse($dialBrush, ($cx - $dialR), ($cy - $dialR), ($dialR * 2.0), ($dialR * 2.0))
        $dialBrush.Dispose()

        $tickPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(90, 148, 163, 184), ($s * 0.013))
        $tickPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $tickPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        foreach ($deg in @(90.0, 180.0, 270.0)) {
            $radA = $deg * [Math]::PI / 180.0
            $r1 = $ringR * 0.66
            $r2 = $ringR * 0.75
            $g.DrawLine(
                $tickPen,
                [float]($cx + [Math]::Cos($radA) * $r1),
                [float]($cy + [Math]::Sin($radA) * $r1),
                [float]($cx + [Math]::Cos($radA) * $r2),
                [float]($cy + [Math]::Sin($radA) * $r2)
            )
        }
        $tickPen.Dispose()
    }

    $arcRect = New-Object System.Drawing.RectangleF(($cx - $ringR), ($cy - $ringR), ($ringR * 2.0), ($ringR * 2.0))
    $arcStart = 14.0
    $arcSweep = 266.0

    # Soft multi-pass optical neon bloom around active arc (no harsh single halo ring)
    foreach ($layer in @(@(1.95, 11), @(1.58, 22), @(1.26, 38))) {
        $gp = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb([int]$layer[1], 34, 211, 238), ($ringStroke * [float]$layer[0]))
        $gp.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $gp.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        $g.DrawArc($gp, $arcRect, $arcStart, $arcSweep)
        $gp.Dispose()
    }

    # Main active progress arc (Deep Teal -> Electric Cyan -> Luminous Aqua)
    $arcGradRect = New-Object System.Drawing.RectangleF(($cx - $ringR * 1.3), ($cy - $ringR * 1.3), ($ringR * 2.6), ($ringR * 2.6))
    $arcGrad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $arcGradRect,
        [System.Drawing.Color]::FromArgb(255, 8, 145, 178),
        [System.Drawing.Color]::FromArgb(255, 125, 246, 255),
        -40.0
    )
    $cb = New-Object System.Drawing.Drawing2D.ColorBlend(3)
    $cb.Colors = @(
        [System.Drawing.Color]::FromArgb(255, 12, 154, 192),
        [System.Drawing.Color]::FromArgb(255, 34, 211, 238),
        [System.Drawing.Color]::FromArgb(255, 145, 248, 255)
    )
    $cb.Positions = @(0.0, 0.55, 1.0)
    $arcGrad.InterpolationColors = $cb

    $arcPen = New-Object System.Drawing.Pen($arcGrad, $ringStroke)
    $arcPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $arcPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawArc($arcPen, $arcRect, $arcStart, $arcSweep)
    $arcPen.Dispose()
    $arcGrad.Dispose()

    # Chronometer Hands + Center Jewel
    $handStroke = if ($small) { $s * 0.068 } else { $s * 0.053 }

    if (-not $small) {
        $shPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(115, 2, 6, 16), $handStroke)
        $shPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $shPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        $off = $s * 0.012
        $g.DrawLine($shPen, $cx, ($cy + $off), $cx, ($cy - $ringR * 0.53 + $off))
        $g.DrawLine($shPen, $cx, ($cy + $off), ($cx + $ringR * 0.43), ($cy + $ringR * 0.27 + $off))
        $shPen.Dispose()
    }

    $minPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 240, 253, 255), $handStroke)
    $minPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $minPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($minPen, $cx, $cy, $cx, ($cy - $ringR * 0.53))
    $minPen.Dispose()

    $hrPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 56, 226, 248), ($handStroke * 0.94))
    $hrPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $hrPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($hrPen, $cx, $cy, ($cx + $ringR * 0.43), ($cy + $ringR * 0.27))
    $hrPen.Dispose()

    $pivotR = if ($small) { $s * 0.056 } else { $s * 0.048 }
    $pivotBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 240, 253, 255))
    $g.FillEllipse($pivotBrush, ($cx - $pivotR), ($cy - $pivotR), ($pivotR * 2.0), ($pivotR * 2.0))
    $pivotBrush.Dispose()

    if (-not $small) {
        $coreR = $pivotR * 0.44
        $coreBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 11, 18, 34))
        $g.FillEllipse($coreBrush, ($cx - $coreR), ($cy - $coreR), ($coreR * 2.0), ($coreR * 2.0))
        $coreBrush.Dispose()
    }

    # Radiant Top-Right "Awake Sun-Spark" Emblem cleanly centered in the open arc gap (-43 deg)
    $sx = $cx + $ringR * 0.80
    $sy = $cy - $ringR * 0.77
    $sparkOuter = if ($small) { $s * 0.155 } else { $s * 0.136 }
    $sparkWaist = $sparkOuter * 0.24

    Fill-SmoothRadialGlow $g $sx $sy ($sparkOuter * 1.75) 115 251 191 36

    $sparkPath = New-SparkPath $sx $sy $sparkOuter $sparkWaist
    $sparkRect = New-Object System.Drawing.RectangleF(($sx - $sparkOuter), ($sy - $sparkOuter), ($sparkOuter * 2.0), ($sparkOuter * 2.0))
    $sparkGrad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $sparkRect,
        [System.Drawing.Color]::FromArgb(255, 254, 250, 205),
        [System.Drawing.Color]::FromArgb(255, 234, 122, 8),
        60.0
    )
    $scb = New-Object System.Drawing.Drawing2D.ColorBlend(3)
    $scb.Colors = @(
        [System.Drawing.Color]::FromArgb(255, 254, 250, 205),
        [System.Drawing.Color]::FromArgb(255, 251, 191, 36),
        [System.Drawing.Color]::FromArgb(255, 234, 128, 12)
    )
    $scb.Positions = @(0.0, 0.48, 1.0)
    $sparkGrad.InterpolationColors = $scb
    $g.FillPath($sparkGrad, $sparkPath)
    $sparkGrad.Dispose()
    $sparkPath.Dispose()

    if (-not $small -and $targetSize -ge 48) {
        $mx = $sx + $sparkOuter * 0.78
        $my = $sy - $sparkOuter * 0.56
        $mOuter = $sparkOuter * 0.29
        $mPath = New-SparkPath $mx $my $mOuter ($mOuter * 0.28)
        $mBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(235, 254, 243, 155))
        $g.FillPath($mBrush, $mPath)
        $mBrush.Dispose()
        $mPath.Dispose()
    }

    $g.Dispose()

    $outBmp = New-Object System.Drawing.Bitmap($targetSize, $targetSize, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $og = [System.Drawing.Graphics]::FromImage($outBmp)
    $og.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
    $og.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $og.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $og.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $og.DrawImage($hi, 0, 0, $targetSize, $targetSize)
    $og.Dispose()
    $hi.Dispose()
    return $outBmp
}

$sourceImage = $null
if ($Source -ne '') {
    $sourceImage = [Drawing.Image]::FromFile($Source)
}

$icoPath = Join-Path $PSScriptRoot 'WakeTimer.ico'
$output = [IO.File]::Create($icoPath)
$writer = New-Object IO.BinaryWriter($output)
$sizes = @(16, 24, 32, 48, 64, 256)
$frames = @()

try {
    foreach ($size in $sizes) {
        $bitmap = if ($null -ne $sourceImage) {
            $bmp = New-Object Drawing.Bitmap($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $gr = [Drawing.Graphics]::FromImage($bmp)
            $gr.CompositingMode = [Drawing.Drawing2D.CompositingMode]::SourceCopy
            $gr.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $gr.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $gr.DrawImage($sourceImage, 0, 0, $size, $size)
            $gr.Dispose()
            $bmp
        } else {
            Render-VectorLogo $size
        }

        $stream = New-Object IO.MemoryStream
        try {
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            $frames += ,$stream.ToArray()
            if ($PreviewDir -ne '' -and ($size -in @(16, 48, 256))) {
                $bitmap.Save((Join-Path $PreviewDir "icon_v2_$size.png"), [Drawing.Imaging.ImageFormat]::Png)
            }
        } finally {
            $stream.Dispose()
            $bitmap.Dispose()
        }
    }

    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    for ($index = 0; $index -lt $sizes.Count; $index++) {
        $writer.Write([byte]($sizes[$index] % 256))
        $writer.Write([byte]($sizes[$index] % 256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$frames[$index].Length)
        $writer.Write([uint32]$offset)
        $offset += $frames[$index].Length
    }
    foreach ($frame in $frames) {
        $writer.Write([byte[]]$frame)
    }
} finally {
    $writer.Dispose()
    if ($null -ne $sourceImage) { $sourceImage.Dispose() }
}
