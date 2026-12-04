# Makes room for macOS on the Lexar NM710 (D:): shrinks D: to 250 GB, then adds a 300 MB EFI partition (FAT32,
# label EFI) and an exFAT placeholder for the rest (label MACOS), to be erased as APFS in Recovery's Disk Utility.
# Stops before changing anything unless the disk and D: look exactly as expected and D: can shrink that far.
# Usage: powershell -ExecutionPolicy Bypass -File D:\anathema-cache\lexar-split.ps1
# It needs administrator rights; started from a normal PowerShell it asks for them (UAC) and prints the elevated
# run's output, which is also kept in D:\anathema-cache\lexar-split.log.
$ErrorActionPreference = 'Stop'
$log = 'D:\anathema-cache\lexar-split.log'
$target = 250GB

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    if (Test-Path $log) { Remove-Item $log }
    try {
        $p = Start-Process powershell -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"") -Wait -PassThru -WindowStyle Hidden
    } catch {
        Write-Error 'elevation was declined or failed'
        exit 2
    }
    if (Test-Path $log) { Get-Content $log } else { 'the elevated run left no log' }
    exit $p.ExitCode
}

$body = {
    # the disk, by identity
    $disks = @(Get-Disk | Where-Object { $_.FriendlyName -eq 'Lexar SSD NM710 500GB' -and $_.BusType -eq 'NVMe' -and $_.PartitionStyle -eq 'GPT' -and -not $_.IsBoot -and -not $_.IsSystem })
    if ($disks.Count -ne 1) { throw "expected one Lexar NM710 (GPT, not the boot disk), found $($disks.Count)" }
    $disk = $disks[0]
    $parts = @(Get-Partition -DiskNumber $disk.Number)
    if ($parts.Count -ne 1 -or $parts[0].DriveLetter -ne 'D') { throw "expected D: as the only partition on disk $($disk.Number), found $($parts.Count) partition(s)" }
    $d = $parts[0]
    "disk $($disk.Number): $($disk.FriendlyName), D: is partition $($d.PartitionNumber), $([math]::Round($d.Size/1GB,1)) GB"

    $sup = Get-PartitionSupportedSize -DiskNumber $disk.Number -PartitionNumber $d.PartitionNumber
    "D: can shrink to $([math]::Round($sup.SizeMin/1GB,1)) GB at the least"
    if ($sup.SizeMin -gt $target) { throw "D: cannot shrink to 250 GB (unmovable files); nothing was changed" }
    $used = (Get-Volume -DriveLetter D).Size - (Get-Volume -DriveLetter D).SizeRemaining
    if ($used -gt $target - 10GB) { throw "D: holds $([math]::Round($used/1GB,1)) GB, too close to 250 GB; nothing was changed" }

    Resize-Partition -DiskNumber $disk.Number -PartitionNumber $d.PartitionNumber -Size $target
    "D: shrunk to $([math]::Round((Get-Partition -DiskNumber $disk.Number -PartitionNumber $d.PartitionNumber).Size/1GB,1)) GB"

    # EFI partition: made as basic data so Windows formats it, then given the EFI type
    $efi = New-Partition -DiskNumber $disk.Number -Size 300MB
    Format-Volume -Partition $efi -FileSystem FAT32 -NewFileSystemLabel 'EFI' -Confirm:$false | Out-Null
    try {
        Set-Partition -DiskNumber $disk.Number -PartitionNumber $efi.PartitionNumber -GptType '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}'
    } catch {
        "Set-Partition could not set the EFI type ($_); using diskpart"
        $dp = "select disk $($disk.Number)`r`nselect partition $($efi.PartitionNumber)`r`nset id=c12a7328-f81f-11d2-ba4b-00a0c93ec93b override`r`nexit`r`n"
        $f = Join-Path $env:TEMP 'lexar-efi.txt'
        Set-Content -Encoding ascii $f $dp
        diskpart /s $f | Out-String
        Remove-Item $f
    }
    "EFI partition: partition $($efi.PartitionNumber), 300 MB, FAT32"

    # the rest: exFAT placeholder for macOS, no drive letter
    $mac = New-Partition -DiskNumber $disk.Number -UseMaximumSize
    Format-Volume -Partition $mac -FileSystem exFAT -NewFileSystemLabel 'MACOS' -Confirm:$false | Out-Null
    "MACOS placeholder: partition $($mac.PartitionNumber), $([math]::Round($mac.Size/1GB,1)) GB, exFAT"

    Get-Partition -DiskNumber $disk.Number | Select-Object PartitionNumber, DriveLetter, GptType, @{n='SizeGB';e={[math]::Round($_.Size/1GB,2)}} | Format-Table -AutoSize | Out-String
}

$code = 0
try { & $body 2>&1 | Tee-Object -FilePath $log }
catch { "ERROR: $_" | Tee-Object -FilePath $log -Append; $code = 1 }
exit $code
