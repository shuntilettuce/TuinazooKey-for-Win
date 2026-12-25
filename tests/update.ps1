# 前の版を入れたPCを今の版に更新して確かめる。GitHubの試験機で流す。
#   update.ps1 -By <更新の道> -Old <前の版の一式> -Package <今の版の一式> -Xtask <xtask.exe> -Out <結果のフォルダ>
#   setup    設定の「更新を確認」と同じ道。前の版がzipを展開し、今の版のインストーラーを動かす
#   updater  前の版の tuinazookey-update.exe。前の版のコードで登録を切り替えるので、今の版の単体試験では分からない
# アプリを開いたまま更新した時の形にするため、前の版のDLLで打つアプリを、更新の前から後まで開いておく。
param([Parameter(Mandatory)][ValidateSet('setup', 'updater')][string]$By, [Parameter(Mandatory)][string]$Old, [Parameter(Mandatory)][string]$Package, [Parameter(Mandatory)][string]$Xtask, [Parameter(Mandatory)][string]$Out)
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
[IO.File]::AppendAllText("$user\user_dict.tsv", "てすとご`t試験語`t名詞`n")

# ---- 配布のzipと更新の表。中身は公開する物と同じ作り方で、置き場所だけを手元のフォルダにする
New-Item -ItemType Directory -Force "$repo\dist" | Out-Null
Copy-Item $Package "$repo\dist\package" -Recurse
$to = (Get-Item "$Package\tuinazookey.dll").VersionInfo.FileVersion -replace '^(\d+\.\d+\.\d+).*', '$1'
$zip = "$repo\dist\tuinazookey-v$to-win64.zip"
Push-Location "$repo\dist\package"
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip *
Pop-Location
if ($By -eq 'updater') {
    $env:TZK_REPO = $repo
    & $Xtask manifest "$repo\release-notes\$to-loop.txt" $zip | ForEach-Object { Say "  $_" }
    $table = "$tmp\latest.tsv"
    $body = [IO.File]::ReadAllText("$repo\dist\upload\latest.tsv") -replace '(?m)^base\t.*$', "base`t$repo\dist"
    [IO.File]::WriteAllText($table, $body, (New-Object Text.UTF8Encoding $false))
}

# ---- 前の版のDLLで打つアプリ。更新と後片付けが済むまで開いておく。設定も変換プロセスも、普段使いと同じ物を使わせる
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$fw = "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319"
$refs = 'WPF\PresentationCore.dll', 'WPF\PresentationFramework.dll', 'WPF\WindowsBase.dll', 'System.Xaml.dll' | ForEach-Object { "-r:$fw\$_" }
& "$vs\MSBuild\Current\Bin\Roslyn\csc.exe" -nologo -nowarn:8012 -platform:x64 -target:winexe "-out:$tmp\harness.exe" $refs "$repo\tests\harness.cs"
if ($LASTEXITCODE) { throw 'harnessのビルドに失敗' }
$type = 'type kyouhaiitenkidesu', 'expect 今日はいい天気です', 'key ENTER', 'clear'
Set-Content "$tmp\open.txt" (@('wait 3000') + $type + @('wait 40000') + $type + @('wait 40000') + $type) -Encoding utf8
$env:TZK_DEBUG = '1'
$open = Start-Process "$tmp\harness.exe" -ArgumentList "`"$app\$from\tuinazookey.dll`" `"$tmp\open.txt`" `"$Out\open.log`"" -PassThru
$null = $open.Handle
Start-Sleep 12
function Hosts { @(Get-Process tuinazookey-host -ErrorAction SilentlyContinue | ForEach-Object { Split-Path (Split-Path $_.Path) -Leaf }) }
Say "  更新の前の変換プロセス: $(Hosts)"
Check '更新の前は前の版の変換プロセス' ("$(Hosts)" -eq $from)

# ---- 更新する。終わりの画面が出たら閉じる
$t = Get-Date
if ($By -eq 'setup') {
    # 前の版のrelease.rsと同じ置き場所と起動のしかた
    $x = "$app\download\1-1\x"
    New-Item -ItemType Directory -Force $x | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $x
    $up = Start-Process "$x\tuinazookey-setup.exe" -WorkingDirectory $x -PassThru
    $end = 'TuinazooKey'
} else {
    $env:TZK_UPDATE_URL = $table
    $up = Start-Process "$app\$from\tuinazookey-update.exe" -ArgumentList '--yes' -PassThru
    $end = 'インストール完了'
}
$null = $up.Handle
$titles = New-Object System.Collections.Generic.List[string]
$done = Until 180 {
    $up.Refresh()
    if ($up.HasExited) { return $true }
    $w = $up.MainWindowTitle
    if ($w -and -not $titles.Contains($w)) { $titles.Add($w) }
    if ($w -eq $end -or $w -match 'できません') { $null = $up.CloseMainWindow() }
    $false
}
if (-not $done) { $up.Kill() }
$env:TZK_UPDATE_URL = $null
Say "  更新: $([int]((Get-Date) - $t).TotalSeconds)秒 / 出た画面: $($titles -join ' → ')"
Check '更新が終わる' ($done -and $up.ExitCode -eq 0 -and $titles.Contains($end))
Check '開いたままのアプリがまだ動いている' (-not $open.HasExited)
Check '64bitの登録が今の版' ((Reg 'HKCU' '') -eq "$app\$to\tuinazookey.dll")
Check '32bitの登録が今の版' ((Reg 'HKCU' 'WOW6432Node\') -eq "$app\$to\x86\tuinazookey.dll")
Check 'アプリの一覧の版' ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TuinazooKey').DisplayVersion -eq $to)
$diff = @(Get-ChildItem $Package -Recurse -File | Where-Object { -not (Same $_.FullName ("$app\$to" + $_.FullName.Substring($Package.Length))) })
$diff | ForEach-Object { Say "  違う: $($_.Name)" }
Check '一式が全部入っている' ($diff.Count -eq 0)
Check '設定と登録した単語が残る' ((Get-Content "$user\settings.tsv" -Raw) -match 'maki_sound\t0' -and (Get-Content "$user\user_dict.tsv" -Raw -Encoding utf8) -match '試験語')

# ---- Windowsの登録が指す、前の版のフォルダ
Say "  Windowsの登録: $(Reg 'HKLM' '')"
function Fixed { (Same "$app\$from\tuinazookey.dll" "$Package\tuinazookey.dll") -and (Same "$app\$from\x86\tuinazookey.dll" "$Package\x86\tuinazookey.dll") }
# 0.2.5からは更新プログラムもその場で直す
$now = $By -eq 'setup' -or [version]$from -ge [version]'0.2.5'
if ($now) {
    Check 'Windowsの登録が指すDLLが今の版になる' (Fixed)
    Say "  更新の後の変換プロセス: $(Hosts)"
    Check '変換プロセスは今の版の1つだけ' ("$(Hosts)" -eq $to)
} else {
    # 0.2.4までの更新プログラムは直さない。更新の後に開いたアプリが起動する、今の版の変換プロセスが直す
    Check '直す前は前の版' (-not (Fixed))
    Start-Process "$app\$to\tuinazookey-host.exe" -WorkingDirectory $app
    Check 'Windowsの登録が指すDLLが今の版になる' (Until 60 { Fixed })
    Say "  更新の後の変換プロセス: $(Hosts)"
}
$names = [IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_ -match 'tuinazookey-.*-(\d+\.\d+\.\d+)$' } | ForEach-Object { $Matches[1] } | Sort-Object -Unique
Say "  答える版: $($names -join ' ')"
Check '前の版のDLLにも答える' ($names -contains $from)

# ---- 開いたままのアプリは、更新と後片付けの後も打てる
Check '開いたままのアプリが終わりまで進む' (Until 150 { $open.HasExited })
if ($now) { Check '開いたままのアプリも、今の版の変換プロセスを使う' ("$(Hosts)" -eq $to) }
Copy-Item "$tmp\tuinazookey.log" "$Out\tuinazookey.log" -ErrorAction SilentlyContinue
Get-Content "$Out\open.log" -Encoding utf8 | Where-Object { $_ -match 'PASS|FAIL|RESULT|timeout' } | ForEach-Object { Say "  $_" }
Check '開いたままのアプリで打てる' ($open.HasExited -and $open.ExitCode -eq 0)

Check '削除が終わる' ((Run "$app\$to\tuinazookey-setup.exe" '--uninstall --quiet') -eq 0)
Check '削除の後に利用者の登録が残らない' (Until 20 { -not (Test-Path "HKCU:\SOFTWARE\Classes\CLSID\$g") })
Say "落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
