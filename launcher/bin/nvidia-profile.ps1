# GIMZZY - SPDX-License-Identifier: GPL-3.0-or-later
# Sets the NVIDIA driver setting 0x001abc0f = 0x40000000 for the program (lnx.exe) through the driver's own
# library (nvapi64.dll), in a profile "GIMZZY". If the program is already in another profile, the setting is
# changed there and the old value is kept in nvidia-profile-backup.txt. The driver goes by the file name, which
# was larp.exe in older packages: lnx.exe is put into the profile that holds larp.exe, if there is one, so that
# everything set there goes on. larp.exe stays in it. Where only larp.exe is in this folder, it is the program.
#   -Status  only reads: exit 0 if set (or no NVIDIA driver), 1 if not
#   -Remove  puts the old value back
param([switch]$Status, [switch]$Remove)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path (Join-Path $env:SystemRoot 'System32\nvapi64.dll'))) {
    if (-not $Status) { Write-Host 'no NVIDIA driver: nothing to do' }
    exit 0
}

Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class Drs {
    [DllImport("nvapi64.dll", CallingConvention = CallingConvention.Cdecl)]
    static extern IntPtr nvapi_QueryInterface(uint id);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int F0();
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FOut(out IntPtr a);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int F1(IntPtr a);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int F2(IntPtr a, IntPtr b);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FFind(IntPtr s, IntPtr name, out IntPtr profile);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FNew(IntPtr s, IntPtr info, out IntPtr profile);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int F3(IntPtr s, IntPtr p, IntPtr data);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FGet(IntPtr s, IntPtr p, uint id, IntPtr data);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FApp(IntPtr s, IntPtr name, out IntPtr profile, IntPtr app);

    static T Get<T>(uint id) {
        IntPtr p = nvapi_QueryInterface(id);
        if (p == IntPtr.Zero) throw new Exception("this driver lacks function 0x" + id.ToString("X8"));
        return (T)(object)Marshal.GetDelegateForFunctionPointer(p, typeof(T));
    }
    static void Check(int r, string what) { if (r != 0) throw new Exception(what + " failed, NVAPI status " + r + (r == -137 ? " (run as administrator)" : "")); }
    static IntPtr Block(int size) { IntPtr p = Marshal.AllocHGlobal(size); Marshal.Copy(new byte[size], 0, p, size); return p; }
    static void Text(IntPtr p, int at, string s) { byte[] b = Encoding.Unicode.GetBytes(s); Marshal.Copy(b, 0, IntPtr.Add(p, at), b.Length); }
    static IntPtr Name(string s) { IntPtr p = Block(4096); Text(p, 0, s); return p; }

    const int ProfileSize = 4116, AppSize = 12296, SettingSize = 12320;
    static IntPtr session;

    public static void Open() {
        Check(Get<F0>(0x0150E828)(), "starting NVAPI");
        Check(Get<FOut>(0x0694D52E)(out session), "opening the driver settings");
        Check(Get<F1>(0x375DBD6B)(session), "loading the driver settings");
    }
    public static IntPtr Find(string profile) {
        IntPtr h; int r = Get<FFind>(0x7E4A9A0B)(session, Name(profile), out h);
        return r == 0 ? h : IntPtr.Zero;
    }
    public static IntPtr Create(string profile) {
        IntPtr info = Block(ProfileSize); Marshal.WriteInt32(info, ProfileSize | 0x10000); Text(info, 4, profile);
        IntPtr h; Check(Get<FNew>(0xCC176068)(session, info, out h), "creating the profile"); return h;
    }
    // The name of the profile that already holds this program, or null.
    public static IntPtr Owner(string exe) {
        IntPtr app = Block(AppSize); Marshal.WriteInt32(app, AppSize | 0x10000);
        IntPtr h; int r = Get<FApp>(0xEEE566B2)(session, Name(exe), out h, app);
        return r == 0 ? h : IntPtr.Zero;
    }
    public static string NameOf(IntPtr profile) {
        IntPtr info = Block(ProfileSize); Marshal.WriteInt32(info, ProfileSize | 0x10000);
        Check(Get<F3>(0x61CD6FD6)(session, profile, info), "reading a profile's name");
        return Marshal.PtrToStringUni(IntPtr.Add(info, 4));
    }
    public static void AddApp(IntPtr profile, string exe) {
        IntPtr app = Block(AppSize); Marshal.WriteInt32(app, AppSize | 0x10000); Text(app, 8, exe); Text(app, 4104, exe);
        Check(Get<F3>(0x4347A9DE)(session, profile, app), "adding " + exe);
    }
    public static void Set(IntPtr profile, uint id, uint value) {
        IntPtr s = Block(SettingSize); Marshal.WriteInt32(s, SettingSize | 0x10000);
        Marshal.WriteInt32(s, 4100, (int)id); Marshal.WriteInt32(s, 8220, (int)value);
        Check(Get<F3>(0x577DD202)(session, profile, s), "writing the setting");
    }
    public static uint Read(IntPtr profile, uint id) {
        IntPtr s = Block(SettingSize); Marshal.WriteInt32(s, SettingSize | 0x10000);
        Check(Get<FGet>(0x73BF8338)(session, profile, id, s), "reading the setting back");
        return (uint)Marshal.ReadInt32(s, 8220);
    }
    // The value the profile itself sets, or null if it sets none.
    public static uint? Own(IntPtr profile, uint id) {
        IntPtr s = Block(SettingSize); Marshal.WriteInt32(s, SettingSize | 0x10000);
        int r = Get<FGet>(0x73BF8338)(session, profile, id, s);
        if (r == -160) return null;
        Check(r, "reading the setting");
        if (Marshal.ReadInt32(s, 4108) != 0) return null;
        return (uint)Marshal.ReadInt32(s, 8220);
    }
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int FDrop(IntPtr s, IntPtr p, uint id);
    public static void Drop(IntPtr profile, uint id) { Check(Get<FDrop>(0xE4A26362)(session, profile, id), "removing the setting"); }
    public static void Delete(IntPtr profile) { Check(Get<F2>(0x17093206)(session, profile), "deleting the profile"); }
    public static void Save() { Check(Get<F1>(0xFCBC7E14)(session), "saving"); }
    public static void Close() { if (session != IntPtr.Zero) Get<F1>(0xDAD9CFF8)(session); }
}
'@

$name = 'GIMZZY'
$exe = 'lnx.exe'
$older = 'larp.exe'
if (-not (Test-Path -LiteralPath (Join-Path $PSScriptRoot $exe)) -and (Test-Path -LiteralPath (Join-Path $PSScriptRoot $older))) { $exe = $older }
$id = [uint32]0x001abc0f
$value = [uint32]0x40000000
$backup = Join-Path (Split-Path -Parent $PSScriptRoot) 'nvidia-profile-backup.txt'
$code = 0
try {
    [Drs]::Open()
    $cnf = [Drs]::Find($name)
    $owner = [Drs]::Owner($exe)
    $in = if ($owner -ne [IntPtr]::Zero) { [Drs]::NameOf($owner) }
    if ($Status) {
        # One line saying why, for the launcher to show (and a player to send).
        if (-not $in) { $code = 1; Write-Output "no NVIDIA profile holds $exe yet" }
        else {
            $have = [Drs]::Own($owner, $id)
            if ($null -eq $have) { $code = 1; Write-Output ("profile '{0}' holds {2} but does not set 0x{1:x8}" -f $in, $id, $exe) }
            elseif ($have -lt $value) { $code = 1; Write-Output ("profile '{0}' sets 0x{1:x8} = 0x{2:x8}, below the 0x{3:x8} the game needs" -f $in, $id, $have, $value) }
            else { Write-Output ("set: 0x{0:x8} = 0x{1:x8} in profile '{2}'" -f $id, $have, $in) }
        }
    }
    elseif ($Remove) {
        if (-not (Test-Path $backup)) { Write-Host "no ${backup}: nothing to put back" }
        else {
            $profileName, $old, $made = (Get-Content $backup -TotalCount 1) -split '\|'
            if ($made -eq 'made') { $m = [Drs]::Find($profileName); if ($m -ne [IntPtr]::Zero) { [Drs]::Delete($m) } }
            else {
                $p = [Drs]::Find($profileName)
                if ($p -eq [IntPtr]::Zero) { throw "the profile '$profileName' is gone" }
                if ($old -ne 'none') { [Drs]::Set($p, $id, [uint32]$old) }
                elseif ($null -ne [Drs]::Own($p, $id)) { [Drs]::Drop($p, $id) }
            }
            [Drs]::Save()
            Remove-Item -LiteralPath $backup
            Write-Host 'put back. Restart the game.'
        }
    }
    else {
        $made = ''
        if ($in) { $target = $owner; $targetName = $in }
        elseif (($before = [Drs]::Owner($older)) -ne [IntPtr]::Zero) { $target = $before; $targetName = [Drs]::NameOf($before) }
        else {
            if ($cnf -eq [IntPtr]::Zero) { $cnf = [Drs]::Create($name); $made = 'made' }
            $target = $cnf; $targetName = $name
        }
        $old = [Drs]::Own($target, $id)
        # A larger heap (as 0x80000000, 2 GB) is left as it is: never made smaller.
        if ($in -and $null -ne $old -and $old -ge $value) { Write-Host ("already set: 0x{0:x8} = 0x{1:x8} in '{2}'" -f $id, $old, $in) -ForegroundColor Green }
        else {
            # The first value found stays the one -Remove puts back.
            if (-not (Test-Path $backup)) {
                $was = if ($null -eq $old) { 'none' } else { '0x{0:x8}' -f $old }
                Set-Content -LiteralPath $backup -Encoding utf8 -Value "$targetName|$was|$made"
                Write-Host "profile '$targetName', old value: $was"
            }
            # A larger heap in the profile of the older name stays, too.
            if ($null -eq $old -or $old -lt $value) { [Drs]::Set($target, $id, $value) }
            if (-not $in) { [Drs]::AddApp($target, $exe) }
            [Drs]::Save()
            # Read back from a fresh session: what the driver really kept.
            [Drs]::Close(); [Drs]::Open()
            $o2 = [Drs]::Owner($exe)
            $got = if ($o2 -ne [IntPtr]::Zero) { [Drs]::Own($o2, $id) }
            if ($o2 -eq [IntPtr]::Zero) { Write-Host "NOT kept: after saving, no profile holds $exe. Something (NVIDIA App 'optimize', antivirus) undid it." -ForegroundColor Red; $code = 3 }
            elseif ($null -eq $got -or $got -lt $value) { Write-Host ("NOT kept: profile '{0}' reads back {1}. Something (NVIDIA App 'optimize', antivirus) undid it." -f [Drs]::NameOf($o2), $(if ($null -eq $got) { 'nothing' } else { '0x{0:x8}' -f $got })) -ForegroundColor Red; $code = 3 }
            else { Write-Host ("saved and checked: 0x{0:x8} = 0x{1:x8} in '{2}'" -f $id, $got, [Drs]::NameOf($o2)) -ForegroundColor Green }
        }
    }
}
catch {
    if ($Status) { Write-Output "could not read the NVIDIA settings: $($_.Exception.Message)" }
    else { Write-Host "NVIDIA profile FAILED: $($_.Exception.Message)" -ForegroundColor Red; Write-Host "Send this line when asking for help. Manual fix: NVIDIA Profile Inspector, profile with $exe, setting 0x001ABC0F = 0x40000000." }
    $code = 2
}
finally { [Drs]::Close() }
exit $code
