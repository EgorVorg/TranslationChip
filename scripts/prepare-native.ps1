#requires -Version 5.1
<#
.SYNOPSIS
Prepares the native prerequisites for the CTranslate2/SentencePiece shim.

.DESCRIPTION
Downloads and prepares everything that src-tauri/native (and build.rs) needs:

  * the official CTranslate2 4.9.5 cp312 win_amd64 runtime DLLs,
  * the CTranslate2 4.9.5 headers,
  * an import library generated from ctranslate2.dll's exports, and
  * a static SentencePiece 0.1.99 library built from source with MSVC.

Everything is installed below .native/ (git-ignored). Run this once before the
first `cargo build` / `cargo test` in src-tauri, or whenever the native
dependencies need to be recreated.

CTranslate2 is not built from source and vcpkg is not required: its DLL is
taken from the official Python wheel and the import library is generated from
the DLL exports with dumpbin + lib from the Visual Studio 2022 Build Tools.

.PARAMETER NativeDir
Destination directory for the prepared dependencies. Defaults to <repo>/.native.

.PARAMETER Force
Re-download the sources and rebuild SentencePiece and the import library even
if the outputs already exist.

.NOTES
Requirements: Windows x64, Visual Studio 2022 Build Tools (C++ workload),
network access, and uv (or a Python 3.12 with pip) to create scripts/.venv.
#>
[CmdletBinding()]
param(
    [string]$NativeDir = '',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($NativeDir)) {
    $NativeDir = Join-Path $repoRoot '.native'
}
elseif (-not [System.IO.Path]::IsPathRooted($NativeDir)) {
    $NativeDir = Join-Path $repoRoot $NativeDir
}
$NativeDir = [System.IO.Path]::GetFullPath($NativeDir)

$venvDir = Join-Path $repoRoot 'scripts/.venv'
$venvPy = Join-Path $venvDir 'Scripts/python.exe'
$cmake = Join-Path $venvDir 'Scripts/cmake.exe'
$includeDir = Join-Path $NativeDir 'include'
$sentencepieceIncludeDir = Join-Path $includeDir 'sentencepiece'
$libDir = Join-Path $NativeDir 'lib'
$binDir = Join-Path $NativeDir 'bin'
$srcDir = Join-Path $NativeDir 'src'
$cacheDir = Join-Path $NativeDir 'cache'

$ct2Version = '4.9.5'
$sentencepieceVersion = '0.1.99'
$cmakeVersion = '3.31.10'

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Invoke-Native {
    param(
        [string]$Description,
        [scriptblock]$Block
    )
    & $Block
    if ($LASTEXITCODE -ne 0) {
        throw "$Description failed with exit code $LASTEXITCODE"
    }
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
        return
    }
    Write-Step "Creating Python 3.12 virtual environment in scripts/.venv"
    $uv = Get-UvPath
    if ($null -ne $uv) {
        Invoke-Native -Description 'uv venv' -Block { & $uv venv --python 3.12 $venvDir }
    }
    else {
        $py = Get-Command py -ErrorAction SilentlyContinue
        if ($null -ne $py) {
            Invoke-Native -Description 'py -3.12 -m venv' -Block { & $py.Source -3.12 -m venv $venvDir }
        }
        else {
            $python = Get-Command python -ErrorAction SilentlyContinue
            if ($null -eq $python) {
                throw 'Python 3.12 or uv is required to create scripts/.venv.'
            }
            Invoke-Native -Description 'python -m venv' -Block { & $python.Source -m venv $venvDir }
        }
    }
    if (-not (Test-Path $venvPy)) {
        throw "Failed to create the virtual environment at $venvDir"
    }
}

function Install-PythonPackages {
    param([string[]]$Packages)
    $uv = Get-UvPath
    if ($null -ne $uv) {
        Invoke-Native -Description "uv pip install $($Packages -join ' ')" -Block {
            & $uv pip install --python $venvPy @Packages
        }
    }
    else {
        Invoke-Native -Description "pip install $($Packages -join ' ')" -Block {
            & $venvPy -m pip install --disable-pip-version-check @Packages
        }
    }
}

function Get-WithPython {
    param(
        [string]$Url,
        [string]$Destination
    )
    $parent = Split-Path -Parent $Destination
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    $code = @'
import os
import sys
import urllib.request

url, destination = sys.argv[1], sys.argv[2]
part = destination + ".part"
request = urllib.request.Request(url, headers={"User-Agent": "TranslationChip-prepare-native"})
with urllib.request.urlopen(request, timeout=180) as response, open(part, "wb") as handle:
    while True:
        chunk = response.read(1024 * 1024)
        if not chunk:
            break
        handle.write(chunk)
os.replace(part, destination)
print("downloaded", destination, os.path.getsize(destination), "bytes")
'@
    $code | & $venvPy - $Url $Destination
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to download $Url"
    }
}

function Expand-TarGz {
    param(
        [string]$Archive,
        [string]$Destination
    )
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    $code = @'
import sys
import tarfile

archive, destination = sys.argv[1], sys.argv[2]
with tarfile.open(archive, "r:gz") as handle:
    handle.extractall(destination, filter="data")
print("extracted", archive, "to", destination)
'@
    $code | & $venvPy - $Archive $Destination
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to extract $Archive"
    }
}

function Find-VisualStudio {
    $installer = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (Test-Path $installer) {
        $found = @(& $installer -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
        if ($LASTEXITCODE -eq 0 -and $found.Count -gt 0 -and -not [string]::IsNullOrWhiteSpace($found[0])) {
            return $found[0].Trim()
        }
    }
    $candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/2022/BuildTools'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/2022/Professional'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/2022/Enterprise'),
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio/2022/Community')
    )
    foreach ($candidate in $candidates) {
        if (Test-Path (Join-Path $candidate 'VC/Auxiliary/Build/vcvars64.bat')) {
            return $candidate
        }
    }
    throw 'Visual Studio 2022 with the C++ toolset was not found. Install the "Desktop development with C++" workload.'
}

function Invoke-BatchScript {
    param(
        [string]$Path,
        [string]$Description
    )
    & cmd.exe /d /c "`"$Path`""
    if ($LASTEXITCODE -ne 0) {
        throw "$Description failed with exit code $LASTEXITCODE"
    }
}

New-Item -ItemType Directory -Force -Path $includeDir, $sentencepieceIncludeDir, $libDir, $binDir, $srcDir, $cacheDir | Out-Null

# 1. Python 3.12 virtual environment, CMake 3.31.10 and CTranslate2 4.9.5.
Ensure-Venv

$cmakeOk = $false
if (-not $Force -and (Test-Path $cmake)) {
    $firstLine = (& $cmake --version | Select-Object -First 1)
    if ("$firstLine" -match [regex]::Escape($cmakeVersion)) {
        $cmakeOk = $true
    }
}
if (-not $cmakeOk) {
    Write-Step "Installing CMake $cmakeVersion into scripts/.venv"
    Install-PythonPackages -Packages @("cmake==$cmakeVersion")
}
if (-not (Test-Path $cmake)) {
    throw "cmake.exe was not found at $cmake after installation."
}

$ct2Ok = $false
if (-not $Force) {
    $installedVersion = & $venvPy -c 'import ctranslate2; print(ctranslate2.__version__)' 2>$null
    if ($LASTEXITCODE -eq 0 -and $installedVersion -and ("$installedVersion".Trim() -eq $ct2Version)) {
        $ct2Ok = $true
    }
}
if (-not $ct2Ok) {
    Write-Step "Installing CTranslate2 $ct2Version Python package into scripts/.venv"
    Install-PythonPackages -Packages @("ctranslate2==$ct2Version")
}

$ct2PackageDir = (& $venvPy -c 'import os, ctranslate2; print(os.path.dirname(ctranslate2.__file__))').Trim()
$ct2DllSource = Join-Path $ct2PackageDir 'ctranslate2.dll'
$iompDllSource = Join-Path $ct2PackageDir 'libiomp5md.dll'
if (-not (Test-Path $ct2DllSource)) {
    throw "ctranslate2.dll was not found in $ct2PackageDir"
}
if (-not (Test-Path $iompDllSource)) {
    throw "libiomp5md.dll was not found in $ct2PackageDir"
}
Copy-Item -Path $ct2DllSource -Destination $binDir -Force
Copy-Item -Path $iompDllSource -Destination $binDir -Force
$ct2Dll = Join-Path $binDir 'ctranslate2.dll'

# 2. CTranslate2 headers.
$headerFiles = @(
    (Join-Path $includeDir 'ctranslate2/translator.h'),
    (Join-Path $includeDir 'half_float/half.hpp'),
    (Join-Path $includeDir 'nlohmann/json.hpp')
)
$headersOk = $true
foreach ($file in $headerFiles) {
    if (-not (Test-Path $file)) {
        $headersOk = $false
    }
}
if ($Force -or -not $headersOk) {
    Write-Step "Fetching CTranslate2 $ct2Version headers"
    $archive = Join-Path $cacheDir "ctranslate2-v$ct2Version.tar.gz"
    if ($Force -or -not (Test-Path $archive)) {
        Get-WithPython -Url "https://github.com/OpenNMT/CTranslate2/archive/refs/tags/v$ct2Version.tar.gz" -Destination $archive
    }
    $extractDir = Join-Path $srcDir 'ctranslate2'
    Expand-TarGz -Archive $archive -Destination $extractDir
    $sourceInclude = Join-Path $extractDir "CTranslate2-$ct2Version/include"
    if (-not (Test-Path $sourceInclude)) {
        throw "CTranslate2 include directory was not found at $sourceInclude"
    }
    Copy-Item -Path (Join-Path $sourceInclude '*') -Destination $includeDir -Recurse -Force
    foreach ($file in $headerFiles) {
        if (-not (Test-Path $file)) {
            throw "Expected CTranslate2 header is missing after extraction: $file"
        }
    }
}

# 3. Import library generated from ctranslate2.dll exports.
$ct2ImportLib = Join-Path $libDir 'ctranslate2.lib'
if ($Force -or -not (Test-Path $ct2ImportLib)) {
    Write-Step "Generating ctranslate2.lib from ctranslate2.dll exports"
    $vsPath = Find-VisualStudio
    $vcvars = Join-Path $vsPath 'VC/Auxiliary/Build/vcvars64.bat'
    if (-not (Test-Path $vcvars)) {
        throw "vcvars64.bat was not found at $vcvars"
    }
    $exportsTxt = Join-Path $cacheDir 'ct2_exports.txt'
    $defFile = Join-Path $cacheDir 'ctranslate2.def'

    $dumpBat = Join-Path $cacheDir 'dumpbin_exports.bat'
    @"
@echo off
call "$vcvars" >nul
if errorlevel 1 exit /b 1
dumpbin /nologo /exports "$ct2Dll" > "$exportsTxt"
if errorlevel 1 exit /b 1
exit /b 0
"@ | Set-Content -Path $dumpBat -Encoding Ascii
    Invoke-BatchScript -Path $dumpBat -Description 'dumpbin /exports'

    $convertCode = @'
import sys

exports_path, def_path = sys.argv[1], sys.argv[2]
symbols = []
started = False
with open(exports_path, "r", encoding="utf-8", errors="replace") as handle:
    for line in handle:
        if "ordinal" in line and "hint" in line and "name" in line:
            started = True
            continue
        if not started:
            continue
        parts = line.split()
        if len(parts) >= 4 and parts[0].isdigit():
            symbols.append(parts[3])
if not symbols:
    raise SystemExit("no exports found in " + exports_path)
with open(def_path, "w", encoding="ascii", newline="\n") as handle:
    handle.write("LIBRARY ctranslate2\nEXPORTS\n")
    handle.write("\n".join(symbols) + "\n")
print("wrote", len(symbols), "exports to", def_path)
'@
    $convertCode | & $venvPy - $exportsTxt $defFile
    if ($LASTEXITCODE -ne 0) {
        throw 'Failed to convert dumpbin exports into a .def file.'
    }

    $libBat = Join-Path $cacheDir 'make_import_lib.bat'
    @"
@echo off
call "$vcvars" >nul
if errorlevel 1 exit /b 1
lib /nologo /def:"$defFile" /machine:x64 /out:"$ct2ImportLib"
if errorlevel 1 exit /b 1
exit /b 0
"@ | Set-Content -Path $libBat -Encoding Ascii
    Invoke-BatchScript -Path $libBat -Description 'lib /def (import library)'

    if (-not (Test-Path $ct2ImportLib)) {
        throw "ctranslate2.lib was not generated at $ct2ImportLib"
    }
}

# 4. Static SentencePiece built from source.
$sentencepieceLib = Join-Path $libDir 'sentencepiece.lib'
$spHeader = Join-Path $sentencepieceIncludeDir 'sentencepiece_processor.h'
if ($Force -or -not (Test-Path $sentencepieceLib) -or -not (Test-Path $spHeader)) {
    Write-Step "Fetching SentencePiece $sentencepieceVersion source"
    $spArchive = Join-Path $cacheDir "sentencepiece-v$sentencepieceVersion.tar.gz"
    if ($Force -or -not (Test-Path $spArchive)) {
        Get-WithPython -Url "https://github.com/google/sentencepiece/archive/refs/tags/v$sentencepieceVersion.tar.gz" -Destination $spArchive
    }
    $spExtractDir = Join-Path $srcDir 'sentencepiece'
    Expand-TarGz -Archive $spArchive -Destination $spExtractDir
    $spSource = Join-Path $spExtractDir "sentencepiece-$sentencepieceVersion"
    if (-not (Test-Path (Join-Path $spSource 'CMakeLists.txt'))) {
        throw "SentencePiece source was not found at $spSource"
    }
    $spBuild = Join-Path $srcDir 'sentencepiece-build'

    Write-Step "Configuring SentencePiece $sentencepieceVersion"
    Invoke-Native -Description 'CMake configure for SentencePiece' -Block {
        & $cmake -S $spSource -B $spBuild -G 'Visual Studio 17 2022' -A x64 -DSPM_ENABLE_SHARED=OFF -DSPM_BUILD_TEST=OFF
    }

    Write-Step "Building sentencepiece-static (Release)"
    Invoke-Native -Description 'CMake build for SentencePiece' -Block {
        & $cmake --build $spBuild --config Release --target sentencepiece-static
    }

    $builtLib = Join-Path $spBuild 'src/Release/sentencepiece.lib'
    if (-not (Test-Path $builtLib)) {
        throw "SentencePiece library was not built at $builtLib"
    }
    Copy-Item -Path $builtLib -Destination $sentencepieceLib -Force
    Copy-Item -Path (Join-Path $spSource 'src/*.h') -Destination $sentencepieceIncludeDir -Force
    if (-not (Test-Path $spHeader)) {
        throw "SentencePiece headers were not copied to $sentencepieceIncludeDir"
    }
}

# 5. Summary / validation.
$requiredFiles = @(
    (Join-Path $includeDir 'ctranslate2/translator.h'),
    (Join-Path $sentencepieceIncludeDir 'sentencepiece_processor.h'),
    $ct2ImportLib,
    $sentencepieceLib,
    (Join-Path $binDir 'ctranslate2.dll'),
    (Join-Path $binDir 'libiomp5md.dll')
)
foreach ($file in $requiredFiles) {
    if (-not (Test-Path $file)) {
        throw "Native prerequisite is missing: $file"
    }
}

Write-Host ''
Write-Host "Native prerequisites are ready in $NativeDir"
Write-Host "  CTranslate2 $ct2Version headers : $includeDir\ctranslate2"
Write-Host "  SentencePiece $sentencepieceVersion headers : $sentencepieceIncludeDir"
Write-Host "  CTranslate2 import library : $ct2ImportLib"
Write-Host "  SentencePiece static library : $sentencepieceLib"
Write-Host "  Runtime DLLs : $binDir\ctranslate2.dll, $binDir\libiomp5md.dll"
