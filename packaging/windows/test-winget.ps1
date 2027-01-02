# Installs CrustyFin with winget from a folder of manifests, checks it, and uninstalls it. Needs an
# administrator. Stops if CrustyFin is already installed, so that it can't remove someone's own copy.
param([Parameter(Mandatory)] [string] $Manifests, [Parameter(Mandatory)] [string] $Version)
$ErrorActionPreference = 'Stop'
$dir = "$env:LOCALAPPDATA\Programs\CrustyFin"
if (Test-Path $dir) { throw 'CrustyFin is already installed here' }
# For a manifest from a folder, winget marks the installer as coming from the internet, and
# SmartScreen asks about it in a window nobody can answer here. This skips the question.
$env:SEE_MASK_NOZONECHECKS = 1

winget --version
winget settings --enable LocalManifestFiles
winget validate --manifest $Manifests
# -1978335192: only warnings. A winget older than the manifests' schema warns about its address.
if ($LASTEXITCODE -notin 0, -1978335192) { throw "winget validate ended with $LASTEXITCODE" }

winget install --manifest $Manifests --silent --accept-package-agreements --accept-source-agreements --disable-interactivity
if ($LASTEXITCODE -ne 0) { throw "winget install ended with $LASTEXITCODE" }
foreach ($file in 'CrustyFin.exe', 'mpv.exe', 'libmpv-2.dll') {
    if (-not (Test-Path "$dir\$file")) { throw "$file wasn't installed" }
}
# winget finds the installed app by these three.
$entry = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{819ED456-3D4D-42C1-8382-E53EC40ED5C9}_is1'
if ($entry.DisplayVersion -ne $Version) { throw "Windows lists version $($entry.DisplayVersion), not $Version" }
if ($entry.Publisher -ne 'denindavis01') { throw "Windows lists $($entry.Publisher) as the publisher" }

winget uninstall --manifest $Manifests --silent --accept-source-agreements --disable-interactivity
if ($LASTEXITCODE -ne 0) { throw "winget uninstall ended with $LASTEXITCODE" }
# The uninstaller finishes from a copy of itself.
for ($i = 0; $i -lt 50 -and (Test-Path $dir); $i++) { Start-Sleep -Milliseconds 200 }
if (Test-Path $dir) { throw 'Uninstalling left something behind' }
"winget installs and uninstalls CrustyFin $Version"
