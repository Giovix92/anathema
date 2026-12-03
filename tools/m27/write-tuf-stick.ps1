# Writes D:\anathema-cache\recovery\tuf.img to the "General UDisk" USB stick and verifies it.
# Run from an elevated PowerShell:  powershell -ExecutionPolicy Bypass -File D:\anathema-cache\write-tuf-stick.ps1
# -DryRun only finds and checks the stick (works without admin).
param([switch]$DryRun)
$ErrorActionPreference = 'Stop'
$img = 'D:\anathema-cache\recovery\tuf.img'

# The stick, matched by identity rather than by disk number (numbers can change between boots).
$disks = @(Get-Disk | Where-Object {
    $_.BusType -eq 'USB' -and $_.FriendlyName -eq 'General UDisk' -and
    $_.UniqueId -like 'USBSTOR\DISK&VEN_GENERAL&PROD_UDISK*' -and
    $_.Size -gt 14GB -and $_.Size -lt 16GB -and -not $_.IsBoot -and -not $_.IsSystem })
if ($disks.Count -ne 1) { throw "expected exactly one General UDisk USB stick (14-16 GB), found $($disks.Count)" }
$d = $disks[0]
$len = (Get-Item $img).Length
if ($len -ge $d.Size) { throw "image ($len) does not fit on the stick ($($d.Size))" }
"target: disk $($d.Number) '$($d.FriendlyName)' $([math]::Round($d.Size/1GB,1)) GB, bus $($d.BusType)"
"image:  $img, $len bytes"
if ($DryRun) { 'dry run: nothing written'; return }

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { throw 'run this from an elevated PowerShell (Run as administrator)' }

# Take the stick offline so Windows lets go of its volumes, then write the raw image.
Set-Disk -Number $d.Number -IsReadOnly $false
Set-Disk -Number $d.Number -IsOffline $true
$chunk = 4MB
$buf = New-Object byte[] $chunk
$src = [IO.File]::OpenRead($img)
$dst = New-Object IO.FileStream("\\.\PhysicalDrive$($d.Number)", [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::ReadWrite, $chunk, [IO.FileOptions]::WriteThrough)
try {
    $done = 0
    while (($n = $src.Read($buf, 0, $chunk)) -gt 0) {
        if ($n % 512) { $n += 512 - ($n % 512) }   # raw disk writes must be whole sectors
        $dst.Write($buf, 0, $n); $done += $n
        Write-Progress -Activity 'writing tuf.img' -PercentComplete ([int](100 * $done / $len))
    }
    $dst.Flush()
} finally { $src.Close(); $dst.Close() }
'written, verifying...'

# Read the same number of bytes back and compare hashes.
$sha = [Security.Cryptography.SHA256]::Create()
$want = [BitConverter]::ToString($sha.ComputeHash([IO.File]::OpenRead($img))) -replace '-'
$rd = New-Object IO.FileStream("\\.\PhysicalDrive$($d.Number)", [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite, $chunk)
$sha2 = [Security.Cryptography.SHA256]::Create()
try {
    $left = $len
    while ($left -gt 0) {
        $want_n = [int][math]::Min($chunk, $left)
        $rn = $want_n; if ($rn % 512) { $rn += 512 - ($rn % 512) }
        $got = $rd.Read($buf, 0, $rn)
        if ($got -lt $want_n) { throw "short read" }
        [void]$sha2.TransformBlock($buf, 0, $want_n, $null, 0); $left -= $want_n
    }
    [void]$sha2.TransformFinalBlock($buf, 0, 0)
} finally { $rd.Close() }
$got = [BitConverter]::ToString($sha2.Hash) -replace '-'
Set-Disk -Number $d.Number -IsOffline $false
if ($got -ne $want) { throw "verify FAILED: image $want, stick $got" }
"verified: sha256 $want"
'done. Boot the TUF from the stick (F8 / Esc boot menu, Secure Boot off).'
