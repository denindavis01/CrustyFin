# Installs CrustyFin silently, as winget does, checks what is there, and uninstalls it.
# Stops if CrustyFin is already installed, so that it can't remove someone's own copy.
param(
    [Parameter(Mandatory)] [string] $Setup,
    [Parameter(Mandatory)] [string] $Files,
    [string] $Dir = "$env:LOCALAPPDATA\Programs\CrustyFin"
)
$ErrorActionPreference = 'Stop'
$list = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'CrustyFin.lnk'

function Get-Entry {
    # A new Windows user has no such list yet.
    if (-not (Test-Path $list)) { return }
    Get-ChildItem $list |
        Get-ItemProperty | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'CrustyFin' }
}
function Invoke-Silent([string] $Exe, [string[]] $More = @()) {
    $p = Start-Process $Exe -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $More) -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "$Exe ended with $($p.ExitCode)" }
}

if ((Get-Entry) -or (Test-Path $Dir) -or (Test-Path $shortcut)) { throw 'CrustyFin is already installed here' }

Invoke-Silent (Resolve-Path $Setup).Path @("/DIR=`"$Dir`"")
foreach ($file in Get-ChildItem -Force $Files) {
    $there = Join-Path $Dir $file.Name
    if (-not (Test-Path $there)) { throw "$($file.Name) wasn't installed" }
    if ((Get-FileHash $there).Hash -ne (Get-FileHash $file.FullName).Hash) { throw "$($file.Name) differs" }
}
if (-not (Test-Path $shortcut)) { throw 'No Start menu entry' }
$target = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath
if ($target -ne "$Dir\CrustyFin.exe") { throw "The Start menu entry opens $target" }
$entry = Get-Entry
$version = (Get-Item "$Dir\CrustyFin.exe").VersionInfo.ProductVersion
if ($entry.DisplayVersion -ne $version) { throw "Windows lists $($entry.DisplayVersion), the app is $version" }

Invoke-Silent $entry.UninstallString.Trim('"')
# The uninstaller finishes from a copy of itself.
for ($i = 0; $i -lt 50 -and (Test-Path $Dir); $i++) { Start-Sleep -Milliseconds 200 }
if ((Test-Path $Dir) -or (Test-Path $shortcut) -or (Get-Entry)) { throw 'Uninstalling left something behind' }
"CrustyFin $version installs and uninstalls cleanly"
