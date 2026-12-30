# Generates fixtures/hello.wav: an English SAPI voice saying
# "Hello, how are you today?" as 16 kHz mono 16-bit PCM.
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts/make-fixture.ps1
#        (from any directory; output is always <repo>/fixtures/hello.wav)

[CmdletBinding()]
param(
    [string]$Text = "Hello, how are you today?",
    [string]$Out
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Out) {
    $Out = Join-Path $root "fixtures\hello.wav"
}
$outDir = Split-Path -Parent $Out
if (-not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    $voice = $synth.GetInstalledVoices() |
        Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like "en-*" } |
        Select-Object -First 1
    if (-not $voice) {
        throw "No English SAPI voice is installed (expected Microsoft David or Zira)."
    }
    $synth.SelectVoice($voice.VoiceInfo.Name)
    $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(
        16000,
        [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
        [System.Speech.AudioFormat.AudioChannel]::Mono
    )
    $synth.SetOutputToWaveFile($Out, $format)
    $synth.Speak($Text)
    Write-Host "wrote $Out ($($voice.VoiceInfo.Name), 16 kHz mono 16-bit PCM)"
}
finally {
    $synth.Dispose()
}
