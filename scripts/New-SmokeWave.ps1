param(
    [string]$Path = (Join-Path $env:TEMP "ListenFreeNext-Smoke.wav"),
    [ValidateRange(0.25,60)][double]$Seconds = 2.5,
    [ValidateRange(120,1200)][int]$Hz = 440
)
$ErrorActionPreference = "Stop"
$rate = 48000
$frames = [int]($rate * $Seconds)
$bytes = [int]($frames * 4)
# CreateNew avoids overwriting the user's files.
$file = [IO.File]::Open($Path, [IO.FileMode]::CreateNew)
try {
    $writer = [IO.BinaryWriter]::new($file)
    $ascii = [Text.Encoding]::ASCII
    $writer.Write($ascii.GetBytes("RIFF")); $writer.Write([int](36 + $bytes))
    $writer.Write($ascii.GetBytes("WAVEfmt ")); $writer.Write([int]16)
    $writer.Write([int16]1); $writer.Write([int16]2)
    $writer.Write([int]$rate); $writer.Write([int]($rate * 4))
    $writer.Write([int16]4); $writer.Write([int16]16)
    $writer.Write($ascii.GetBytes("data")); $writer.Write([int]$bytes)
    for ($i = 0; $i -lt $frames; $i++) {
        $fade = [Math]::Min(1, [Math]::Min($i, $frames-1-$i)/480)
        $sample = [int16]([Math]::Round(2300 * $fade * [Math]::Sin(2 * [Math]::PI * $Hz * $i / $rate)))
        $writer.Write($sample)
        $writer.Write($sample)
    }
    $writer.Flush()
} finally {
    $file.Dispose()
}
(Get-Item -LiteralPath $Path).FullName
