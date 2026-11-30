$ErrorActionPreference = 'Stop'

# Run from the extracted installer. Installs per-user so no administrator
# rights are required, then registers Explorer context-menu verbs.
if ($env:AUDIOCONVERT_INSTALL_LOG) {
    try {
        "START $(Get-Date -Format o)" | Set-Content -LiteralPath $env:AUDIOCONVERT_INSTALL_LOG
        trap {
            "ERROR $_" | Add-Content -LiteralPath $env:AUDIOCONVERT_INSTALL_LOG
            "DONE $(Get-Date -Format o)" | Add-Content -LiteralPath $env:AUDIOCONVERT_INSTALL_LOG
            exit 1
        }
    } catch { }
}
$source = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $env:LOCALAPPDATA 'AudioConvert'
$exe = Join-Path $target 'audioconvert.exe'
$uninstall = Join-Path $target 'uninstall-windows.ps1'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcut = Join-Path $startMenu 'AudioConvert.lnk'
$version = '0.1.0'

function Write-InstallLog {
    param([string]$Message)
    if ($env:AUDIOCONVERT_INSTALL_LOG) {
        "$Message" | Add-Content -LiteralPath $env:AUDIOCONVERT_INSTALL_LOG
    }
}

function Set-RegString {
    param([string]$Path, [string]$Name, [string]$Value)
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($Path)
    try {
        $key.SetValue($Name, $Value, [Microsoft.Win32.RegistryValueKind]::String)
    } finally {
        $key.Close()
    }
}

Write-InstallLog "SOURCE $source"
Write-InstallLog "TARGET $target"
Get-Process -Name audioconvert -ErrorAction SilentlyContinue | Stop-Process -Force

New-Item -ItemType Directory -Force -Path $target | Out-Null
New-Item -ItemType Directory -Force -Path $startMenu | Out-Null
Get-ChildItem -LiteralPath $source -Force |
    Where-Object { $_.Name -ne 'install-windows.ps1' } |
    Copy-Item -Destination $target -Recurse -Force

$exeQuoted = '"' + $exe + '"'
$addFile = $exeQuoted + ' "%1"'
$addBackground = $exeQuoted + ' "%V"'
$extensions = @(
    '.mp3', '.flac', '.wav', '.ogg', '.opus', '.m4a', '.m4b',
    '.aac', '.wma', '.aif', '.aiff', '.wv'
)

foreach ($extension in $extensions) {
    $verb = "Software\Classes\SystemFileAssociations\$extension\shell\AudioConvert"
    Set-RegString $verb '' 'Add to AudioConvert'
    Set-RegString $verb 'Icon' $exeQuoted
    Set-RegString $verb 'MultiSelectModel' 'Player'
    Set-RegString "$verb\command" '' $addFile
}

foreach ($path in @(
    'Software\Classes\Directory\shell\AudioConvert',
    'Software\Classes\Directory\Background\shell\AudioConvert'
)) {
    Set-RegString $path '' 'Add to AudioConvert'
    Set-RegString $path 'Icon' $exeQuoted
    Set-RegString $path 'MultiSelectModel' 'Player'
    if ($path -like '*Background*') {
        Set-RegString "$path\command" '' $addBackground
    } else {
        Set-RegString "$path\command" '' $addFile
    }
}

$uninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AudioConvert'
Set-RegString $uninstallKey 'DisplayName' 'AudioConvert'
Set-RegString $uninstallKey 'DisplayVersion' $version
Set-RegString $uninstallKey 'Publisher' 'brocass'
Set-RegString $uninstallKey 'DisplayIcon' $exeQuoted
Set-RegString $uninstallKey 'InstallLocation' $target
Set-RegString $uninstallKey 'UninstallString' ('powershell.exe -NoProfile -ExecutionPolicy Bypass -File "' + $uninstall + '"')
Set-RegString $uninstallKey 'NoModify' '1'
Set-RegString $uninstallKey 'NoRepair' '1'

$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($shortcut)
$link.TargetPath = $exe
$link.WorkingDirectory = $target
$link.IconLocation = "$exe,0"
$link.Description = 'Batch audio converter and tag editor'
$link.Save()
Write-InstallLog "INSTALLED $(Test-Path -LiteralPath $exe)"

if (-not $env:AUDIOCONVERT_SILENT_INSTALL) {
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.MessageBox]::Show(
        "AudioConvert $version installed to:`n$target`n`nRight-click a supported audio file or folder and choose Add to AudioConvert.",
        'AudioConvert',
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Information
    ) | Out-Null
}
Write-InstallLog "DONE $(Get-Date -Format o)"
