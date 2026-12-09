# Prepares the Lexar NM710 for tahoe-install.sh: replaces the empty exFAT "MACOS" placeholder (made by
# lexar-split.ps1) with a raw placeholder for macOS and, right after it, a 30 GB FAT32 partition "TAHOESTG",
# then copies the staged install there: payload.aa.* + md5.txt (anathema-media payload-stage), os.aa.* app.aa.*
# + .md5 (ridiff-decode + fs-aa), links.txt (zip-member) and tahoe-install.sh.
# Stops before changing anything unless the disk and the MACOS partition look exactly as expected (empty exFAT).
# Run again after a failed copy: it finds TAHOESTG and only copies.
# Usage: powershell -ExecutionPolicy Bypass -File D:\anathema-wt\tools\m27\tahoe-stage.ps1
# It needs administrator rights; started from a normal PowerShell it asks for them (UAC) and prints the elevated
# run's output, which is also kept in D:\anathema-cache\tahoe-stage.log.
param([string]$Stage = 'D:\anathema-cache\tahoe\stage', [string]$Meta = 'D:\anathema-cache\tahoe\meta', [int]$StageGB = 30)
$ErrorActionPreference = 'Stop'
$log = 'D:\anathema-cache\tahoe-stage.log'
$script = Join-Path $PSScriptRoot 'tahoe-install.sh'

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    if (Test-Path $log) { Remove-Item $log }
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Stage', "`"$Stage`"", '-Meta', "`"$Meta`"", '-StageGB', $StageGB)
    try {
        $p = Start-Process powershell -Verb RunAs -ArgumentList $argList -Wait -PassThru -WindowStyle Hidden
    } catch {
        Write-Error 'elevation was declined or failed'
        exit 2
    }
    if (Test-Path $log) { Get-Content $log } else { 'the elevated run left no log' }
    exit $p.ExitCode
}

$body = {
    # what will be copied, checked before touching the disk
    $files = @(Get-ChildItem $Stage -File | Where-Object { $_.Name -match '^(payload|os|app)\.aa\.\d{3}$' -or $_.Name -in 'md5.txt', 'os.md5', 'app.md5' })
    foreach ($need in 'payload.aa.000', 'os.aa.000', 'app.aa.000', 'md5.txt', 'os.md5', 'app.md5') {
        if (-not ($files | Where-Object Name -eq $need)) { throw "$need is missing from $Stage; nothing was changed" }
    }
    if (-not (Test-Path "$Meta\links.txt")) { throw "links.txt is missing from $Meta; nothing was changed" }
    if (-not (Test-Path $script)) { throw "tahoe-install.sh is missing next to this script; nothing was changed" }
    $need = ($files | Measure-Object Length -Sum).Sum + (Get-Item "$Meta\links.txt").Length
    "to copy: $($files.Count) files, $([math]::Round($need/1GB,2)) GB"
    if ($need -gt ($StageGB - 1) * 1GB) { throw "the staged files need more than $StageGB GB; nothing was changed" }

    # the disk, by identity
    $disks = @(Get-Disk | Where-Object { $_.FriendlyName -eq 'Lexar SSD NM710 500GB' -and $_.BusType -eq 'NVMe' -and $_.PartitionStyle -eq 'GPT' -and -not $_.IsBoot -and -not $_.IsSystem })
    if ($disks.Count -ne 1) { throw "expected one Lexar NM710 (GPT, not the boot disk), found $($disks.Count)" }
    $disk = $disks[0]
    $parts = @(Get-Partition -DiskNumber $disk.Number)

    $stg = $parts | Where-Object { ($_ | Get-Volume -ErrorAction SilentlyContinue).FileSystemLabel -eq 'TAHOESTG' }
    if (-not $stg) {
        $mac = @($parts | Where-Object { ($_ | Get-Volume -ErrorAction SilentlyContinue).FileSystemLabel -eq 'MACOS' })
        if ($mac.Count -ne 1) { throw "expected one partition labelled MACOS on disk $($disk.Number), found $($mac.Count); nothing was changed" }
        $mac = $mac[0]
        $vol = $mac | Get-Volume
        if ($vol.FileSystem -ne 'exFAT') { throw "MACOS is $($vol.FileSystem), expected exFAT; nothing was changed" }
        if ($vol.Size - $vol.SizeRemaining -gt 64MB) { throw "MACOS holds $([math]::Round(($vol.Size - $vol.SizeRemaining)/1MB)) MB, expected it empty; nothing was changed" }
        if ($mac.Size -lt 150GB) { throw "MACOS is only $([math]::Round($mac.Size/1GB,1)) GB; nothing was changed" }
        if ($mac.PartitionNumber -ne ($parts | Measure-Object PartitionNumber -Maximum).Maximum) { throw 'MACOS is not the last partition; nothing was changed' }
        "disk $($disk.Number): MACOS is partition $($mac.PartitionNumber), $([math]::Round($mac.Size/1GB,2)) GB exFAT, empty"

        $size = $mac.Size
        Remove-Partition -DiskNumber $disk.Number -PartitionNumber $mac.PartitionNumber -Confirm:$false
        $place = New-Partition -DiskNumber $disk.Number -Size ($size - $StageGB * 1GB)
        # the new partition starts where MACOS did and keeps its exFAT boot sectors, so macOS still calls it exFAT
        # and tahoe-install.sh refuses to erase it: zero its first MB (main and backup boot regions)
        $fs = [IO.File]::Open("\\.\PhysicalDrive$($disk.Number)", 'Open', 'ReadWrite', 'ReadWrite')
        try { $fs.Position = $place.Offset; $fs.Write((New-Object byte[] 1MB), 0, 1MB); $fs.Flush() } finally { $fs.Close() }
        'cleared the old exFAT boot sectors of the placeholder'
        "placeholder for macOS: partition $($place.PartitionNumber), $([math]::Round($place.Size/1GB,2)) GB, no file system (tahoe-install.sh erases it as APFS)"
        $new = New-Partition -DiskNumber $disk.Number -UseMaximumSize -AssignDriveLetter
        Format-Volume -Partition $new -FileSystem FAT32 -NewFileSystemLabel 'TAHOESTG' -Confirm:$false | Out-Null
        $stg = Get-Partition -DiskNumber $disk.Number -PartitionNumber $new.PartitionNumber
        "staging: partition $($stg.PartitionNumber), $([math]::Round($stg.Size/1GB,2)) GB FAT32 TAHOESTG"
    }
    if (-not $stg.DriveLetter -or $stg.DriveLetter -eq [char]0) {
        Add-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $stg.PartitionNumber -AssignDriveLetter
        $stg = Get-Partition -DiskNumber $disk.Number -PartitionNumber $stg.PartitionNumber
    }
    $dst = "$($stg.DriveLetter):\"
    "TAHOESTG is $dst"

    foreach ($f in $files) {
        $t = Join-Path $dst $f.Name
        if ((Test-Path $t) -and (Get-Item $t).Length -eq $f.Length -and $f.Name -notmatch 'md5') { "have $($f.Name)"; continue }
        Copy-Item $f.FullName $t -Force
        "copied $($f.Name) ($([math]::Round($f.Length/1MB)) MB)"
    }
    Copy-Item "$Meta\links.txt" (Join-Path $dst 'links.txt') -Force
    # the script must keep LF line endings for sh, whatever git checked out
    $text = [IO.File]::ReadAllText($script) -replace "`r`n", "`n"
    [IO.File]::WriteAllBytes((Join-Path $dst 'tahoe-install.sh'), [Text.Encoding]::UTF8.GetBytes($text))
    'copied links.txt and tahoe-install.sh'
    foreach ($f in $files) {
        if ((Get-Item (Join-Path $dst $f.Name)).Length -ne $f.Length) { throw "$($f.Name) has the wrong size on $dst" }
    }
    Get-Partition -DiskNumber $disk.Number | Select-Object PartitionNumber, DriveLetter, GptType, @{n='SizeGB';e={[math]::Round($_.Size/1GB,2)}} | Format-Table -AutoSize | Out-String
    'done. In the Recovery Terminal: sh /Volumes/TAHOESTG/tahoe-install.sh'
}

$code = 0
try { & $body 2>&1 | Tee-Object -FilePath $log }
catch { "ERROR: $_" | Tee-Object -FilePath $log -Append; $code = 1 }
exit $code
