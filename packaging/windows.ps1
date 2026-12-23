# Builds Vela and its Windows installer, target\packages\Vela-windows.exe.
# Inno Setup is used where it is installed, and otherwise unpacked into
# target\tools, where it changes nothing else on the computer.
#
# Set SIGN_WITH to a signtool command line ending in $f to sign the program,
# the installer and the uninstaller. Unsigned, Windows warns people first.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$version = (Select-String '^version = "(.*)"' Cargo.toml | Select-Object -First 1).Matches.Groups[1].Value
# Without this the program names the folders of whoever built it.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PWD=vela" -join [char]0x1f
cargo build --release --locked
if ($LASTEXITCODE) { throw 'The build failed' }

$tools = Join-Path $PWD 'target\tools'
$compiler = @("$tools\inno\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $compiler) {
    New-Item -ItemType Directory -Force $tools | Out-Null
    $setup = "$tools\innosetup.exe"
    Invoke-WebRequest 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe' -OutFile $setup -UseBasicParsing
    if ((Get-AuthenticodeSignature $setup).Status -ne 'Valid') { throw 'Inno Setup is not signed by its makers' }
    Start-Process $setup "/PORTABLE=1 /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES /NOICONS /DIR=`"$tools\inno`"" -Wait
    $compiler = "$tools\inno\ISCC.exe"
}
$options = @('/Qp', "/DVersion=$version")
if ($env:SIGN_WITH) {
    Invoke-Expression ($env:SIGN_WITH -replace '\$f', '"target\release\vela.exe"')
    if ($LASTEXITCODE) { throw 'Signing failed' }
    $options += "/Ssign=$env:SIGN_WITH", '/DSigned'
}
& $compiler @options packaging\windows.iss
if ($LASTEXITCODE) { throw 'The installer was not built' }
Get-Item 'target\packages\Vela-windows.exe'
