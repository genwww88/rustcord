$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "Rust не найден. Установи: winget install --id Rustlang.Rustup -e" -ForegroundColor Red
    Write-Host "И C++ Build Tools: см. README.md" -ForegroundColor Red
    exit 1
}

# Держим артефакты сборки подальше от системного диска.
$env:CARGO_TARGET_DIR = "E:\rust-build\rustcord"

Write-Host "Собираю Rustcord (release)..." -ForegroundColor Cyan
cargo build --release

$exe = Join-Path $env:CARGO_TARGET_DIR "release\rustcord.exe"
if (Test-Path $exe) {
    Write-Host "Готово: $exe" -ForegroundColor Green
    Start-Process explorer.exe "/select,`"$exe`""
} else {
    Write-Host "Сборка завершилась без exe — смотри ошибки выше." -ForegroundColor Yellow
}
