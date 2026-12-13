# Builds both Windows deliverables into dist\:
#   dist\Sidebar PDF.exe                  portable executable, runs from anywhere
#   dist\Sidebar-PDF-Setup-<version>.exe  installer (needs Inno Setup 6.3+)
#
# The app icon and version details are embedded by build.rs, so the .exe needs no extra files.
#
#   scripts\package.ps1                   build both
#   scripts\package.ps1 -PortableOnly     skip the installer
#   scripts\package.ps1 -SkipBuild        package the existing target\release build
param(
    [switch]$PortableOnly,
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --locked --release
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
    $built = Resolve-Path target\release\sidebar-pdf.exe

    # Portable build.
    New-Item -ItemType Directory -Force dist | Out-Null
    $exe = Join-Path dist 'Sidebar PDF.exe'
    try {
        Copy-Item $built $exe -Force
    } catch {
        throw "Could not replace $exe. Close Sidebar PDF and run this script again."
    }
    Copy-Item README.md dist\README.md -Force
    Write-Host "Portable:  $((Resolve-Path $exe).Path)"

    if (-not $PortableOnly) {
        $iscc = @(
            (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
        ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
        if (-not $iscc) {
            throw ("Inno Setup 6 was not found, so the installer was not built. Install it with " +
                "'winget install JRSoftware.InnoSetup', or run with -PortableOnly.")
        }

        $version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
            Where-Object name -eq 'sidebar-pdf' | Select-Object -ExpandProperty version
        $numeric = ($version -split '[-+]')[0]

        $defines = @(
            "/DAppVersion=$version"
            "/DNumericVersion=$numeric"
            "/DSourceExe=$($built.Path)"
        )
        # build.rs renders the icon into its OUT_DIR; reuse it for Setup's own icon.
        $ico = Get-ChildItem target\release\build -Recurse -Filter sidebar-pdf.ico -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($ico) { $defines += "/DSetupIcon=$($ico.FullName)" }

        & $iscc /Q @defines installer\sidebar-pdf.iss
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
        $setup = Join-Path dist "Sidebar-PDF-Setup-$version.exe"
        Write-Host "Installer: $((Resolve-Path $setup).Path)"
    }

    # Explorer caches icons by file path, so an existing copy can keep showing the old icon.
    if (Get-Command ie4uinit.exe -ErrorAction SilentlyContinue) {
        ie4uinit.exe -show
    }
} finally {
    Pop-Location
}
