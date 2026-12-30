# 設定ウィンドウを開いた時と、常駐の本体からの、更新のお知らせを確かめる。通信はせず、手元に作った一覧を読ませる。
# 設定は画面の外で開き、Windowsの通知は出さずに、出す所までと押した後を見る。
#   update-notice.ps1 -Bin <tuinazookey-host.exe のあるフォルダ>
param([Parameter(Mandatory)][string]$Bin)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path "$Bin\tuinazookey-host.exe").Path
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Note {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, IntPtr t);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, IntPtr t);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    public static IntPtr Of(string c, int pid) {
        for (IntPtr h = IntPtr.Zero; (h = FindWindowExW(IntPtr.Zero, h, c, IntPtr.Zero)) != IntPtr.Zero; ) { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) return h; }
        return IntPtr.Zero;
    }
}
'@
if ([Note]::FindWindowW('TuinazookeyPrefs', [IntPtr]::Zero) -ne [IntPtr]::Zero) { throw '設定ウィンドウが開いている。閉じてから試す' }
$root = Join-Path ([IO.Path]::GetTempPath()) "tzk-notice-$PID"
$script:bad = 0
function Check($name, $ok) { if ($ok) { "OK   $name" } else { "NG   $name"; $script:bad++ } }
# 一覧を渡して設定を開き、確認のウィンドウが出るまでの秒数を返す。出なければ -1。$stop なら、確かめたと書いた所で終える
function Open($name, $list, $limit, [switch]$stop) {
    $d = "$root\$name"
    New-Item -ItemType Directory -Force "$d\user", "$d\snap" | Out-Null
    [IO.File]::WriteAllText("$d\list.json", $list)
    $env:TZK_USER_DIR = "$d\user"; $env:TZK_SNAP_DIR = "$d\snap"; $env:TZK_UPDATE_URL = "$d\list.json"
    try { $p = Start-Process $exe -ArgumentList '--prefs' -PassThru } finally { $env:TZK_USER_DIR = $env:TZK_SNAP_DIR = $env:TZK_UPDATE_URL = $null }
    $null = $p.Handle
    $t = [Diagnostics.Stopwatch]::StartNew(); $at = -1
    while ($t.Elapsed.TotalSeconds -lt $limit -and -not $p.HasExited) {
        if ([Note]::Of('TuinazooKeyUpdateDialog', $p.Id) -ne [IntPtr]::Zero) { $at = $t.Elapsed.TotalSeconds; break }
        if ($stop -and (Stamped $name)) { break }
        Start-Sleep -Milliseconds 50
    }
    Start-Sleep -Milliseconds 300
    if (-not $p.HasExited) { $p.Kill(); $p.WaitForExit() }
    $at
}
# 常駐の本体を起こし、通知のウィンドウが出たら押して、設定に確認が出るかを見る。返すのは「出た」「押したら確認が出た」
function Resident($name, $list, $settings, $limit) {
    $d = "$root\$name"
    New-Item -ItemType Directory -Force "$d\user", "$d\snap" | Out-Null
    [IO.File]::WriteAllText("$d\list.json", $list)
    if ($settings) { [IO.File]::WriteAllText("$d\user\settings.tsv", $settings) }
    $env:TZK_USER_DIR = "$d\user"; $env:TZK_SNAP_DIR = "$d\snap"; $env:TZK_UPDATE_URL = "$d\list.json"
    try { $p = Start-Process $exe -PassThru } finally { $env:TZK_USER_DIR = $env:TZK_SNAP_DIR = $env:TZK_UPDATE_URL = $null }
    $null = $p.Handle
    $t = [Diagnostics.Stopwatch]::StartNew(); $shown = $false; $asked = $false; $prefs = $null; $done = $false
    while ($t.Elapsed.TotalSeconds -lt $limit -and -not $p.HasExited -and -not $asked) {
        if (-not $shown) {
            # 確かめ終えても通知が出なければ、待たずに終える
            if (Wrote $name 'update_notice_check') { if ($done) { break }; $done = $true; Start-Sleep 1 }
            $h = [Note]::Of('TuinazooKeyUpdateNotice', $p.Id)
            # 通知を押した時にWindowsから届く知らせ (NIN_BALLOONUSERCLICK)
            if ($h -ne [IntPtr]::Zero) { $shown = $true; $null = [Note]::PostMessageW($h, 0x802A, [IntPtr]0, [IntPtr]0x405) }
        } elseif (-not $prefs) {
            $prefs = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id) AND Name='tuinazookey-host.exe'"
        } else {
            $asked = [Note]::Of('TuinazooKeyUpdateDialog', $prefs.ProcessId) -ne [IntPtr]::Zero
        }
        Start-Sleep -Milliseconds 100
    }
    if ($prefs) { Stop-Process -Id $prefs.ProcessId -Force -ErrorAction SilentlyContinue }
    if (-not $p.HasExited) { $p.Kill() }
    $p.WaitForExit()
    Start-Sleep -Milliseconds 300
    $shown, $asked
}
function Wrote($name, $key) { $f = "$root\$name\user\settings.tsv"; (Test-Path $f) -and ((Get-Content $f -Raw) -match "(?m)^$key\t\d") }
function Stamped($name) { Wrote $name 'last_update_check' }
$new = '[{"tag_name":"v99.0.0-win","draft":false,"prerelease":false,"html_url":"https://x/p","body":"- 試験の版","assets":[{"name":"tuinazookey-v99.0.0-win64.zip","size":5,"digest":"sha256:AA","browser_download_url":"https://x/a"}]}]'
try {
    $s = Open 'new' $new 30
    "  お知らせまで $([Math]::Round($s, 1))秒"
    Check '設定を開くとすぐにお知らせが出る' ($s -ge 0 -and $s -lt 15)
    Check '見せたら、その日は確かめた事にする' (Stamped 'new')
    $null = Open 'old' ($new -replace '99\.0\.0', '0.0.1') 30 -stop
    Check '最新版なら、その日は確かめた事にする' (Stamped 'old')
    $null = Open 'broken' '<html>403</html>' 10
    Check '確かめられなかった日は、次に開いた時にまた確かめる' (-not (Stamped 'broken'))
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $r = Resident 'host-new' $new "last_update_check`t$now`n" 30
    Check '設定を開いていなくても、常駐の本体が通知で知らせる' $r[0]
    Check '通知を押すと設定が開き、更新の確認が出る' $r[1]
    $r = Resident 'host-old' ($new -replace '99\.0\.0', '0.0.1') $null 30
    Check '最新版なら通知しない' (-not $r[0] -and (Wrote 'host-old' 'update_notice_check'))
    $r = Resident 'host-seen' $new "update_notice_version`t99.0.0`nupdate_notice_at`t$($now - 86400)`n" 30
    Check '同じ版は次の日に繰り返さない' (-not $r[0] -and (Wrote 'host-seen' 'update_notice_check'))
    $r = Resident 'host-off' $new "update_notice`t0`n" 8
    Check '設定で切っていれば通知しない' (-not $r[0])
} finally { Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue }
"落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
