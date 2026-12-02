$ErrorActionPreference = 'Stop'

Push-Location $PSScriptRoot
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
    Write-Host "Built: $PSScriptRoot\target\release\gui_sdr_gps_sim.exe"
}
finally {
    Pop-Location
}
