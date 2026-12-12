# ReVIctory 简体中文汉化版 — 一键编译
# 用法：右键“使用 PowerShell 运行”，或双击 一键编译.bat
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

Write-Host '== ReVIctory 汉化版一键编译 ==' -ForegroundColor Cyan

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host '未找到 cargo。请先安装 Rust 与 MSVC 生成工具：' -ForegroundColor Yellow
    Write-Host '  winget install Rustlang.Rustup'
    Write-Host '  winget install Microsoft.VisualStudio.2022.BuildTools'
    Write-Host '安装后重新运行本脚本。'
    Read-Host '按回车退出'
    exit 1
}

if (-not (Test-Path 'bin\fidelityfx-2.4.0') -or -not (Test-Path 'bin\streamline')) {
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Write-Host '缺少 bin/ 运行库，且未找到 git。请安装 Git 后重试。' -ForegroundColor Red
        Read-Host '按回车退出'
        exit 1
    }
    Write-Host '正在从上游获取 bin/ 运行库（约 200 MB，只需一次）...' -ForegroundColor Cyan
    $tmp = Join-Path $env:TEMP ('revictory-bin-' + [guid]::NewGuid().ToString('N'))
    git clone --depth 1 --filter=blob:none --sparse https://github.com/ReTerryDavis/ReVIctory.git $tmp
    git -C $tmp sparse-checkout set bin
    Copy-Item (Join-Path $tmp 'bin') (Join-Path $root 'bin') -Recurse -Force
    Remove-Item $tmp -Recurse -Force
    Write-Host 'bin/ 已就绪。' -ForegroundColor Green
}

Write-Host '正在编译 release 启动器（首次约 5–15 分钟）...' -ForegroundColor Cyan
cargo build --locked --release -p victory
if ($LASTEXITCODE -ne 0) {
    Write-Host '编译失败，请把上面的错误发给我。' -ForegroundColor Red
    Read-Host '按回车退出'
    exit $LASTEXITCODE
}

$out = Join-Path $root 'dist\ReVIctory-ZH'
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item 'target\release\victory.exe' $out -Force
Copy-Item 'README.md', '汉化说明.md' $out -Force -ErrorAction SilentlyContinue
@"
ReVIctory v0.10.0-zh-build1 简体中文汉化版
启动器：victory.exe（不带参数双击）
构建时间：$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')
上游：ReTerryDavis/ReVIctory dd307da
"@ | Set-Content (Join-Path $out '编译信息.txt') -Encoding utf8

$zip = Join-Path $root 'ReVIctory-ZH-win64.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path "$out\*" -DestinationPath $zip -Force

Write-Host ''
Write-Host '编译完成：' -ForegroundColor Green
Write-Host "  $out\victory.exe"
Write-Host "  压缩包：$zip"
Read-Host '按回车退出'
