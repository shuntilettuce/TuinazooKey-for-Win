# 前の版 (0.2.4) を入れたPCを、前の版の更新プログラムで今の版にして確かめる。
# 更新では前の版の更新プログラムが動くので、今の版のコードの単体試験では分からない。GitHubの試験機で流す。
#   update.ps1 -Old <前の版の一式> -Package <今の版の一式> -Xtask <xtask.exe> -Out <結果のフォルダ>
# アプリを開いたまま更新した時の形にするため、前の版のDLLで打つアプリを、更新の前から後まで開いておく。
param([Parameter(Mandatory)][string]$Old, [Parameter(Mandatory)][string]$Package, [Parameter(Mandatory)][string]$Xtask, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw '普段使いのPCの版を入れ替えてしまうので、試験機でだけ動かす' }
$repo = Split-Path $PSScriptRoot
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$tmp = "$Out.tmp"
New-Item -ItemType Directory -Force $tmp | Out-Null
$env:TEMP = $env:TMP = $tmp
$script:bad = 0
function Say($s) { Write-Host $s; Add-Content "$Out\summary.txt" $s -Encoding utf8 }
function Check($name, $ok) { if ($ok) { Say "OK   $name" } else { Say "NG   $name"; $script:bad++ } }
function Run($exe, $arguments) { $p = Start-Process $exe -ArgumentList $arguments -PassThru; $null = $p.Handle; $p.WaitForExit(); $p.ExitCode }
function Until($sec, $what) { for ($i = 0; $i -lt $sec * 2; $i++) { if (& $what) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
function Same($a, $b) { (Test-Path $a) -and (Test-Path $b) -and (Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash }

$app = "$env:LOCALAPPDATA\TuinazooKey\app"
$user = "$env:LOCALAPPDATA\TuinazooKey\user"
$g = '{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}'
function Reg($root, $wow) { (Get-ItemProperty "${root}:\SOFTWARE\Classes\${wow}CLSID\$g\InprocServer32" -ErrorAction SilentlyContinue).'(default)' }

# 試験機は英語なので、package.ps1と同じく利用者の言語を日本語にしてから入れる
$cmd = 'Set-WinUserLanguageList ja-JP -Force; Set-WinDefaultInputMethodOverride "0411:00000411"'
& powershell.exe -NoProfile -OutputFormat Text -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))) 2>&1 | ForEach-Object { Say "  言語: $_" }

# ---- 前の版を入れて、設定を書く
Check '前の版を入れる' ((Run "$Old\tuinazookey-setup.exe" '--quiet') -eq 0)
$from = Split-Path (Split-Path (Reg 'HKCU' '')) -Leaf
Say "  前の版: $from"
New-Item -ItemType Directory -Force $user | Out-Null
Add-Content "$user\settings.tsv" "maki_sound`t0" -Encoding ascii
$kept = Get-Content "$user\settings.tsv" -Raw

# ---- 更新の表。中身は公開する物と同じ作り方で、置き場所だけを手元のフォルダにする
New-Item -ItemType Directory -Force "$repo\dist" | Out-Null
Copy-Item $Package "$repo\dist\package" -Recurse
$to = (Get-Item "$Package\tuinazookey.dll").VersionInfo.FileVersion -replace '^(\d+\.\d+\.\d+).*', '$1'
$zip = "$repo\dist\tuinazookey-v$to-win64.zip"
Push-Location "$repo\dist\package"
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip *
Pop-Location
$env:TZK_REPO = $repo
& $Xtask manifest "$repo\release-notes\$to-loop.txt" $zip | ForEach-Object { Say "  $_" }
$table = "$tmp\latest.tsv"
$body = [IO.File]::ReadAllText("$repo\dist\upload\latest.tsv") -replace '(?m)^base\t.*$', "base`t$repo\dist"
[IO.File]::WriteAllText($table, $body, (New-Object Text.UTF8Encoding $false))

# ---- 前の版のDLLで打つアプリ。更新と後片付けが済むまで開いておく
Set-Content "$repo\tests\ci-open.txt" @('wait 3000', 'type kyouhaiitenkidesu', 'expect 今日はいい天気です', 'key ENTER', 'clear', 'wait 40000', 'type kyouhaiitenkidesu', 'expect 今日はいい天気です', 'key ENTER', 'clear', 'wait 40000', 'type kyouhaiitenkidesu', 'expect 今日はいい天気です', 'key ENTER') -Encoding utf8
$env:TZK_DLL = "$app\$from\tuinazookey.dll"
$env:TZK_TEST_USER = "$tmp\tzk-test-open"
# 試験機では、見えないデスクトップで入力方式を選べない
$env:TZK_DESKTOP = 'default'
$open = Start-Process $Xtask -ArgumentList 'test-ui ci-open.txt' -PassThru -WindowStyle Hidden -RedirectStandardOutput "$Out\open.log" -RedirectStandardError "$Out\open.log.err"
$null = $open.Handle
$env:TZK_DLL = $env:TZK_TEST_USER = $null
Start-Sleep 12

# ---- 前の版の更新プログラムを動かす。終わりの画面が出たら閉じる
$env:TZK_UPDATE_URL = $table
$t = Get-Date
$up = Start-Process "$app\$from\tuinazookey-update.exe" -ArgumentList '--yes' -PassThru
$null = $up.Handle
$titles = New-Object System.Collections.Generic.List[string]
$done = Until 180 {
    $up.Refresh()
    if ($up.HasExited) { return $true }
    $w = $up.MainWindowTitle
    if ($w -and -not $titles.Contains($w)) { $titles.Add($w) }
    if ($w -match '完了|できません|お使い') { $null = $up.CloseMainWindow() }
    $false
}
if (-not $done) { $up.Kill() }
$env:TZK_UPDATE_URL = $null
Say "  更新: $([int]((Get-Date) - $t).TotalSeconds)秒 / 出た画面: $($titles -join ' → ')"
Check '更新が終わる' ($done -and $titles.Contains('インストール完了'))
Check '開いたままのアプリがまだ動いている' (-not $open.HasExited)
Check '64bitの登録が今の版' ((Reg 'HKCU' '') -eq "$app\$to\tuinazookey.dll")
Check '32bitの登録が今の版' ((Reg 'HKCU' 'WOW6432Node\') -eq "$app\$to\x86\tuinazookey.dll")
Check 'アプリの一覧の版' ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TuinazooKey').DisplayVersion -eq $to)
$diff = @(Get-ChildItem $Package -Recurse -File | Where-Object { -not (Same $_.FullName ("$app\$to" + $_.FullName.Substring($Package.Length))) })
$diff | ForEach-Object { Say "  違う: $($_.Name)" }
Check '一式が全部入っている' ($diff.Count -eq 0)
Check '設定が残る' ((Get-Content "$user\settings.tsv" -Raw) -eq $kept)

# ---- 更新の後に開いたアプリが起動する変換プロセスが、Windowsの登録が指す前の版のフォルダを直す
Say "  Windowsの登録: $(Reg 'HKLM' '')"
Check '直す前は前の版' (-not (Same "$app\$from\tuinazookey.dll" "$Package\tuinazookey.dll"))
$h = Start-Process "$app\$to\tuinazookey-host.exe" -WorkingDirectory $app -PassThru
Check 'Windowsの登録が指すDLLが今の版になる' (Until 60 { (Same "$app\$from\tuinazookey.dll" "$Package\tuinazookey.dll") -and (Same "$app\$from\x86\tuinazookey.dll" "$Package\x86\tuinazookey.dll") })
$names = [IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_ -match 'tuinazookey-.*-(\d+\.\d+\.\d+)$' } | ForEach-Object { $Matches[1] } | Sort-Object -Unique
Say "  答える版: $($names -join ' ')"
Check '前の版のDLLにも答える' ($names -contains $from)

# ---- 開いたままのアプリは、更新と後片付けの後も打てる
Check '開いたままのアプリが終わりまで進む' (Until 150 { $open.HasExited })
Get-Content "$Out\open.log" -Encoding utf8 | Where-Object { $_ -match 'PASS|FAIL|RESULT|timeout' } | ForEach-Object { Say "  $_" }
Check '開いたままのアプリで打てる' ($open.HasExited -and $open.ExitCode -eq 0)

Check '削除が終わる' ((Run "$app\$to\tuinazookey-setup.exe" '--uninstall --quiet') -eq 0)
Check '削除の後に利用者の登録が残らない' (Until 20 { -not (Test-Path "HKCU:\SOFTWARE\Classes\CLSID\$g") })
Say "落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
