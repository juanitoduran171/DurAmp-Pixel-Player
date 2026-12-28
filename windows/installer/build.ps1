# Crea en target\dist el instalador y el .zip portable de DurAmp.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    $iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) { throw 'Falta Inno Setup 6: winget install JRSoftware.InnoSetup' }

    cargo build --release
    if ($LASTEXITCODE) { throw 'No compiló' }
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $meta = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    $target = $meta.target_directory
    $version = ($meta.packages | Where-Object name -eq 'duramp').version
    $icon = Get-ChildItem "$target\release\build\duramp-*\out\duramp.ico" | Sort-Object LastWriteTime | Select-Object -Last 1

    # Todo se arma aparte; la carpeta es solo de este script
    $dist = "$target\dist"
    $stage = "$dist\DurAmp"
    if (Test-Path $stage) { Remove-Item $stage -Recurse }
    New-Item -ItemType Directory -Force $stage | Out-Null
    Copy-Item "$target\release\duramp.exe" "$stage\DurAmp.exe"
    Copy-Item ..\LICENSE "$stage\LICENSE.txt"

    # Licencias de las librerías que van dentro del programa
    $used = cargo tree -e normal --target x86_64-pc-windows-msvc --prefix none -f '{p}' |
        ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Sort-Object -Unique
    $text = New-Object Text.StringBuilder
    foreach ($p in $meta.packages | Sort-Object name, version) {
        if ($p.name -eq 'duramp' -or $used -notcontains "$($p.name) v$($p.version)") { continue }
        [void]$text.AppendLine(('=' * 78)).AppendLine("$($p.name) $($p.version) - $($p.license)").AppendLine($p.repository).AppendLine()
        $dir = Split-Path $p.manifest_path
        Get-ChildItem $dir, "$dir\opus" -File -ErrorAction SilentlyContinue | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE)' |
            ForEach-Object { [void]$text.AppendLine([IO.File]::ReadAllText($_.FullName)) }
    }
    [IO.File]::WriteAllText("$stage\THIRD-PARTY.txt", $text.ToString(), (New-Object Text.UTF8Encoding $true))

    & $iscc /Q "/DVersion=$version" "/DStage=$stage" "/DIcon=$icon" "/DOutDir=$dist" "$PSScriptRoot\duramp.iss"
    if ($LASTEXITCODE) { throw 'Falló el instalador' }

    Copy-Item "$PSScriptRoot\portable.txt" $stage
    Compress-Archive $stage "$dist\DurAmp-$version-portable.zip" -Force
    Get-ChildItem $dist -File | ForEach-Object { '{0}  {1:n1} MB' -f $_.FullName, ($_.Length / 1MB) }
} finally {
    Pop-Location
}
