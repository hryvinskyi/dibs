# Installs the yw command line from a release: picks the archive for this machine, checks it
# against the release's SHA256SUMS, and puts yw.exe in %LOCALAPPDATA%\Programs\yw, which it adds
# to your user PATH. A copy of it, dibs.exe, goes beside it. Where an older install already put
# dibs.exe in %LOCALAPPDATA%\Programs\dibs and there is no Programs\yw, it installs there instead,
# so that the dibs on your PATH is the new one.
#
#   irm https://github.com/hryvinskyi/yardwright/releases/latest/download/install.ps1 | iex
#
# A particular release, or another directory, through the environment:
#
#   $env:YW_VERSION = '1.2.3'; irm https://github.com/hryvinskyi/yardwright/releases/latest/download/install.ps1 | iex
#
# or through parameters, from a downloaded copy of this file:
#
#   .\install.ps1 -Version 1.2.3 -InstallDir C:\Tools\yw
#
# Environment (each DIBS_ variable is read when its YW_ twin is unset or empty):
#   YW_VERSION       the release to install (1.2.3 or v1.2.3); the latest when absent; or DIBS_VERSION
#   YW_INSTALL_DIR   where yw.exe and dibs.exe go (default: %LOCALAPPDATA%\Programs\yw, or
#                    %LOCALAPPDATA%\Programs\dibs when it holds dibs.exe and Programs\yw does not);
#                    or DIBS_INSTALL_DIR
#   YW_RELEASE_URL   where releases are downloaded from, laid out as GitHub lays them out
#                    (default: https://github.com/hryvinskyi/yardwright/releases); or DIBS_RELEASE_URL
#
# Nothing is installed unless the archive's checksum matches the release's SHA256SUMS. This script
# does not check the release's signature of that file; `yw self-update` does.
param(
    [string]$Version = '',
    [string]$InstallDir = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$ProgressPreference = 'SilentlyContinue'
# Whether this is Windows, read the same way in Windows PowerShell and in PowerShell 6 and later.
# Unblock-File, which clears the mark Windows sets on a downloaded file, runs only there.
$onWindows = [Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT

function Stop-Install([string]$Message) {
    throw "yw install: $Message"
}

# The value of the environment variable YW_<Name>, or of DIBS_<Name> when that one is unset or
# empty; every variable this script reads is read through it.
function Get-Setting([string]$Name) {
    foreach ($prefix in 'YW_', 'DIBS_') {
        $value = [Environment]::GetEnvironmentVariable($prefix + $Name)
        if (-not [string]::IsNullOrWhiteSpace($value)) {
            return $value
        }
    }
    return ''
}

[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = Get-Setting 'VERSION'
}
if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    $InstallDir = Get-Setting 'INSTALL_DIR'
}
$releaseUrl = Get-Setting 'RELEASE_URL'
if ([string]::IsNullOrWhiteSpace($releaseUrl)) {
    $releaseUrl = 'https://github.com/hryvinskyi/yardwright/releases'
}
$releaseUrl = $releaseUrl.TrimEnd('/')

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    if ([string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        Stop-Install 'LOCALAPPDATA is not set; pass -InstallDir or set YW_INSTALL_DIR.'
    }
    $programs = Join-Path $env:LOCALAPPDATA 'Programs'
    $InstallDir = Join-Path $programs 'yw'
    $older = Join-Path $programs 'dibs'
    if (-not (Test-Path -LiteralPath $InstallDir -PathType Container) -and (Test-Path -LiteralPath (Join-Path $older 'dibs.exe') -PathType Leaf)) {
        $InstallDir = $older
        Write-Host "Found $older, so installing there."
    }
}

# The scope whose PATH this script reads and changes. YW_PATH_SCOPE=Process confines the change to
# this process, which is how the script is run under test.
$pathScope = 'User'
if ($env:YW_PATH_SCOPE -eq 'Process') {
    $pathScope = 'Process'
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = ''
} else {
    $Version = $Version.Trim()
    if ($Version.StartsWith('v')) {
        $Version = $Version.Substring(1)
    }
    if ($Version -notmatch '^[0-9A-Za-z.+-]+$') {
        Stop-Install "'$Version' is not a release version."
    }
}

# The target triple of this machine's release archive.
$architecture = $env:PROCESSOR_ARCHITEW6432
if ([string]::IsNullOrWhiteSpace($architecture)) {
    $architecture = $env:PROCESSOR_ARCHITECTURE
}
switch ($architecture) {
    'AMD64' { $target = 'x86_64-pc-windows-msvc' }
    'ARM64' { $target = 'aarch64-pc-windows-msvc' }
    default { Stop-Install "there is no yw release for Windows on $architecture." }
}

# Downloads a URL into a file.
function Get-Release([string]$Url, [string]$Path) {
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $Path
    } catch {
        Stop-Install "could not download $Url"
    }
}

# The lines of a SHA256SUMS file as digest and name pairs.
function Read-Sums([string]$Path) {
    foreach ($line in Get-Content -LiteralPath $Path) {
        if ($line -match '^([0-9A-Fa-f]{64})\s+\*?(.+?)\s*$') {
            [pscustomobject]@{ Hash = $Matches[1].ToLowerInvariant(); Name = $Matches[2] }
        }
    }
}

$work = Join-Path ([IO.Path]::GetTempPath()) ('yw-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    if ($Version -eq '') {
        $latestSums = Join-Path $work 'latest-sums'
        Get-Release "$releaseUrl/latest/download/SHA256SUMS" $latestSums
        $pattern = '^yw-(.+)-' + [regex]::Escape($target) + '\.zip$'
        $listed = @(Read-Sums $latestSums | Where-Object { $_.Name -match $pattern })
        if ($listed.Count -eq 0) {
            Stop-Install "the latest release lists no archive for $target."
        }
        $listed[0].Name -match $pattern | Out-Null
        $Version = $Matches[1]
    }

    $base = "$releaseUrl/download/v$Version"
    $archive = "yw-$Version-$target.zip"
    Write-Host "Installing yw $Version for $target."

    $sums = Join-Path $work 'SHA256SUMS'
    Get-Release "$base/SHA256SUMS" $sums
    Write-Host "This install script does not verify the release's signature; it checks the archive against SHA256SUMS only."
    $entry = @(Read-Sums $sums | Where-Object { $_.Name -eq $archive })
    if ($entry.Count -eq 0) {
        Stop-Install "release $Version lists no archive named $archive."
    }

    $zip = Join-Path $work $archive
    Get-Release "$base/$archive" $zip
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    if ($actual -ne $entry[0].Hash) {
        Stop-Install "the checksum of $archive does not match the release's SHA256SUMS; nothing was installed."
    }

    $unpacked = Join-Path $work 'unpacked'
    Expand-Archive -LiteralPath $zip -DestinationPath $unpacked
    $binary = Join-Path (Join-Path $unpacked "yw-$Version-$target") 'yw.exe'
    if (-not (Test-Path -LiteralPath $binary)) {
        Stop-Install "$archive holds no yw.exe."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $installed = Join-Path $InstallDir 'yw.exe'
    $previous = Join-Path $InstallDir 'yw.old.exe'
    if (Test-Path -LiteralPath $previous) {
        Remove-Item -LiteralPath $previous -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $installed) {
        # A running yw.exe cannot be overwritten, but it can be renamed out of the way.
        try {
            Move-Item -LiteralPath $installed -Destination $previous -Force
        } catch {
            Stop-Install "could not replace $installed; close the programs that run it and try again."
        }
    }
    Copy-Item -LiteralPath $binary -Destination $installed
    if ($onWindows) {
        Unblock-File -LiteralPath $installed
    }

    # dibs.exe is a copy of yw.exe. The copy is made under a temporary name and renamed over the
    # old dibs.exe, so that one of the two is always there; a running dibs.exe is renamed out of
    # the way first.
    $dibs = Join-Path $InstallDir 'dibs.exe'
    $dibsNew = Join-Path $InstallDir 'dibs.new.exe'
    $dibsOld = Join-Path $InstallDir 'dibs.old.exe'
    Copy-Item -LiteralPath $installed -Destination $dibsNew -Force
    if ($onWindows) {
        Unblock-File -LiteralPath $dibsNew
    }
    try {
        Move-Item -LiteralPath $dibsNew -Destination $dibs -Force
    } catch {
        try {
            if (Test-Path -LiteralPath $dibsOld) {
                Remove-Item -LiteralPath $dibsOld -Force
            }
            Move-Item -LiteralPath $dibs -Destination $dibsOld -Force
            Move-Item -LiteralPath $dibsNew -Destination $dibs -Force
        } catch {
            Remove-Item -LiteralPath $dibsNew -Force -ErrorAction SilentlyContinue
            Stop-Install "installed $installed, but could not replace $dibs; close the programs that run it and try again."
        }
    }
    Write-Host "Installed $installed, and $dibs, a copy of it."

    $userPath = [Environment]::GetEnvironmentVariable('Path', $pathScope)
    if ($null -eq $userPath) {
        $userPath = ''
    }
    $separator = [string][IO.Path]::PathSeparator
    $entries = @($userPath -split [regex]::Escape($separator) | Where-Object { $_ -ne '' })
    $onPath = $false
    foreach ($item in $entries) {
        if ($item.TrimEnd('\') -ieq $InstallDir.TrimEnd('\')) {
            $onPath = $true
        }
    }
    if (-not $onPath) {
        $newPath = ($entries + $InstallDir) -join $separator
        [Environment]::SetEnvironmentVariable('Path', $newPath, $pathScope)
        $env:Path = "$env:Path$separator$InstallDir"
        Write-Host "Added $InstallDir to your user PATH; terminals that are already open need restarting."
    }
    Write-Host 'Next: yw login --server <url>, inside a checkout that has a .yw.toml.'
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
