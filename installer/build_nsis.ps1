param(
  [string]$StageDir = "dist\QCut-Studio",
  [string]$IconFile = "public\logo.ico",
  [string]$LicenseFile = "LICENSE",
  [string]$Version = "",
  [string]$Output = "",
  [string]$WorkDir = ".tmp\nsis-build"
)

$ErrorActionPreference = "Stop"

function Resolve-FullPath([string]$PathValue) {
  if ([System.IO.Path]::IsPathRooted($PathValue)) {
    return [System.IO.Path]::GetFullPath($PathValue)
  }
  return [System.IO.Path]::GetFullPath((Join-Path (Get-Location).Path $PathValue))
}

$scriptRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $scriptRoot
if ([string]::IsNullOrWhiteSpace($Version)) {
  $versionLine = Select-String -Path (Join-Path $repoRoot "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
  if (-not $versionLine) { throw "Không đọc được version từ Cargo.toml" }
  $Version = $versionLine.Matches[0].Groups[1].Value
}
$segments = @($Version -split '\.' | ForEach-Object { if ($_ -match '^\d+$') { $_ } else { '0' } })
while ($segments.Count -lt 4) { $segments += '0' }
$version4 = ($segments[0..3] -join '.')

$stageFull = Resolve-FullPath $StageDir
$iconFull = Resolve-FullPath $IconFile
$licenseFull = Resolve-FullPath $LicenseFile
if ([string]::IsNullOrWhiteSpace($Output)) {
  $Output = "dist\QCut-Studio-$Version-win-x64-setup.exe"
}
$outputFull = Resolve-FullPath $Output

if (-not (Test-Path -LiteralPath $stageFull -PathType Container)) {
  throw "Không tìm thấy thư mục stage: $stageFull"
}
if (-not (Test-Path -LiteralPath (Join-Path $stageFull "qcut-studio.exe") -PathType Leaf)) {
  throw "Thiếu qcut-studio.exe trong $stageFull"
}
if (-not (Test-Path -LiteralPath (Join-Path $stageFull "tools\whisper\whisper_worker.py") -PathType Leaf)) {
  throw "Thiếu tools\whisper\whisper_worker.py trong $stageFull"
}
if (-not (Test-Path -LiteralPath $iconFull -PathType Leaf)) {
  throw "Không tìm thấy icon: $iconFull"
}
if (-not (Test-Path -LiteralPath $licenseFull -PathType Leaf)) {
  throw "Không tìm thấy file license: $licenseFull"
}

function Find-Makensis {
  $cmd = Get-Command "makensis.exe" -ErrorAction SilentlyContinue
  if ($cmd -and $cmd.Source -and (Test-Path -LiteralPath $cmd.Source -PathType Leaf)) {
    return $cmd.Source
  }
  $candidates = New-Object System.Collections.ArrayList
  foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
    if ($base) {
      [void]$candidates.Add((Join-Path $base "NSIS\makensis.exe"))
      [void]$candidates.Add((Join-Path $base "NSIS\Bin\makensis.exe"))
    }
  }
  if (Test-Path "C:\ProgramData\chocolatey\bin") {
    [void]$candidates.Add("C:\ProgramData\chocolatey\bin\makensis.exe")
  }
  foreach ($cand in $candidates) {
    if ($cand -and (Test-Path -LiteralPath $cand -PathType Leaf)) { return $cand }
  }
  throw "Không tìm thấy makensis.exe của NSIS. Hãy cài NSIS (ví dụ: choco install nsis -y)."
}

$makensis = Find-Makensis
Write-Host "NSIS makensis: $makensis"

if (Test-Path -LiteralPath $WorkDir) { Remove-Item -LiteralPath $WorkDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
$outputDir = Split-Path -Parent $outputFull
if ($outputDir) { New-Item -ItemType Directory -Force -Path $outputDir | Out-Null }
if (Test-Path -LiteralPath $outputFull) { Remove-Item -LiteralPath $outputFull -Force }

$scriptFile = Join-Path $scriptRoot "installer.nsi"
if (-not (Test-Path -LiteralPath $scriptFile -PathType Leaf)) {
  throw "Không tìm thấy kịch bản NSIS: $scriptFile"
}

$stageWin = $stageFull.Replace('/', '\')
$iconWin = $iconFull.Replace('/', '\')
$licenseWin = $licenseFull.Replace('/', '\')
$outWin = $outputFull.Replace('/', '\')

& $makensis `
  "/INPUTCHARSET" "UTF8" `
  "/DVERSION=$Version" `
  "/DVERSION4=$version4" `
  "/DSTAGE_DIR=$stageWin" `
  "/DICON_FILE=$iconWin" `
  "/DLICENSE_FILE=$licenseWin" `
  "/DOUT_FILE=$outWin" `
  $scriptFile
if ($LASTEXITCODE -ne 0) {
  throw "makensis thất bại (mã $LASTEXITCODE)"
}
if (-not (Test-Path -LiteralPath $outputFull -PathType Leaf)) {
  throw "Không tạo được bộ cài NSIS: $outputFull"
}

Get-Item -LiteralPath $outputFull | Select-Object Name, Length
