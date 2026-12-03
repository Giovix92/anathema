# Writes D:\anathema-cache\recovery\tuf.img to the "General UDisk" USB stick and verifies it.
# Run from an elevated PowerShell:  powershell -ExecutionPolicy Bypass -File D:\anathema-cache\write-tuf-stick.ps1
# -DryRun only finds and checks the stick (works without admin). -VerifyOnly skips the write and only compares.
param([switch]$DryRun, [switch]$VerifyOnly)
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

$chunk = 4MB
$buf = New-Object byte[] $chunk
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { throw 'run this from an elevated PowerShell (Run as administrator)' }

$locks = @()
if (-not $VerifyOnly) {
# Removable disks can't be set offline, so lock and dismount every volume on the stick instead
# (as Rufus does). The handles stay open until the write is done, so Windows can't remount them.
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using Microsoft.Win32.SafeHandles;
public static class Vol {
    [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
    static extern SafeFileHandle CreateFile(string n, uint a, uint s, IntPtr sa, uint c, uint f, IntPtr t);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint code, IntPtr i, uint il, IntPtr o, uint ol, out uint r, IntPtr ov);
    public static SafeFileHandle LockAndDismount(string path) {
        var h = CreateFile(path, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (h.IsInvalid) throw new Exception("open " + path + " failed: " + Marshal.GetLastWin32Error());
        uint r;
        bool locked = false;
        for (int i = 0; i < 20 && !locked; i++) { locked = DeviceIoControl(h, 0x90018, IntPtr.Zero, 0, IntPtr.Zero, 0, out r, IntPtr.Zero); if (!locked) System.Threading.Thread.Sleep(250); }
        if (!locked) throw new Exception("lock " + path + " failed (a program is using it?): " + Marshal.GetLastWin32Error());
        if (!DeviceIoControl(h, 0x90020, IntPtr.Zero, 0, IntPtr.Zero, 0, out r, IntPtr.Zero))
            throw new Exception("dismount " + path + " failed: " + Marshal.GetLastWin32Error());
        return h;
    }
}
'@
Set-Disk -Number $d.Number -IsReadOnly $false
foreach ($p in @(Get-Partition -DiskNumber $d.Number -ErrorAction SilentlyContinue)) {
    foreach ($ap in @($p.AccessPaths | Where-Object { $_ -like '\\?\Volume{*' })) {
        $vp = $ap.TrimEnd('\')
        "locking $vp (partition $($p.PartitionNumber))"
        $locks += [Vol]::LockAndDismount($vp)
    }
}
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
'written'
}
'verifying...'

# Read the same number of bytes back and compare hashes.
$sha = [Security.Cryptography.SHA256]::Create()
$want = [BitConverter]::ToString($sha.ComputeHash([IO.File]::OpenRead($img))) -replace '-'
$rd = New-Object IO.FileStream("\\.\PhysicalDrive$($d.Number)", [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite, $chunk)
$sha2 = [Security.Cryptography.SHA256]::Create()
try {
    $left = $len
    while ($left -gt 0) {
        $want_n = [int][math]::Min([long]$chunk, [long]$left)
        $rn = $want_n; if ($rn % 512) { $rn += 512 - ($rn % 512) }
        $got = 0
        while ($got -lt $rn) { $r = $rd.Read($buf, $got, $rn - $got); if ($r -le 0) { break }; $got += $r }
        if ($got -lt $want_n) { throw "short read" }
        [void]$sha2.TransformBlock($buf, 0, $want_n, $null, 0); $left -= $want_n
    }
    [void]$sha2.TransformFinalBlock($buf, 0, 0)
} finally { $rd.Close() }
$got = [BitConverter]::ToString($sha2.Hash) -replace '-'
foreach ($h in $locks) { $h.Close() }   # release the old volumes, then have Windows reread the new partition table
Update-Disk -Number $d.Number -ErrorAction SilentlyContinue
if ($got -ne $want) { throw "verify FAILED: image $want, stick $got" }
"verified: sha256 $want"
'done. Boot the TUF from the stick (F8 / Esc boot menu, Secure Boot off).'
