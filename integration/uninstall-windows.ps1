$ErrorActionPreference = 'Stop'

$target = Join-Path $env:LOCALAPPDATA 'AudioConvert'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcut = Join-Path $startMenu 'AudioConvert.lnk'

function Remove-RegKey {
    param([string]$Path)
    try {
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($Path, $false)
    } catch {
        # Already absent.
    }
}

Get-Process -Name audioconvert -ErrorAction SilentlyContinue | Stop-Process -Force

$extensions = @(
    '.mp3', '.flac', '.wav', '.ogg', '.opus', '.m4a', '.m4b',
    '.aac', '.wma', '.aif', '.aiff', '.wv'
)
foreach ($extension in $extensions) {
    Remove-RegKey "Software\Classes\SystemFileAssociations\$extension\shell\AudioConvert"
}
Remove-RegKey 'Software\Classes\Directory\shell\AudioConvert'
Remove-RegKey 'Software\Classes\Directory\Background\shell\AudioConvert'
Remove-RegKey 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AudioConvert'

Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue

if (-not $env:AUDIOCONVERT_SILENT_INSTALL) {
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.MessageBox]::Show(
        'AudioConvert has been removed.',
        'AudioConvert',
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Information
    ) | Out-Null
}
