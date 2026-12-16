# Opens ZeusCode on a folder, waits, saves a PNG of its window, and closes only that instance.
# Usage: powershell -ExecutionPolicy Bypass -File script\shot.ps1 -Out C:\path\shot.png [-Folder C:\some\project] [-Wait 6] [-Keys "^l"]
# -Keys: SendKeys text typed into the window once it is up (e.g. "^l" opens the Asistente).
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Folder = "",
    [int]$Wait = 6,
    [string]$Keys = ""
)
$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "..\target\release\zeuscode.exe"
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ZsWin {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[ZsWin]::SetProcessDPIAware() | Out-Null
$argList = @()
if ($Folder -ne "") { $argList += "`"$Folder`"" }
$p = if ($argList.Count -gt 0) { Start-Process $exe -ArgumentList $argList -PassThru } else { Start-Process $exe -PassThru }
try {
    $h = [IntPtr]::Zero
    for ($i = 0; $i -lt 40 -and $h -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 250
        $p.Refresh()
        $h = $p.MainWindowHandle
    }
    if ($h -eq [IntPtr]::Zero) { throw "no window" }
    [ZsWin]::ShowWindow($h, 3) | Out-Null   # maximize
    [ZsWin]::SetForegroundWindow($h) | Out-Null
    if ($Keys -ne "") {
        Start-Sleep -Seconds 2
        Add-Type -AssemblyName System.Windows.Forms
        [ZsWin]::SetForegroundWindow($h) | Out-Null
        [System.Windows.Forms.SendKeys]::SendWait($Keys)
    }
    Start-Sleep -Seconds $Wait
    $r = New-Object ZsWin+RECT
    [ZsWin]::GetWindowRect($h, [ref]$r) | Out-Null
    $w = $r.Right - $r.Left; $hh = $r.Bottom - $r.Top
    $bmp = New-Object System.Drawing.Bitmap $w, $hh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    # PrintWindow with PW_RENDERFULLCONTENT (2) draws this window even when another one covers it.
    $dc = $g.GetHdc()
    $ok = [ZsWin]::PrintWindow($h, $dc, 2)
    $g.ReleaseHdc($dc)
    if (-not $ok) { $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size) }
    $g.Dispose()
    $bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    "saved $Out ($w x $hh)"
}
finally {
    & taskkill /PID $p.Id /T /F | Out-Null
}
