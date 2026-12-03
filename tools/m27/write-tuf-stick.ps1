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

# Read the stick back and compare it with the image sector by sector. Mismatched sectors are listed
# in verify-diff\ranges.txt, and the stick's copy of the first 8192 of them goes to verify-diff\stick.bin.
Add-Type -TypeDefinition @'
using System; using System.IO; using System.Collections.Generic;
public static class Cmp {
    public static long Run(string img, string disk, long len, string outDir) {
        const int chunk = 4 << 20;
        var a = new byte[chunk]; var b = new byte[chunk];
        var runs = new List<string>(); long bad = 0, runStart = -1, runEnd = -1;
        Directory.CreateDirectory(outDir);
        using (var fi = File.OpenRead(img))
        using (var fd = new FileStream(disk, FileMode.Open, FileAccess.Read, FileShare.ReadWrite, chunk))
        using (var dump = File.Create(Path.Combine(outDir, "stick.bin")))
        using (var dumpImg = File.Create(Path.Combine(outDir, "image.bin"))) {
            for (long off = 0; off < len; off += chunk) {
                int n = (int)Math.Min(chunk, len - off);
                int rn = (n + 511) & ~511;
                Fill(fi, a, n); Fill(fd, b, rn);
                for (int s = 0; s < n; s += 512) {
                    int m = Math.Min(512, n - s); bool same = true;
                    for (int k = 0; k < m; k++) if (a[s + k] != b[s + k]) { same = false; break; }
                    if (same) continue;
                    long lba = (off + s) / 512;
                    if (bad < 8192) { dump.Write(b, s, m); dumpImg.Write(a, s, m); }
                    bad++;
                    if (lba == runEnd + 1) runEnd = lba;
                    else { if (runStart >= 0) runs.Add(runStart + "-" + runEnd); runStart = runEnd = lba; }
                }
            }
        }
        if (runStart >= 0) runs.Add(runStart + "-" + runEnd);
        File.WriteAllLines(Path.Combine(outDir, "ranges.txt"), runs);
        return bad;
    }
    static void Fill(Stream s, byte[] buf, int n) {
        int got = 0;
        while (got < n) { int r = s.Read(buf, got, n - got); if (r <= 0) throw new Exception("short read at " + s.Position); got += r; }
    }
}
'@
$diff = 'D:\anathema-cache\verify-diff'
$bad = [Cmp]::Run($img, "\\.\PhysicalDrive$($d.Number)", $len, $diff)
foreach ($h in $locks) { $h.Close() }   # release the old volumes, then have Windows reread the new partition table
Update-Disk -Number $d.Number -ErrorAction SilentlyContinue
$r = @(Get-Content "$diff\ranges.txt")
# Windows rewrites the GPT for the whole stick when the image's backup GPT isn't at the disk's end:
# it updates the primary header (LBA 1) and moves the backup to the last sectors. Those sectors
# (LBA 1 and the image's old backup area past its LastUsableLBA) may differ; nothing else may.
$fh = [IO.File]::OpenRead($img); $hdr = New-Object byte[] 1024; [void]$fh.Read($hdr, 0, 1024); $fh.Close()
$imgLast = [BitConverter]::ToUInt64($hdr, 512 + 48)   # LastUsableLBA in the image's GPT header
$other = @($r | Where-Object { $lo, $hi = @($_ -split '-' | ForEach-Object { [long]$_ }); -not (($lo -eq 1 -and $hi -eq 1) -or $lo -gt $imgLast) })
if ($bad -ne 0 -and $other.Count -eq 0) {
    "the stick matches tuf.img; only the GPT differs, which Windows extended to the whole stick (LBA $($r -join ', '))"
    $bad = 0
}
if ($bad -ne 0) {
    "verify FAILED: $bad sectors differ in $($r.Count) ranges (LBA): $(($r | Select-Object -First 12) -join ', ')"
    "details in $diff"
    exit 1
}
'verified: the stick matches tuf.img'
'done. Boot the TUF from the stick (F8 / Esc boot menu, Secure Boot off).'
