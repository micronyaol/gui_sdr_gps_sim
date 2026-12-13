param(
    [ValidateSet('dev', 'release')]
    [string]$BuildProfile = 'release',
    [string]$Target
)

$ErrorActionPreference = 'Stop'

if ($Target -and $Target -notmatch '^[A-Za-z0-9_-]+$') {
    throw "Invalid Rust target: $Target"
}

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

    $targetArgs = @()
    if ($Target) {
        $targetArgs = @('--target', $Target)
        $outputDir = Join-Path $PSScriptRoot "target\$Target"
    }
    else {
        $outputDir = Join-Path $PSScriptRoot 'target'
    }

    if ($BuildProfile -eq 'release') {
        cargo build --release @targetArgs
        $outputPath = Join-Path $outputDir 'release\gui_sdr_gps_sim.exe'
    }
    else {
        cargo build @targetArgs
        $outputPath = Join-Path $outputDir 'debug\gui_sdr_gps_sim.exe'
    }
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }

    # Keep the full offline map cached in ./map, but ship only its global
    # overview (zoom 0-4) next to the executable.
    $mapSource = Join-Path $PSScriptRoot 'map'
    if (-not (Test-Path (Join-Path $mapSource 'complete.stamp'))) {
        Write-Host 'Downloading the offline base map (first build only)...'
        $download = Start-Process -FilePath $outputPath -ArgumentList '--download-map' `
            -WorkingDirectory $PSScriptRoot -Wait -NoNewWindow -PassThru
        if ($download.ExitCode -ne 0) {
            Write-Warning 'Offline base map download failed; this build ships without it.'
        }
    }
    if (Test-Path (Join-Path $mapSource 'complete.stamp')) {
        $outputDir = Split-Path $outputPath
        $mapOutput = Join-Path $outputDir 'map'
        $mapStage = Join-Path $outputDir 'map-overview-stage'
        if (Test-Path $mapStage) {
            Remove-Item -LiteralPath $mapStage -Recurse -Force
        }
        New-Item -ItemType Directory -Path $mapStage | Out-Null
        for ($zoom = 0; $zoom -le 4; $zoom++) {
            $sourceZoom = Join-Path $mapSource $zoom
            if (Test-Path $sourceZoom) {
                $stageZoom = Join-Path $mapStage $zoom
                robocopy $sourceZoom $stageZoom /E /COPY:DAT /NJH /NJS /NP /NFL /NDL | Out-Null
                if ($LASTEXITCODE -ge 8) {
                    throw "Copying map zoom $zoom failed (robocopy exit code $LASTEXITCODE)."
                }
            }
        }
        robocopy $mapSource $mapStage 'complete.stamp' /COPY:DAT /NJH /NJS /NP /NFL /NDL | Out-Null
        if ($LASTEXITCODE -ge 8) {
            throw "Copying the offline map stamp failed (robocopy exit code $LASTEXITCODE)."
        }
        # GitHub Actions propagates the last native command's exit code.
        $global:LASTEXITCODE = 0
        if (Test-Path $mapOutput) {
            Remove-Item -LiteralPath $mapOutput -Recurse -Force
        }
        Move-Item -LiteralPath $mapStage -Destination $mapOutput
    }
    else {
        $mapOutput = Join-Path (Split-Path $outputPath) 'map'
        if (Test-Path $mapOutput) {
            Remove-Item -LiteralPath $mapOutput -Recurse -Force
        }
    }
    Write-Host "Built $BuildProfile version ${version}: $outputPath"
}
finally {
    Pop-Location
}
