# Windows x64 설치 파일을 만든다: out\DeskBoard-win-x64-setup.exe와 SHA-256.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
npx tauri build --bundles nsis
if ($LASTEXITCODE) { throw '설치 파일 빌드 실패' }
$built = "target/release/bundle/nsis/DeskBoard_${version}_x64-setup.exe"
if (!(Test-Path $built)) { throw "설치 파일이 없습니다: $built" }
New-Item -ItemType Directory -Force out | Out-Null
$exe = Join-Path $PSScriptRoot 'out/DeskBoard-win-x64-setup.exe'
Copy-Item $built $exe -Force
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$exe.sha256" -Value "$hash  DeskBoard-win-x64-setup.exe" -Encoding ascii -NoNewline
Write-Output "$hash  $exe"
