# GitHubのReleaseに置いた物を相手に、前の版から更新して確かめる。GitHubの試験機で流す。
#   update-live.ps1 -By <更新の道> -Old <前の版の一式> -New <Releaseのzipを展開した物> -Out <結果のフォルダ> [-List <一覧> -Table <更新の表>]
#   dialog   設定ウィンドウを開くと出る確認のウィンドウで、Enterを押す
#   updater  前の版の tuinazookey-update.exe
# プレリリースは前の版からは見えない。-List と -Table は、公開する前にそこから落とせるかを試す時に渡す。
param([Parameter(Mandatory)][ValidateSet('dialog', 'updater')][string]$By, [Parameter(Mandatory)][string]$Old, [Parameter(Mandatory)][string]$New, [Parameter(Mandatory)][string]$Out, [string]$List, [string]$Table)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw '普段使いのPCの版を入れ替えてしまうので、試験機でだけ動かす' }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$tmp = "$Out.tmp"
New-Item -ItemType Directory -Force $tmp | Out-Null
$env:TEMP = $env:TMP = $tmp
$env:TZK_DEBUG = '1'
$script:bad = 0
function Say($s) { Write-Host $s; Add-Content "$Out\summary.txt" $s -Encoding utf8 }
function Check($name, $ok) { if ($ok) { Say "OK   $name" } else { Say "NG   $name"; $script:bad++ } }
function Run($exe, $arguments) { $p = Start-Process $exe -ArgumentList $arguments -PassThru; $null = $p.Handle; $p.WaitForExit(); $p.ExitCode }
function Same($a, $b) { (Test-Path $a) -and (Test-Path $b) -and (Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, IntPtr t);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot($name) {
    $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $m = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($m); $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size); $g.Dispose()
    $m.Save("$Out\$name.png"); $m.Dispose()
}

$app = "$env:LOCALAPPDATA\TuinazooKey\app"
$user = "$env:LOCALAPPDATA\TuinazooKey\user"
$g = '{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}'
function Reg($wow) { (Get-ItemProperty "HKCU:\SOFTWARE\Classes\${wow}CLSID\$g\InprocServer32" -ErrorAction SilentlyContinue).'(default)' }

$to = (Get-Item "$New\tuinazookey.dll").VersionInfo.FileVersion -replace '^(\d+\.\d+\.\d+).*', '$1'
Check '前の版を入れる' ((Run "$Old\tuinazookey-setup.exe" '--quiet') -eq 0)
$from = Split-Path (Split-Path (Reg '')) -Leaf
Say "  v$from → v$to / $(if ($List) { 'プレリリース' } else { '公開した版' })"
New-Item -ItemType Directory -Force $user | Out-Null
[IO.File]::AppendAllText("$user\user_dict.tsv", "てすとご`t試験語`t名詞`n")

$t = Get-Date
$titles = New-Object System.Collections.Generic.List[string]
$got = @{}
$pressed = $false
if ($By -eq 'dialog') {
    if ($List) { $env:TZK_UPDATE_URL = $List }
    $null = Start-Process "$app\$from\tuinazookey-host.exe" -ArgumentList '--prefs' -WorkingDirectory $app -PassThru
    $end = 'TuinazooKey'
} else {
    if ($Table) { $env:TZK_UPDATE_URL = $Table }
    $null = Start-Process "$app\$from\tuinazookey-update.exe" -ArgumentList '--yes' -PassThru
    $end = 'インストール完了'
}
$done = $false
for ($i = 0; $i -lt 1500 -and -not $done; $i++) {
    Start-Sleep -Milliseconds 200
    # 落としている物の大きさ。変わったファイルだけなら .part か part.zip
    Get-ChildItem "$app\*.part", "$app\*.zip", "$app\download\*\*.zip" -ErrorAction SilentlyContinue | ForEach-Object { if ($_.Length -gt $got[$_.Name]) { $got[$_.Name] = $_.Length } }
    if ($By -eq 'dialog' -and -not $pressed) {
        $h = [Win]::FindWindowW('TuinazooKeyUpdateDialog', [IntPtr]::Zero)
        if ($h -ne [IntPtr]::Zero) {
            $wait = ((Get-Date) - $t).TotalSeconds
            Start-Sleep 1
            Shot 'dialog'
            $null = [Win]::PostMessageW($h, 0x100, [IntPtr]13, [IntPtr]0)
            $pressed = $true
        }
    }
    foreach ($p in @(Get-Process tuinazookey-setup, tuinazookey-update -ErrorAction SilentlyContinue)) {
        $w = $p.MainWindowTitle
        if ($w -and -not $titles.Contains($w)) { $titles.Add($w) }
        if ($w -eq $end) { Shot 'end'; $null = $p.CloseMainWindow(); $null = $p.WaitForExit(20000); $done = $true }
        if ($w -match 'できません') { Shot 'failed'; $null = $p.CloseMainWindow() }
    }
}
$env:TZK_UPDATE_URL = $null
if (-not $done) { Shot 'timeout' }
Say "  更新: $([int]((Get-Date) - $t).TotalSeconds)秒 / 出た画面: $($titles -join ' → ')"
foreach ($k in $got.Keys) { Say "  落とした物: $k $([Math]::Round($got[$k] / 1MB, 1))MB" }
if ($By -eq 'dialog') {
    Check '設定を開くと更新の確認が出る' $pressed
    Say "  確認が出るまで: $([int]$wait)秒"
    # 0.2.7までは20秒おきの見回りまで出ず、その前に設定を閉じると出なかった
    if ([version]$from -ge [version]'0.2.8') { Check '確認がすぐに出る' ($pressed -and $wait -lt 15) }
}
Check '更新が終わる' $done
if ([version]$from -ge [version]'0.2.5') { Check '変わったファイルだけを落とす' ($got.Count -eq 1 -and "$($got.Keys)" -match 'part') }
Check '64bitの登録が今の版' ((Reg '') -eq "$app\$to\tuinazookey.dll")
Check '32bitの登録が今の版' ((Reg 'WOW6432Node\') -eq "$app\$to\x86\tuinazookey.dll")
Check 'アプリの一覧の版' ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TuinazooKey').DisplayVersion -eq $to)
$all = @(Get-ChildItem $New -Recurse -File)
$diff = @($all | Where-Object { -not (Same $_.FullName ("$app\$to" + $_.FullName.Substring($New.Length))) })
$diff | ForEach-Object { Say "  違う: $($_.Name)" }
Check "一式の$($all.Count)個が、Releaseのzipと同じ" ($all.Count -gt 0 -and $diff.Count -eq 0)
Check '登録した単語が残る' ((Get-Content "$user\user_dict.tsv" -Raw -Encoding utf8) -match '試験語')
Copy-Item "$tmp\tuinazookey*.log" $Out -ErrorAction SilentlyContinue
Get-Content "$Out\tuinazookey.log" -Encoding utf8 -ErrorAction SilentlyContinue | Where-Object { $_ -match 'update:' } | ForEach-Object { Say "  $_" }
Say "落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
