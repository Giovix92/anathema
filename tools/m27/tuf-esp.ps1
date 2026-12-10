# Reads or changes files on the TUF stick's EFI partition.
#   -Diag    root-wait diagnosis: \anathema\xstop resets right after "Still waiting for root device" and the
#            service-plane dump (io=0x1000 in xargs.txt), so the next boot saves the whole kernel log
#   -Normal  back to the normal boot args, no xstop
#   -Loader  copy the loader from D:\anathema-cache\xcp-m27\BOOTX64.EFI to \EFI\BOOT\BOOTX64.EFI
#            (-LoaderFile F takes D:\anathema-cache\F instead, e.g. tahoe\esp\BOOTX64.EFI)
#   -Timed N warm reset N seconds after the kernel starts (\anathema\xstop T token, report mode), so a run that
#            hangs without panicking still leaves its kernel log for -Get; -Timed 0 removes it
#   -ArgsFile F  copy D:\anathema-cache\F to \anathema\xargs.txt (another set of boot args)
#   -Kc F    copy D:\anathema-cache\F to \anathema\xkc.bin (another kext collection), checked by hash
#   -Fixes off|on  off: put \anathema\xnousbhandoff and \anathema\xkeepiommu on the stick, so the loader skips the
#            xhci handoff and leaves the amd iommu on (to test whether they are needed); on: remove them
#   -BoardId ID [-Model M]  write "ID M" to \anathema\xboardid: a supported Mac's board-id and model, which the
#            loader puts on the device tree root and into a copy of the SMBIOS tables, for the macOS installer's
#            compatibility check (e.g. -BoardId Mac-E1008331FDC96864 -Model MacBookPro16,1); -BoardId off removes it
#   -Put F[,F2,...]  copy D:\anathema-cache\F (and F2, ...) into \anathema, e.g. -Put dump.sh (the Recovery
#            diagnostics script) or -Put tahoe\esp\xcp3.bin,tahoe\esp\xdsmos.bin (what a Tahoe install needs)
#   -Fix     for a Tahoe already installed by tahoe-install.sh: put tahoe-fix.sh in \anathema, keep the installed
#            system's boot args as xargs-tahoe.txt and boot Recovery next (xargs-recovery.txt); tahoe-fix.sh, run
#            from the Recovery Terminal, changes the installed volume and points the stick back at it
#   -Get     copy report.txt, kernel-prev.log, boot.log and the Recovery Terminal dumps (dmesg.txt, ioreg.txt, hid.txt) to D:\anathema-cache\tuf-report\<time>
# Usage: powershell -ExecutionPolicy Bypass -File D:\anathema-cache\tuf-esp.ps1 -Get
# It needs administrator rights. Started from a normal PowerShell it asks for them (UAC), waits for the elevated
# copy and prints its output; that output is also kept in D:\anathema-cache\tuf-esp-last.log.
param([switch]$Diag, [switch]$Normal, [switch]$Get, [switch]$Fix, [switch]$Loader, [int]$Timed = -1, [string]$ArgsFile = '', [string]$Kc = '', [ValidateSet('', 'off', 'on')][string]$Fixes = '', [string]$BoardId = '', [string]$Model = '', [string]$Put = '', [string]$LoaderFile = 'xcp-m27\BOOTX64.EFI')
$ErrorActionPreference = 'Stop'
$cache = 'D:\anathema-cache'
$log = "$cache\tuf-esp-last.log"

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"") + @($PSBoundParameters.GetEnumerator() | ForEach-Object { if ($_.Value -is [switch]) { "-$($_.Key)" } else { "-$($_.Key)"; "$($_.Value)" } })
    if (Test-Path $log) { Remove-Item $log }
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
    # the stick, matched by identity (as in write-tuf-stick.ps1), and its EFI partition
    $disks = @(Get-Disk | Where-Object {
        $_.BusType -eq 'USB' -and $_.FriendlyName -eq 'General UDisk' -and
        $_.UniqueId -like 'USBSTOR\DISK&VEN_GENERAL&PROD_UDISK*' -and
        $_.Size -gt 14GB -and $_.Size -lt 16GB -and -not $_.IsBoot -and -not $_.IsSystem })
    if ($disks.Count -ne 1) { throw "expected exactly one General UDisk USB stick (14-16 GB), found $($disks.Count)" }
    $part = Get-Partition -DiskNumber $disks[0].Number | Where-Object GptType -eq '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}'
    if (@($part).Count -ne 1) { throw 'no single EFI partition on the stick' }

    # give it a drive letter for the duration, then take it away again
    Add-PartitionAccessPath -DiskNumber $part.DiskNumber -PartitionNumber $part.PartitionNumber -AssignDriveLetter
    $letter = (Get-Partition -DiskNumber $part.DiskNumber -PartitionNumber $part.PartitionNumber).DriveLetter
    if (-not $letter -or $letter -eq [char]0) { throw 'could not give the EFI partition a drive letter' }
    $a = "${letter}:\anathema"
    try {
        "EFI partition at ${letter}:"
        if ($Get) {
            $out = Join-Path $cache ('tuf-report\' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
            New-Item -ItemType Directory -Force $out | Out-Null
            foreach ($f in 'report.txt', 'kernel-prev.log', 'boot.log', 'xargs.txt', 'xstop', 'xboardid') {
                if (Test-Path "$a\$f") { Copy-Item "$a\$f" $out; "copied $f" } else { "no $f" }
            }
            # whatever was saved from the Recovery Terminal (dmesg.txt, ioreg.txt, ping.txt, install.log, ...)
            Get-ChildItem $a -File | Where-Object { $_.Extension -in '.txt', '.log' -and $_.Name -notin 'report.txt', 'kernel-prev.log', 'boot.log', 'xargs.txt' } |
                ForEach-Object { Copy-Item $_.FullName $out; "copied $($_.Name) ($($_.Length) bytes)" }
            "saved in $out"
        }
        if ($Diag) {
            Copy-Item "$cache\xstop-rootwait.txt" "$a\xstop" -Force
            Copy-Item "$cache\xa-tuf-diag.txt" "$a\xargs.txt" -Force
            if (-not (Test-Path "$a\xreport")) { New-Item -ItemType File "$a\xreport" | Out-Null }
            'diag mode on: xstop + io=0x1000'
        }
        if ($Loader) {
            $src = Join-Path $cache $LoaderFile; $dst = "${letter}:\EFI\BOOT\BOOTX64.EFI"
            Copy-Item $src $dst -Force
            if ((Get-FileHash $src).Hash -ne (Get-FileHash $dst).Hash) { throw 'the loader on the stick does not match the new one' }
            "loader updated ($((Get-Item $dst).Length) bytes, sha256 $((Get-FileHash $dst).Hash.Substring(0, 16).ToLower()))"
        }
        if ($Normal) {
            if (Test-Path "$a\xstop") { Remove-Item "$a\xstop" }
            Copy-Item "$cache\xa-tuf.txt" "$a\xargs.txt" -Force
            'normal boot args, no xstop'
        }
        if ($ArgsFile) {
            Copy-Item (Join-Path $cache $ArgsFile) "$a\xargs.txt" -Force
            "boot args from ${ArgsFile}: $(Get-Content "$a\xargs.txt")"
        }
        if ($Kc) {
            $src = Join-Path $cache $Kc; $dst = "$a\xkc.bin"
            Copy-Item $src $dst -Force
            if ((Get-FileHash $src).Hash -ne (Get-FileHash $dst).Hash) { throw 'the kext collection on the stick does not match' }
            "kext collection from ${Kc} ($((Get-Item $dst).Length) bytes, sha256 $((Get-FileHash $dst).Hash.Substring(0, 16).ToLower()))"
        }
        if ($Fixes -eq 'off') {
            foreach ($f in 'xnousbhandoff', 'xkeepiommu') { if (-not (Test-Path "$a\$f")) { New-Item -ItemType File "$a\$f" | Out-Null } }
            'xhci handoff and iommu shutdown off (xnousbhandoff, xkeepiommu)'
        } elseif ($Fixes -eq 'on') {
            foreach ($f in 'xnousbhandoff', 'xkeepiommu') { if (Test-Path "$a\$f") { Remove-Item "$a\$f" } }
            'xhci handoff and iommu shutdown on'
        }
        foreach ($one in @($Put -split ',' | Where-Object { $_ })) {
            $src = Join-Path $cache $one; $dst = Join-Path $a (Split-Path $one -Leaf)
            Copy-Item $src $dst -Force
            if ((Get-FileHash $src).Hash -ne (Get-FileHash $dst).Hash) { throw "$one on the stick does not match" }
            "put $one ($((Get-Item $dst).Length) bytes)"
        }
        if ($Fix) {
            if (-not (Test-Path "$a\xargs-recovery.txt")) { throw 'no xargs-recovery.txt: tahoe-install.sh has not set this stick up for an installed Tahoe' }
            $rec = (Get-Content -Raw "$a\xargs-recovery.txt").Trim()
            $cur = (Get-Content -Raw "$a\xargs.txt").Trim()
            if ($cur -ne $rec) { Set-Content -NoNewline -Encoding ascii "$a\xargs-tahoe.txt" $cur }
            if (-not (Test-Path "$a\xargs-tahoe.txt")) { throw 'the stick already boots Recovery and there is no xargs-tahoe.txt' }
            $src = Join-Path $PSScriptRoot 'tahoe-fix.sh'
            if (-not (Test-Path $src)) { $src = Join-Path $cache 'tahoe-fix.sh' }
            $text = [IO.File]::ReadAllText($src) -replace "`r", ''
            [IO.File]::WriteAllText("$a\tahoe-fix.sh", $text, (New-Object Text.UTF8Encoding $false))
            Set-Content -NoNewline -Encoding ascii "$a\xargs.txt" $rec
            "installed system's boot args kept in xargs-tahoe.txt: $(Get-Content "$a\xargs-tahoe.txt")"
            "next boot is Recovery: $rec"
            "put tahoe-fix.sh ($((Get-Item "$a\tahoe-fix.sh").Length) bytes)"
        }
        if ($BoardId -eq 'off') {
            if (Test-Path "$a\xboardid") { Remove-Item "$a\xboardid" }
            'board-id off'
        } elseif ($BoardId) {
            if ($BoardId -notmatch '^[\x21-\x7e]{1,64}$') { throw "not a board id: $BoardId" }
            if ($Model -and $Model -notmatch '^[\x21-\x7e]{1,64}$') { throw "not a model: $Model" }
            $id = if ($Model) { "$BoardId $Model" } else { $BoardId }
            Set-Content -NoNewline -Encoding ascii "$a\xboardid" $id
            "board-id $id"
        }
        if ($Timed -gt 0) {
            Set-Content -NoNewline -Encoding ascii "$a\xstop" "T$Timed"
            if (-not (Test-Path "$a\xreport")) { New-Item -ItemType File "$a\xreport" | Out-Null }
            "timed warm reset $Timed s after the kernel starts"
        } elseif ($Timed -eq 0) {
            if (Test-Path "$a\xstop") { Remove-Item "$a\xstop" }
            'timed reset off'
        }
        Get-ChildItem $a | Format-Table Name, Length, LastWriteTime -AutoSize | Out-String
    } finally {
        Remove-PartitionAccessPath -DiskNumber $part.DiskNumber -PartitionNumber $part.PartitionNumber -AccessPath "${letter}:\"
    }
}

$code = 0
try { & $body 2>&1 | Tee-Object -FilePath $log }
catch { "ERROR: $_" | Tee-Object -FilePath $log -Append; $code = 1 }
exit $code
