param(
    [ValidateSet('dev', 'release')]
    [string]$BuildProfile = 'release'
)

$ErrorActionPreference = 'Stop'

Push-Location $PSScriptRoot
try {
    $commitCountText = git rev-list --count HEAD
    if ($LASTEXITCODE -ne 0 -or $commitCountText -notmatch '^\d+$') {
        throw 'Unable to count commits. Build from a complete Git checkout.'
    }

    $manifestPath = Join-Path $PSScriptRoot 'Cargo.toml'
    $manifest = [System.IO.File]::ReadAllText($manifestPath)
    $versionMatch = [regex]::Match($manifest, '(?m)^version = "(?<version>[^"]+)"\r?$')
    if (-not $versionMatch.Success -or $versionMatch.Groups['version'].Value -notmatch '^\d+\.\d+\.\d+(?:\+(\d+))?$') {
        throw 'Cargo.toml must contain a three-part version with an optional numeric +build suffix.'
    }

    $buildNumber = 0
    if ($versionMatch.Groups['version'].Value -match '\+(\d+)$') {
        $buildNumber = [long]$Matches[1]
    }
    $buildNumber++

    # Starting at 0.2.1, each commit advances the decimal version counter.
    $versionCounter = 21 + [long]$commitCountText
    $major = [long][math]::Floor($versionCounter / 100)
    $minor = [long][math]::Floor(($versionCounter % 100) / 10)
    $patch = $versionCounter % 10
    $version = '{0}.{1}.{2}+{3}' -f $major, $minor, $patch, $buildNumber

    $updatedManifest = $manifest.Substring(0, $versionMatch.Index) +
        ('version = "{0}"' -f $version) +
        $manifest.Substring($versionMatch.Index + $versionMatch.Length)
    [System.IO.File]::WriteAllText(
        $manifestPath,
        $updatedManifest,
        [System.Text.UTF8Encoding]::new($false)
    )

    if ($BuildProfile -eq 'release') {
        cargo build --release
        $outputPath = Join-Path $PSScriptRoot 'target\release\gui_sdr_gps_sim.exe'
    }
    else {
        cargo build
        $outputPath = Join-Path $PSScriptRoot 'target\debug\gui_sdr_gps_sim.exe'
    }
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
    Write-Host "Built $BuildProfile version ${version}: $outputPath"
}
finally {
    Pop-Location
}
