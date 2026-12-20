param(
  [string]$StageDir = "dist\QCut-Studio",
  [string]$IconFile = "public\logo.ico",
  [string]$LicenseFile = "LICENSE",
  [string]$Version = "",
  [string]$Output = "",
  [string]$WorkDir = ".tmp\msi-build"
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
  if (-not $versionLine) { throw "Khong doc duoc version tu Cargo.toml" }
  $Version = $versionLine.Matches[0].Groups[1].Value
}
$stageFull = Resolve-FullPath $StageDir
$iconFull = Resolve-FullPath $IconFile
$licenseFull = Resolve-FullPath $LicenseFile
if ([string]::IsNullOrWhiteSpace($Output)) {
  $Output = "dist\QCut-Studio-$Version-win-x64.msi"
}
$outputFull = Resolve-FullPath $Output
$workFull = Resolve-FullPath $WorkDir

if (-not (Test-Path -LiteralPath $stageFull -PathType Container)) {
  throw "Khong tim thay thu muc stage: $stageFull"
}
if (-not (Test-Path -LiteralPath (Join-Path $stageFull "qcut-studio.exe") -PathType Leaf)) {
  throw "Thieu qcut-studio.exe trong $stageFull"
}
if (-not (Test-Path -LiteralPath (Join-Path $stageFull "tools\whisper\whisper_worker.py") -PathType Leaf)) {
  throw "Thieu tools\whisper\whisper_worker.py trong $stageFull"
}
if (-not (Test-Path -LiteralPath $iconFull -PathType Leaf)) {
  throw "Khong tim thay icon: $iconFull"
}
if (-not (Test-Path -LiteralPath $licenseFull -PathType Leaf)) {
  throw "Khong tim thay file license: $licenseFull"
}

function Find-WixTool([string]$Name) {
  $candidates = New-Object System.Collections.ArrayList
  $cmd = Get-Command "$Name.exe" -ErrorAction SilentlyContinue
  if ($cmd -and $cmd.Source) { [void]$candidates.Add($cmd.Source) }

  $bases = New-Object System.Collections.ArrayList
  if (${env:ProgramFiles(x86)}) { [void]$bases.Add(${env:ProgramFiles(x86)}) }
  if ($env:ProgramFiles) { [void]$bases.Add($env:ProgramFiles) }
  if (Test-Path "C:\ProgramData\chocolatey\bin") { [void]$bases.Add("C:\ProgramData\chocolatey\bin") }

  foreach ($base in $bases) {
    $direct = Join-Path $base "$Name.exe"
    if (Test-Path -LiteralPath $direct -PathType Leaf) { [void]$candidates.Add($direct) }
    try {
      $wixDirs = Get-ChildItem -LiteralPath $base -Directory -Filter "WiX Toolset*" -ErrorAction SilentlyContinue
      foreach ($dir in $wixDirs) {
        foreach ($sub in @("bin", "bin\x86")) {
          $cand = Join-Path $dir.FullName (Join-Path $sub "$Name.exe")
          if (Test-Path -LiteralPath $cand -PathType Leaf) { [void]$candidates.Add($cand) }
        }
      }
    } catch {
      # Ignore unreadable Program Files locations.
    }
  }

  foreach ($cand in $candidates) {
    if (Test-Path -LiteralPath $cand -PathType Leaf) { return $cand }
  }
  throw "Khong tim thay $Name.exe cua WiX Toolset v3. Hay cai WiX Toolset v3 (vi du: choco install wixtoolset -y)."
}

$candle = Find-WixTool "candle"
$light = Find-WixTool "light"
Write-Host "WiX candle: $candle"
Write-Host "WiX light : $light"

if (Test-Path -LiteralPath $workFull) { Remove-Item -LiteralPath $workFull -Recurse -Force }
New-Item -ItemType Directory -Force -Path $workFull | Out-Null
$outputDir = Split-Path -Parent $outputFull
if ($outputDir) { New-Item -ItemType Directory -Force -Path $outputDir | Out-Null }
if (Test-Path -LiteralPath $outputFull) { Remove-Item -LiteralPath $outputFull -Force }

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$nl = "`r`n"

function Escape-Xml([string]$s) {
  if ($null -eq $s) { return "" }
  return $s.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;").Replace('"', "&quot;").Replace("'", "&apos;")
}

function Convert-LicenseToRtf([string]$src, [string]$dst) {
  $text = [System.IO.File]::ReadAllText($src, [System.Text.Encoding]::UTF8)
  $sb = New-Object System.Text.StringBuilder
  [void]$sb.Append('{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fnil\fcharset0 Segoe UI;}}\viewkind4\uc1\pard\f0\fs20 ')
  foreach ($ch in $text.ToCharArray()) {
    $code = [int]$ch
    if ($ch -eq "`r") { continue }
    elseif ($ch -eq "`n") { [void]$sb.Append("\par " + $nl) }
    elseif ($ch -eq '\') { [void]$sb.Append('\\') }
    elseif ($ch -eq '{') { [void]$sb.Append('\{') }
    elseif ($ch -eq '}') { [void]$sb.Append('\}') }
    elseif ($code -lt 128) { [void]$sb.Append($ch) }
    else {
      $signed = $code
      if ($signed -gt 32767) { $signed = $signed - 65536 }
      [void]$sb.Append("\u$signed?")
    }
  }
  [void]$sb.Append($nl + "}")
  [System.IO.File]::WriteAllText($dst, $sb.ToString(), $utf8NoBom)
}

$licenseRtf = Join-Path $workFull "license.rtf"
Convert-LicenseToRtf $licenseFull $licenseRtf

$sha1 = [System.Security.Cryptography.SHA1]::Create()
function Get-Sha1Hex([string]$text) {
  $bytes = [System.Text.Encoding]::UTF8.GetBytes($text)
  $hash = $script:sha1.ComputeHash($bytes)
  return (($hash | ForEach-Object { $_.ToString("x2") }) -join "")
}
function Get-ShortHash([string]$text) {
  return (Get-Sha1Hex ($text.ToLowerInvariant())).Substring(0, 10)
}
function Get-StableGuid([string]$text) {
  $hex = (Get-Sha1Hex ("qcut-studio:" + $text.ToLowerInvariant())).Substring(0, 32).ToUpperInvariant()
  return "{" + $hex.Substring(0, 8) + "-" + $hex.Substring(8, 4) + "-" + $hex.Substring(12, 4) + "-" + $hex.Substring(16, 4) + "-" + $hex.Substring(20, 12) + "}"
}

$script:dirNodes = @{}
$rootNode = @{
  Rel = ""
  Name = ""
  Id = "INSTALLDIR"
  Children = New-Object System.Collections.ArrayList
  Files = New-Object System.Collections.ArrayList
}
$script:dirNodes[""] = $rootNode

function Ensure-DirNode([string]$rel) {
  if ($script:dirNodes.ContainsKey($rel)) { return $script:dirNodes[$rel] }
  $parentRel = ""
  $name = $rel
  $idx = $rel.LastIndexOf("/")
  if ($idx -ge 0) {
    $parentRel = $rel.Substring(0, $idx)
    $name = $rel.Substring($idx + 1)
  }
  $parent = Ensure-DirNode $parentRel
  $node = @{
    Rel = $rel
    Name = $name
    Id = ("Dir_" + (Get-ShortHash $rel))
    Children = New-Object System.Collections.ArrayList
    Files = New-Object System.Collections.ArrayList
  }
  $script:dirNodes[$rel] = $node
  [void]$parent.Children.Add($node)
  return $node
}

function Get-RelPath([string]$fullPath) {
  $root = $stageFull.TrimEnd('\', '/')
  return $fullPath.Substring($root.Length).TrimStart('\', '/').Replace('\', '/')
}

# Windows Installer databases use an ANSI code page (1252 here); reject file
# or directory names outside ASCII so packaging fails with a clear message
# instead of a cryptic LGHT0311 error from light.exe.
$nonAscii = @(Get-ChildItem -LiteralPath $stageFull -Recurse -Force -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match '[^\x00-\x7F]' } |
  ForEach-Object { Get-RelPath $_.FullName })
if ($nonAscii.Count -gt 0) {
  $sample = ($nonAscii | Select-Object -First 5) -join ", "
  throw "Ten file/thu muc trong stage phai la ASCII de dong goi MSI (codepage 1252). Vi du khong hop le: $sample"
}

$dirs = Get-ChildItem -LiteralPath $stageFull -Recurse -Directory -Force | Sort-Object FullName
foreach ($d in $dirs) {
  $rel = Get-RelPath $d.FullName
  if ($rel) { [void](Ensure-DirNode $rel) }
}

$files = Get-ChildItem -LiteralPath $stageFull -Recurse -File -Force | Sort-Object FullName
foreach ($f in $files) {
  $rel = Get-RelPath $f.FullName
  if (-not $rel) { continue }
  $idx = $rel.LastIndexOf("/")
  $dirRel = ""
  if ($idx -ge 0) { $dirRel = $rel.Substring(0, $idx) }
  $node = Ensure-DirNode $dirRel
  $fileHash = Get-ShortHash $rel
  [void]$node.Files.Add(@{
    Rel = $rel
    Name = $f.Name
    Id = ("Fil_" + $fileHash)
  })
}

function Sort-Node($node) {
  $sorted = @($node.Children | Sort-Object { $_.Name.ToLowerInvariant() })
  $node.Children.Clear()
  foreach ($c in $sorted) { [void]$node.Children.Add($c) }
  foreach ($c in $node.Children) { Sort-Node $c }
}
Sort-Node $rootNode

function Get-ComponentId($node) {
  if ($node.Rel -eq "") { return "Cmp_Root" }
  return "Cmp_" + (Get-ShortHash $node.Rel)
}

function Emit-Component($node, [string]$indent) {
  $sb = New-Object System.Text.StringBuilder
  $dirHash = "root"
  if ($node.Rel -ne "") { $dirHash = Get-ShortHash $node.Rel }
  $compId = Get-ComponentId $node
  $guid = Get-StableGuid ("component:" + $node.Rel)
  [void]$sb.Append($indent + '<Component Id="' + $compId + '" Guid="' + $guid + '" Win64="yes">' + $nl)
  foreach ($file in $node.Files) {
    $src = '$(var.StageDir)\' + $file.Rel.Replace('/', '\')
    [void]$sb.Append($indent + '  <File Id="' + $file.Id + '" Name="' + (Escape-Xml $file.Name) + '" Source="' + (Escape-Xml $src) + '" />' + $nl)
  }
  if ($node.Files.Count -eq 0) {
    [void]$sb.Append($indent + '  <RegistryValue Root="HKCU" Key="Software\QCut Studio\Components" Name="Dir_' + $dirHash + '" Type="integer" Value="1" KeyPath="yes" />' + $nl)
  }
  [void]$sb.Append($indent + '  <RemoveFolder Id="Rmv_' + $dirHash + '" On="uninstall" />' + $nl)
  [void]$sb.Append($indent + '</Component>' + $nl)
  return $sb.ToString()
}

function Emit-Directories($node, [int]$depth, $sb) {
  $indent = " " * (6 + ($depth * 2))
  foreach ($child in $node.Children) {
    [void]$sb.Append($indent + '<Directory Id="' + $child.Id + '" Name="' + (Escape-Xml $child.Name) + '">' + $nl)
    Emit-Directories $child ($depth + 1) $sb
    [void]$sb.Append($indent + '</Directory>' + $nl)
  }
}

$sb = New-Object System.Text.StringBuilder
[void]$sb.Append('<?xml version="1.0" encoding="utf-8"?>' + $nl)
[void]$sb.Append('<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">' + $nl)
[void]$sb.Append('  <Fragment>' + $nl)
[void]$sb.Append('    <DirectoryRef Id="INSTALLDIR">' + $nl)
[void]$sb.Append((Emit-Component $rootNode '      '))
Emit-Directories $rootNode 0 $sb
[void]$sb.Append('    </DirectoryRef>' + $nl)
[void]$sb.Append('  </Fragment>' + $nl)

$nonRootNodes = @($script:dirNodes.Values | Where-Object { $_.Rel -ne "" } | Sort-Object { $_.Rel.ToLowerInvariant() })
foreach ($node in $nonRootNodes) {
  [void]$sb.Append('  <Fragment>' + $nl)
  [void]$sb.Append('    <DirectoryRef Id="' + $node.Id + '">' + $nl)
  [void]$sb.Append((Emit-Component $node '      '))
  [void]$sb.Append('    </DirectoryRef>' + $nl)
  [void]$sb.Append('  </Fragment>' + $nl)
}

[void]$sb.Append('  <Fragment>' + $nl)
[void]$sb.Append('    <ComponentGroup Id="AppFiles">' + $nl)
[void]$sb.Append('      <ComponentRef Id="Cmp_Root" />' + $nl)
foreach ($node in $nonRootNodes) {
  [void]$sb.Append('      <ComponentRef Id="' + (Get-ComponentId $node) + '" />' + $nl)
}
[void]$sb.Append('    </ComponentGroup>' + $nl)
[void]$sb.Append('  </Fragment>' + $nl)
[void]$sb.Append('</Wix>' + $nl)

$appFilesWxs = Join-Path $workFull "AppFiles.wxs"
[System.IO.File]::WriteAllText($appFilesWxs, $sb.ToString(), $utf8NoBom)
Write-Host "Generated $appFilesWxs ($($files.Count) files, $($nonRootNodes.Count + 1) components)"

$mainWxs = Join-Path $scriptRoot "windows.wxs"
$mainObj = Join-Path $workFull "windows.wixobj"
$genObj = Join-Path $workFull "AppFiles.wixobj"

$common = @("-nologo", "-arch", "x64", "-ext", "WixUIExtension")
& $candle @common "-dStageDir=$stageFull" "-dIconFile=$iconFull" "-dLicenseRtf=$licenseRtf" "-dVersion=$Version" "-out" $mainObj $mainWxs
if ($LASTEXITCODE -ne 0) { throw "candle windows.wxs that bai (ma $LASTEXITCODE)" }
& $candle @common "-dStageDir=$stageFull" "-out" $genObj $appFilesWxs
if ($LASTEXITCODE -ne 0) { throw "candle AppFiles.wxs that bai (ma $LASTEXITCODE)" }

# ICE38/ICE64/ICE91: per-user shortcut and HKCU registry keypath patterns.
# ICE61: intentional AllowSameVersionUpgrades reinstall/repair support.
& $light -nologo -ext WixUIExtension -cultures:en-us -sice:ICE38 -sice:ICE64 -sice:ICE91 -sice:ICE61 -out $outputFull $mainObj $genObj
if ($LASTEXITCODE -ne 0) { throw "light that bai (ma $LASTEXITCODE)" }
if (-not (Test-Path -LiteralPath $outputFull -PathType Leaf)) { throw "Khong tao duoc MSI: $outputFull" }

Get-Item -LiteralPath $outputFull | Select-Object Name, Length
