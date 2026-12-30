# Requires a disposable GitHub-hosted Windows runner. Never run against a person's profile.
param(
    [Parameter(Mandatory=$true)][string]$Installer,
    [Parameter(Mandatory=$true)][string]$BuildDirectory,
    [Parameter(Mandatory=$true)][string]$OutputDirectory,
    [Parameter(Mandatory=$true)][string]$Version,
    [Parameter(Mandatory=$true)][string]$MesaBin
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'Run only on an isolated GitHub-hosted Windows x64 machine.'
}
$Installer = (Resolve-Path -LiteralPath $Installer).Path
$BuildDirectory = (Resolve-Path -LiteralPath $BuildDirectory).Path
$MesaBin = (Resolve-Path -LiteralPath $MesaBin).Path
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$repo = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Headroom'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Headroom.lnk'
$installKey = 'HKCU:\Software\Headroom'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Headroom'
if ((Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $installKey) -or
    (Test-Path -LiteralPath $uninstallKey) -or (Test-Path -LiteralPath $shortcut)) {
    throw 'Existing Headroom installation found; refusing to modify it.'
}
function Assert([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}
function Hash([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }
function Invoke-Process([string]$Path, [string]$Arguments, [int]$TimeoutMs = 90000) {
    $p = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru
    try {
        if (-not $p.WaitForExit($TimeoutMs)) {
            Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
            throw "Timed out: $Path $Arguments"
        }
        return $p.ExitCode
    } finally { $p.Dispose() }
}
function Assert-PE([string]$Path, [UInt16]$ExpectedMachine) {
    $f = [IO.File]::OpenRead($Path)
    $r = [IO.BinaryReader]::new($f)
    try {
        Assert ($r.ReadUInt16() -eq 0x5A4D) "Not an MZ executable: $Path"
        $f.Position = 0x3c
        $peOffset = $r.ReadUInt32()
        $f.Position = $peOffset
        Assert ($r.ReadUInt32() -eq 0x00004550) "No PE header: $Path"
        Assert ($r.ReadUInt16() -eq $ExpectedMachine) "Incorrect PE architecture for $Path (expected machine $ExpectedMachine)"
    } finally { $r.Dispose() }
}
function Check-Installation {
    $a = Join-Path $installDir 'headroom.exe'
    $m = Join-Path $installDir 'headroom-mcp.exe'
    foreach ($n in @('headroom.exe','headroom-mcp.exe','uninstall.exe','MCP.md','licenses.txt','LICENSE.txt','README.md')) {
        Assert (Test-Path -LiteralPath (Join-Path $installDir $n) -PathType Leaf) "Missing $n"
    }
    Assert-PE $a 0x8664
    Assert-PE $m 0x8664
    Assert ((Hash $a) -eq (Hash (Join-Path $BuildDirectory 'headroom.exe'))) 'Installed GUI differs from native build'
    Assert ((Hash $m) -eq (Hash (Join-Path $BuildDirectory 'headroom-mcp.exe'))) 'Installed MCP differs from native build'
    $reg = Get-ItemProperty -LiteralPath $uninstallKey
    Assert ($reg.DisplayVersion -eq $Version) 'Incorrect uninstall version'
    Assert ($reg.InstallLocation -eq $installDir) 'Incorrect install location'
    Assert ((Get-ItemProperty -LiteralPath $installKey).Dir -eq $installDir) 'Install directory registry missing'
    Assert (Test-Path -LiteralPath $shortcut -PathType Leaf) 'Start menu shortcut missing'
    $shell = New-Object -ComObject WScript.Shell
    $lnk = $shell.CreateShortcut($shortcut)
    Assert ($lnk.TargetPath -eq $a) 'Start menu target is incorrect'
    Add-Type -AssemblyName System.Drawing
    $icon = [Drawing.Icon]::ExtractAssociatedIcon($a)
    Assert ($null -ne $icon -and $icon.Width -gt 0) 'App icon resource missing'
    $icon.Dispose()
    Assert ((Invoke-Process $a '--version') -eq 0) 'Installed GUI version command failed'
    $reported = (& $m --version | Out-String).Trim()
    Assert ($LASTEXITCODE -eq 0 -and $reported -eq "headroom-mcp $Version") "Wrong MCP version: $reported"
}
function Assert-Prefs([string]$Path) {
    $p = Get-Content -Raw -LiteralPath $Path | ConvertFrom-Json
    Assert ($p.lang -eq 'Vi' -and $p.dark -eq $false -and $p.frames -eq 512 -and $p.future_field.retained) 'Preferences not retained'
}
function Run-Gui([string]$Name,[string[]]$Commands) {
    $script = Join-Path $OutputDirectory "$Name.script.txt"
    $Commands | Set-Content -LiteralPath $script -Encoding utf8
    $env:HEADROOM_SCRIPT = $script
    $p = Start-Process -FilePath (Join-Path $installDir 'headroom.exe') -PassThru -WorkingDirectory $installDir -RedirectStandardOutput (Join-Path $OutputDirectory "$Name.stdout.log") -RedirectStandardError (Join-Path $OutputDirectory "$Name.stderr.log")
    try {
        if (-not $p.WaitForExit(90000)) {
            Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
            throw "Installed GUI did not exit normally: $Name"
        }
        if ($p.ExitCode -ne 0) {
            Get-Content -LiteralPath (Join-Path $OutputDirectory "$Name.stderr.log") -ErrorAction SilentlyContinue
            throw "Installed GUI exited with $($p.ExitCode): $Name"
        }
    } finally { $p.Dispose(); Remove-Item Env:HEADROOM_SCRIPT -ErrorAction SilentlyContinue }
}
Assert-PE $Installer 0x014c # Stock Unicode x86 installer; the installed apps must be x64.
Assert ((Invoke-Process $Installer '/S') -eq 0) 'Initial Windows install failed'
Check-Installation
Write-Host 'PASS default per-user installer: x64 GUI and MCP, version, icon, shortcut, registry, licenses'

# Only the GUI and MCP processes see these isolated profile paths.
$originalAppData = $env:APPDATA
$originalLocalAppData = $env:LOCALAPPDATA
$originalHome = $env:USERPROFILE
$originalPath = $env:PATH
$testProfile = Join-Path $env:RUNNER_TEMP "headroom-qa-profile-$PID"
$qaAppData = Join-Path $testProfile 'Roaming'
$qaLocalData = Join-Path $testProfile 'Local'
$prefs = Join-Path $qaAppData 'headroom\settings.json'
$library = Join-Path $installDir 'library\UserSamples'
$globalLibrary = Join-Path $qaLocalData 'headroom\library'
$songs = Join-Path $testProfile 'Songs'
$fixture = Join-Path $library 'keep-user-sample.txt'
$globalFixture = Join-Path $globalLibrary 'keep-global-sample.txt'
$song = Join-Path $songs 'keep-user-song.headroom'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $prefs),$library,$globalLibrary,$songs | Out-Null
'{"frames":512,"seen":["tour"],"future_field":{"retained":true}}' | Set-Content -LiteralPath $prefs -Encoding utf8
'User sample data sentinel' | Set-Content -LiteralPath $fixture
'User global sample sentinel' | Set-Content -LiteralPath $globalFixture
'User song sentinel (installer must not modify)' | Set-Content -LiteralPath $song
$sentinels = @((Hash $fixture),(Hash $globalFixture),(Hash $song))
function Set-TestProfile {
    $env:APPDATA = $qaAppData; $env:LOCALAPPDATA = $qaLocalData; $env:USERPROFILE = $testProfile
}
function Restore-Profile {
    $env:APPDATA = $originalAppData; $env:LOCALAPPDATA = $originalLocalAppData; $env:USERPROFILE = $originalHome
}
function Assert-Sentinels {
    Assert ((Hash $fixture) -eq $sentinels[0] -and (Hash $globalFixture) -eq $sentinels[1] -and (Hash $song) -eq $sentinels[2]) 'User data altered'
}
# Mesa is used for native-window QA on GPU-less runner only; never included in release.
$mesaFiles = @('opengl32.dll','libgallium_wgl.dll')
foreach ($name in $mesaFiles) {
    Assert (-not (Test-Path -LiteralPath (Join-Path $installDir $name))) 'Unexpected bundled QA renderer'
    Copy-Item -LiteralPath (Join-Path $MesaBin $name) -Destination $installDir
}
$env:PATH = "$MesaBin;$originalPath"
$env:GALLIUM_DRIVER = 'llvmpipe'
$env:LIBGL_ALWAYS_SOFTWARE = '1'
$env:RUST_BACKTRACE = '1'
try {
    Set-TestProfile
    Run-Gui '01-initial' @('wait 1','ask none','size 1160 720','lang vi','dark off','ask settings','wait 1.5',"shot $(Join-Path $OutputDirectory '01-initial.ppm')",'quit')
    Assert-Prefs $prefs
    $saved = Hash $prefs
    Restore-Profile
    Assert ((Invoke-Process $Installer '/S') -eq 0) 'Reinstall/upgrade failed'
    Check-Installation
    Assert ((Hash $prefs) -eq $saved) 'Installer changed settings'
    Assert-Sentinels
    Set-TestProfile
    Run-Gui '02-reopened' @('wait 1','ask settings','wait 1.5',"shot $(Join-Path $OutputDirectory '02-reopened.ppm')",'quit')
    Assert-Prefs $prefs
    Write-Host 'PASS installed Windows GUI restart and reinstall preserve language, theme, buffer and unknown fields'
    $env:PATH = $originalPath
    & python (Join-Path $repo 'tools\mcp_smoke.py') (Join-Path $installDir 'headroom-mcp.exe')
    Assert ($LASTEXITCODE -eq 0) 'Installed MCP smoke failed'
    Restore-Profile
    Push-Location $repo
    try {
        & cargo run --locked --release -p headroom-mcp-setup --example verify -- (Join-Path $installDir 'headroom-mcp.exe')
        Assert ($LASTEXITCODE -eq 0) 'Installed setup health check failed'
    } finally { Pop-Location }
    Set-TestProfile
    $si = [Diagnostics.ProcessStartInfo]::new((Join-Path $installDir 'headroom-mcp.exe'))
    $si.UseShellExecute = $false
    $si.RedirectStandardInput = $true
    $si.RedirectStandardOutput = $true
    $si.ArgumentList.Add('--root'); $si.ArgumentList.Add($songs)
    $server = [Diagnostics.Process]::Start($si)
    try {
        $server.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"installer-lock-test","version":"1"},"capabilities":{}}}')
        $server.StandardInput.Flush()
        $answer = $server.StandardOutput.ReadLineAsync()
        Assert ($answer.Wait(10000) -and $null -ne $answer.Result) 'MCP lock fixture did not initialize'
        Assert (($answer.Result | ConvertFrom-Json).result.protocolVersion -eq '2025-11-25') 'MCP lock fixture handshake failed'
        Restore-Profile
        Assert ((Invoke-Process $Installer '/S' 45000) -eq 2) 'Installer did not refuse a running MCP process'
        Assert ((Hash (Join-Path $installDir 'headroom.exe')) -eq (Hash (Join-Path $BuildDirectory 'headroom.exe'))) 'Locked upgrade altered GUI'
        Assert ((Hash (Join-Path $installDir 'headroom-mcp.exe')) -eq (Hash (Join-Path $BuildDirectory 'headroom-mcp.exe'))) 'Locked upgrade altered MCP'
        Assert-Sentinels
    } finally {
        $server.StandardInput.Close()
        if (-not $server.WaitForExit(10000)) {
            $server.Kill(); $server.WaitForExit(); throw 'MCP did not exit on EOF'
        }
        Assert ($server.ExitCode -eq 0) 'MCP failed after stdin EOF'
        $server.Dispose()
    }
} finally {
    Restore-Profile
    $env:PATH = $originalPath
    Remove-Item Env:GALLIUM_DRIVER,Env:LIBGL_ALWAYS_SOFTWARE,Env:RUST_BACKTRACE -ErrorAction SilentlyContinue
    foreach ($name in $mesaFiles) { Remove-Item -LiteralPath (Join-Path $installDir $name) -ErrorAction SilentlyContinue }
}
# NSIS uninstaller runs a temporary process; poll the known installation files.
$saved = Hash $prefs
Assert ((Invoke-Process (Join-Path $installDir 'uninstall.exe') '/S') -eq 0) 'Windows uninstall command failed'
for ($i=0; $i -lt 100 -and ((Test-Path -LiteralPath (Join-Path $installDir 'headroom.exe')) -or (Test-Path -LiteralPath $uninstallKey)); $i++) { Start-Sleep -Milliseconds 200 }
Assert (-not (Test-Path -LiteralPath (Join-Path $installDir 'headroom.exe'))) 'Uninstall left GUI executable'
Assert (-not (Test-Path -LiteralPath (Join-Path $installDir 'headroom-mcp.exe'))) 'Uninstall left MCP executable'
Assert (-not (Test-Path -LiteralPath $shortcut)) 'Uninstall left shortcut'
Assert (-not (Test-Path -LiteralPath $uninstallKey)) 'Uninstall left Add/Remove Programs entry'
Assert ((Hash $prefs) -eq $saved) 'Uninstaller modified preferences'
Assert-Sentinels
@'
import pathlib, sys
out = pathlib.Path(sys.argv[1])
for name in ("01-initial.ppm", "02-reopened.ppm"):
    p = out / name
    data = p.read_bytes()
    kind,w,h,rest = data.split(b" ",3)
    header,pixels = rest.split(b"\n",1)
    assert kind == b"P6" and header == b"255" and int(w)>=900 and int(h)>=600 and len(pixels)==int(w)*int(h)*3, p
    assert sum(pixels)/len(pixels)>140, f"Expected actual light theme render: {p}"
    print(f"PASS native screenshot {name} {w.decode()}x{h.decode()} light theme")
'@ | python - $OutputDirectory
Assert ($LASTEXITCODE -eq 0) 'Native screenshot verification failed'
Write-Host 'PASS installer refused running MCP, uninstall preserved both libraries, preferences and songs'
