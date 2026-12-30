#requires -Version 5.1
<#
.SYNOPSIS
Downloads and prepares the speech-recognition and translation models.

.DESCRIPTION
Installs the Python packages needed for the one-time conversion into
scripts/.venv (Python 3.12), downloads the TinyASR models from the pinned
TinyASR commit (c2e03f2) with SHA-256 verification, decompresses them, and
converts Helsinki-NLP/opus-mt-en-ru into an INT8 CTranslate2 model.

Models are written to -OutDir, which defaults to
%APPDATA%\com.translationchip.desktop\models. The application reads that same
directory (or TRANSLATIONCHIP_MODELS_DIR when it is set).

.PARAMETER OutDir
Directory that receives the models. Defaults to
%APPDATA%\com.translationchip.desktop\models.

.PARAMETER Check
Only check whether the models are present and match the pinned SHA-256
hashes, and print a summary. Exits with code 1 when anything is missing or
does not match.

.PARAMETER Python
Base interpreter used to create scripts/.venv (default: python). When uv is
available, the default creates the virtual environment with Python 3.12 (and
falls back to a uv-managed 3.12 if needed), because ctranslate2 has no wheels
for newer interpreters such as Python 3.14.

.PARAMETER Force
Re-download the models and re-run the conversion even when they already exist.
#>
[CmdletBinding()]
param(
    [string]$OutDir = '',
    [switch]$Check,
    [string]$Python = 'python',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$repoRoot = Split-Path -Parent $PSScriptRoot
$scriptsDir = $PSScriptRoot
$venvDir = Join-Path $scriptsDir '.venv'
$venvPy = Join-Path $venvDir 'Scripts/python.exe'
$convertScript = Join-Path $scriptsDir 'convert_opus_mt.py'

if ([string]::IsNullOrWhiteSpace($OutDir)) {
    if ([string]::IsNullOrWhiteSpace($env:APPDATA)) {
        throw 'APPDATA is not set. Pass -OutDir explicitly.'
    }
    $OutDir = Join-Path $env:APPDATA 'com.translationchip.desktop\models'
}
elseif (-not [System.IO.Path]::IsPathRooted($OutDir)) {
    $OutDir = Join-Path $repoRoot $OutDir
}
$OutDir = [System.IO.Path]::GetFullPath($OutDir)

$asrName = 'en-ru-uk.tzf'
$vadName = 'silero_vad.onnx'
$ct2DirName = 'opus-mt-en-ru-ct2'
# Pinned to the TinyASR commit this project's `tinyasr/` dependency is built
# from, so the model files match the library that loads them.
$modelCommit = 'c2e03f2'
$modelBaseUrl = "https://raw.githubusercontent.com/dkaraush/tinyasr/$modelCommit/models/"
# SHA-256 of the decompressed model files, verified after download.
$asrSha256 = '78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69'
$vadSha256 = 'f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31'
$ct2Files = @('model.bin', 'config.json', 'source.spm', 'target.spm')

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Get-FileSha256 {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $null
    }
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Get-ModelState {
    param([string]$Directory)
    $asrPath = Join-Path $Directory $asrName
    $vadPath = Join-Path $Directory $vadName
    $ct2Path = Join-Path $Directory $ct2DirName
    $asrPresent = [bool](Test-Path -LiteralPath $asrPath -PathType Leaf)
    $vadPresent = [bool](Test-Path -LiteralPath $vadPath -PathType Leaf)
    $ct2Missing = @()
    foreach ($file in $ct2Files) {
        if (-not (Test-Path -LiteralPath (Join-Path $ct2Path $file) -PathType Leaf)) {
            $ct2Missing += $file
        }
    }
    return [pscustomobject]@{
        AsrPresent = $asrPresent
        Asr = $asrPresent -and ((Get-FileSha256 -Path $asrPath) -eq $asrSha256)
        VadPresent = $vadPresent
        Vad = $vadPresent -and ((Get-FileSha256 -Path $vadPath) -eq $vadSha256)
        Ct2 = [bool]($ct2Missing.Count -eq 0)
        Ct2Missing = $ct2Missing
    }
}

function Show-ModelState {
    param(
        [string]$Directory,
        [pscustomobject]$State
    )
    Write-Host "Models directory: $Directory"
    if ($State.Asr) {
        Write-Host "  [ok]      $asrName"
    }
    elseif ($State.AsrPresent) {
        Write-Host "  [mismatch] $asrName (SHA-256 does not match the pinned model)"
    }
    else {
        Write-Host "  [missing] $asrName"
    }
    if ($State.Vad) {
        Write-Host "  [ok]      $vadName"
    }
    elseif ($State.VadPresent) {
        Write-Host "  [mismatch] $vadName (SHA-256 does not match the pinned model)"
    }
    else {
        Write-Host "  [missing] $vadName"
    }
    if ($State.Ct2) {
        Write-Host "  [ok]      $ct2DirName"
    }
    elseif ($State.Ct2Missing.Count -eq $ct2Files.Count) {
        Write-Host "  [missing] $ct2DirName"
    }
    else {
        Write-Host "  [missing] $ct2DirName (missing: $($State.Ct2Missing -join ', '))"
    }
}

$state = Get-ModelState -Directory $OutDir
if ($Check) {
    Show-ModelState -Directory $OutDir -State $state
    if ($state.Asr -and $state.Vad -and $state.Ct2) {
        Write-Host 'All models are present.'
        exit 0
    }
    Write-Host 'Models are incomplete. Run scripts/prepare-models.ps1 to download them.'
    exit 1
}

function Get-UvPath {
    $command = Get-Command uv -ErrorAction SilentlyContinue
    if ($null -ne $command) {
        return $command.Source
    }
    return $null
}

function Ensure-Venv {
    if (Test-Path $venvPy) {
        $versionCode = 'import sys; print(f"{sys.version_info.major}.{sys.version_info.minor}")'
        $version = $versionCode | & $venvPy -
        if ($LASTEXITCODE -ne 0 -or ("$version".Trim() -ne '3.12')) {
            throw "scripts/.venv must use Python 3.12 (found '$("$version".Trim())'). Remove scripts/.venv and run this script again."
        }
        return
    }
    Write-Step 'Creating Python 3.12 virtual environment in scripts/.venv'
    $uv = Get-UvPath
    $defaultPython = @('python', 'python3', 'py') -contains $Python
    if ($null -ne $uv) {
        $spec = $Python
        if ($defaultPython) {
            $spec = '3.12'
        }
        & $uv venv --python $spec $venvDir
        if ($LASTEXITCODE -ne 0) {
            throw "uv venv failed with exit code $LASTEXITCODE"
        }
    }
    elseif ($defaultPython) {
        $pyLauncher = Get-Command py -ErrorAction SilentlyContinue
        if ($null -ne $pyLauncher) {
            & $pyLauncher.Source -3.12 -m venv $venvDir
        }
        else {
            & $Python -m venv $venvDir
        }
        if ($LASTEXITCODE -ne 0) {
            throw "Creating scripts/.venv failed with exit code $LASTEXITCODE"
        }
    }
    else {
        & $Python -m venv $venvDir
        if ($LASTEXITCODE -ne 0) {
            throw "Creating scripts/.venv with $Python failed with exit code $LASTEXITCODE"
        }
    }
    if (-not (Test-Path $venvPy)) {
        throw "Failed to create the virtual environment at $venvDir"
    }
}

function Install-ConverterPackages {
    # Pinned to the versions validated with the converter compatibility shim
    # and with the CTranslate2 4.9.5 native runtime prepared by prepare-native.
    $packages = @(
        'ctranslate2==4.9.5',
        'transformers==5.27.1',
        'sentencepiece==0.2.3',
        'torch==2.16.0'
    )
    $uv = Get-UvPath
    if ($null -ne $uv) {
        Write-Step "Installing conversion packages into scripts/.venv (uv)"
        & $uv pip install --python $venvPy @packages
    }
    else {
        Write-Step 'Installing conversion packages into scripts/.venv (pip)'
        & $venvPy -m pip install --disable-pip-version-check @packages
    }
    if ($LASTEXITCODE -ne 0) {
        throw "Installing conversion packages failed with exit code $LASTEXITCODE"
    }
}

function Get-TinyAsrModel {
    param(
        [string]$Name,
        [string]$TargetPath,
        [string]$ExpectedSha256
    )
    $parent = Split-Path -Parent $TargetPath
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    $url = $modelBaseUrl + $Name + '.gz'
    Write-Step "Downloading $Name"
    $code = @'
import gzip
import hashlib
import os
import shutil
import sys
import urllib.request

url, target, expected_sha256 = sys.argv[1], sys.argv[2], sys.argv[3].lower()
gz_part = target + ".gz.part"
part = target + ".part"
request = urllib.request.Request(url, headers={"User-Agent": "TranslationChip-prepare-models"})
try:
    with urllib.request.urlopen(request, timeout=180) as response, open(gz_part, "wb") as handle:
        shutil.copyfileobj(response, handle, 1024 * 1024)
    digest = hashlib.sha256()
    with gzip.open(gz_part, "rb") as source, open(part, "wb") as destination:
        while True:
            block = source.read(1024 * 1024)
            if not block:
                break
            digest.update(block)
            destination.write(block)
    actual_sha256 = digest.hexdigest()
    if actual_sha256 != expected_sha256:
        raise SystemExit(
            f"checksum mismatch for {target}: expected {expected_sha256}, got {actual_sha256}"
        )
    os.replace(part, target)
finally:
    for leftover in (gz_part, part):
        if os.path.exists(leftover):
            os.remove(leftover)
print("downloaded", target, os.path.getsize(target), "bytes")
'@
    $code | & $venvPy - $url $TargetPath $ExpectedSha256
    if ($LASTEXITCODE -ne 0) {
        throw "Downloading $Name failed"
    }
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$asrPath = Join-Path $OutDir $asrName
$vadPath = Join-Path $OutDir $vadName
$ct2Path = Join-Path $OutDir $ct2DirName

Ensure-Venv
Install-ConverterPackages

# huggingface_hub defaults to symlinked snapshots and the Xet transfer backend.
# Plain copies over HTTP are more reliable on Windows (symlinks need Developer
# Mode or administrator rights) and in restricted environments.
if (-not $env:HF_HUB_DISABLE_SYMLINKS) {
    $env:HF_HUB_DISABLE_SYMLINKS = '1'
}
if (-not $env:HF_HUB_DISABLE_XET) {
    $env:HF_HUB_DISABLE_XET = '1'
}

if ($Force -or -not $state.Asr) {
    Get-TinyAsrModel -Name $asrName -TargetPath $asrPath -ExpectedSha256 $asrSha256
}
else {
    Write-Host "Already present: $asrPath"
}

if ($Force -or -not $state.Vad) {
    Get-TinyAsrModel -Name $vadName -TargetPath $vadPath -ExpectedSha256 $vadSha256
}
else {
    Write-Host "Already present: $vadPath"
}

$converted = $true
foreach ($file in $ct2Files) {
    if (-not (Test-Path (Join-Path $ct2Path $file) -PathType Leaf)) {
        $converted = $false
    }
}
if ($Force -or -not $converted) {
    Write-Step 'Converting Helsinki-NLP/opus-mt-en-ru to CTranslate2 INT8'
    & $venvPy $convertScript $ct2Path
    if ($LASTEXITCODE -ne 0) {
        throw "Model conversion failed with exit code $LASTEXITCODE"
    }
}
else {
    Write-Host "Already present: $ct2Path"
}

$state = Get-ModelState -Directory $OutDir
Write-Host ''
Show-ModelState -Directory $OutDir -State $state
if (-not ($state.Asr -and $state.Vad -and $state.Ct2)) {
    throw 'Model preparation finished but some models are still missing.'
}
Write-Host 'All models are present.'
