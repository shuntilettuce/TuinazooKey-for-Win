# 配布の一式をPCに入れて、インストール・登録・読み込み・入力・削除まで確かめる。
# GitHubの試験機 (.github/workflows/arm64.yml) で流す。ARMでもx64でも同じ手順で、x64の結果は見比べる元にする。
#   package.ps1 -Package <配布の一式のフォルダ> -Xtask <xtask.exe> -Out <結果のフォルダ>
#   package.ps1 -App <DLLのあるフォルダ> …   入れずに、読み込みと入力だけを見る (開発のPCで手順そのものを試す時)
# 入れて削除するので、-Appなしでは試験機の外で動かない。1つでも落ちたら1で終わる。
param([string]$Package, [string]$App, [string]$Xtask, [string]$Out, [string[]]$Scripts, [int]$Parallel = 4)
$ErrorActionPreference = 'Stop'
if (-not $App -and -not $env:GITHUB_ACTIONS) { throw '普段使いのPCの版を入れ替えてしまうので、試験機でだけ動かす' }
$repo = Split-Path $PSScriptRoot
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
# 試験機の一時フォルダは短い名前 (RUNNER~1) で返ることがあり、同じ場所かの判定が外れるので、自分で決める
$tmp = "$Out.tmp"
New-Item -ItemType Directory -Force $tmp | Out-Null
$env:TEMP = $env:TMP = $tmp
$script:bad = 0
$begin = Get-Date
function Say($s) { Write-Host $s; Add-Content "$Out\summary.txt" $s -Encoding utf8 }
function Check($name, $ok) { if ($ok) { Say "OK   $name" } else { Say "NG   $name"; $script:bad++ } }

$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$os = Get-CimInstance Win32_OperatingSystem
$arm = $cpu.Architecture -eq 12
Say "PC: $($cpu.Name) / $($cpu.NumberOfLogicalProcessors)コア / $($os.Caption) $($os.Version) / ARM: $arm"
$archs = if ($arm) { 'arm64', 'x64', 'x86' } else { 'x64', 'x86' }

# ---- 試験のアプリを、試すアプリの種類ごとにビルドする
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$csc = "$vs\MSBuild\Current\Bin\Roslyn\csc.exe"
$fw = "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319"
$refs = 'WPF\PresentationCore.dll', 'WPF\PresentationFramework.dll', 'WPF\WindowsBase.dll', 'System.Xaml.dll' | ForEach-Object { "-r:$fw\$_" }
foreach ($a in $archs) {
    & $csc -nologo -nowarn:8012 "-platform:$a" "-out:$Out\probe_$a.exe" $refs "$repo\tests\probe.cs"
    if ($LASTEXITCODE) { throw "probe ($a) のビルドに失敗" }
    & $csc -nologo -nowarn:8012 "-platform:$a" -target:winexe "-out:$Out\harness_$a.exe" $refs "$repo\tests\harness.cs"
    if ($LASTEXITCODE) { throw "harness ($a) のビルドに失敗" }
}

# 出力をファイルへ受けて動かす。環境変数は起こす時に子へ写るので、起こす直前に決める
function Launch($exe, $arg, $log) {
    Start-Process $exe -ArgumentList $arg -PassThru -WindowStyle Hidden -RedirectStandardOutput $log -RedirectStandardError "$log.err"
}
function Probe($arch, $arg, $n) {
    $log = "$Out\probe-$arch-$n.log"
    $p = Launch "$Out\probe_$arch.exe" $arg $log
    $null = $p.Handle
    $done = $p.WaitForExit(60000)
    if (-not $done) { $p.Kill() }
    Say (Get-Content $log, "$log.err" -Encoding utf8 | Out-String).TrimEnd()
    Say "  終わり: $(if ($done) { '0x{0:X8}' -f $p.ExitCode } else { '時間切れ' })"
    return $done -and $p.ExitCode -eq 0
}

if (-not $App) {
    # 試験機は英語なので、利用者の言語を日本語にしてから入れる (日本語のPCに近づける)
    $cmd = 'Set-WinUserLanguageList ja-JP -Force; Set-WinDefaultInputMethodOverride "0411:00000411"; (Get-WinUserLanguageList | ForEach-Object { "$($_.LanguageTag) $($_.InputMethodTips)" }) -join " / "'
    & powershell.exe -NoProfile -OutputFormat Text -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))) 2>&1 | ForEach-Object { Say "  言語: $_" }
}

$g = '{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}'
$installed = $false
# setupは変換プロセスを起動して終わる。Start-Processの-Waitは子の終わりまで待つので使わない
function Setup($Arguments) {
    $p = Start-Process "$Package\tuinazookey-setup.exe" -ArgumentList $Arguments -PassThru
    $null = $p.Handle
    $p.WaitForExit()
    $p
}
if (-not $App) {
    # ---- 入れる
    $t = Get-Date
    $p = Setup '--quiet'
    Say "setup: 終了コード $($p.ExitCode) / $([int]((Get-Date) - $t).TotalSeconds)秒"
    Get-Content ("$tmp\tuinazookey-setup.log") -Encoding utf8 -ErrorAction SilentlyContinue | ForEach-Object { Say "  $_" }
    Check 'setupが終わる' ($p.ExitCode -eq 0)
    $App = (Get-ChildItem "$env:LOCALAPPDATA\TuinazooKey\app" -Directory | Select-Object -First 1).FullName
    $installed = $true
}
$dll64 = if ($arm) { "$App\tuinazookey_arm64x.dll" } else { "$App\tuinazookey.dll" }
$dll32 = "$App\x86\tuinazookey.dll"
if ($installed) {
    foreach ($root in 'HKCU', 'HKLM') {
        $v64 = (Get-ItemProperty "${root}:\SOFTWARE\Classes\CLSID\$g\InprocServer32" -ErrorAction SilentlyContinue).'(default)'
        $v32 = (Get-ItemProperty "${root}:\SOFTWARE\Classes\WOW6432Node\CLSID\$g\InprocServer32" -ErrorAction SilentlyContinue).'(default)'
        Say "  $root 64: $v64"
        Say "  $root 32: $v32"
        Check "$root の64bitの登録" ($v64 -eq $dll64)
        Check "$root の32bitの登録" ($v32 -eq $dll32)
    }
    $prof = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$g\LanguageProfile\0x00000411\{9E3A2F11-7C4B-4D2A-8E61-5D0B3C7A9F22}" -ErrorAction SilentlyContinue
    Say "  アイコン: $($prof.IconFile)"
    Check 'アイコンの置き場所がある' ($prof.IconFile -and (Test-Path $prof.IconFile))
}

# ---- 種類ごとのアプリから読む
foreach ($a in $archs) {
    $d = if ($a -eq 'x86') { $dll32 } else { $dll64 }
    if (Test-Path $d) { Check "${a}: 場所を指定して読む" (Probe $a "load `"$d`"" 'load') }
    if ($installed) {
        Check "${a}: 登録からCOMで読む" (Probe $a 'com' 'com')
        Check "${a}: 読み込み先を絞ったアプリがCOMで読む" (Probe $a 'strict' 'strict')
        Check "${a}: 入力方式を選ばないウィンドウ" (Probe $a 'window' 'window')
        Check "${a}: Windowsが登録から読み込む" (Probe $a 'tsf' 'tsf')
    }
}

# ---- 音声入力。試験機にマイクと日本語の声は無いので、ある声で作ったWAVを聞かせて、モデルを開いて最後まで動くかを見る
Add-Type -AssemblyName System.Speech
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voice.SetOutputToWaveFile("$tmp\voice.wav", (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, 'Sixteen', 'Mono'))
$voice.Speak('Konnichiwa')
$voice.Dispose()
foreach ($n in 1, 2) {
    $t = Get-Date
    $p = Launch "$App\tuinazookey-voice.exe" "--wav `"$App\assets`" `"$tmp\voice-cache`" `"$tmp\voice.wav`"" "$Out\voice-$n.log"
    $null = $p.Handle
    $done = $p.WaitForExit(120000)
    if (-not $done) { $p.Kill() }
    $line = Get-Content "$Out\voice-$n.log" -Encoding utf8 | Select-Object -First 1
    Say "  音声入力 ${n}回目: $([int]((Get-Date) - $t).TotalSeconds)秒 / $line"
    Check "音声入力のプログラムが動く (${n}回目)" ($done -and $p.ExitCode -eq 0 -and $line)
}

# ---- 画面の試験。1つ目の種類 (そのPCの普通のアプリ) では全部、ほかは代表だけ
$some = 'basic.txt', 'select.txt', 'keys.txt', 'zenz-defer.txt', 'host-loss.txt', 'segmentation.txt'
$all = if ($Scripts) { $Scripts } else { Get-ChildItem "$repo\tests\*.txt" | Where-Object { $_.Name -notlike 'out_*' -and $_.Name -notlike 'ci-*' } | ForEach-Object Name }
$jobs = New-Object System.Collections.Queue
foreach ($s in $all) { $jobs.Enqueue(@($archs[0], $s)) }
foreach ($a in $archs | Select-Object -Skip 1) { foreach ($s in $some) { if ($all -contains $s) { $jobs.Enqueue(@($a, $s)) } } }
$env:TZK_REPO = $repo
$env:TZK_SNAP_DIR = "$Out\snap"
function Screens($jobs, $parallel, $tag) {
    $run = @()
    $res = @()
    while ($jobs.Count -or $run.Count) {
        while ($jobs.Count -and $run.Count -lt $parallel) {
            $a, $s = $jobs.Dequeue()
            $n = "$a-$($s -replace '\.txt$')$tag"
            $env:TZK_DLL = if ($a -eq 'x86') { $dll32 } else { $dll64 }
            if (-not (Test-Path $env:TZK_DLL)) { continue }
            # 結果のファイルの名前がぶつからないように、台本を別の名前で写してから流す
            # 変換の本体は台本ごとに起こすので、読み終わる前に打たないように頭で待つ (読み終わる前は、かなだけの候補になる)
            Set-Content "$repo\tests\ci-$n.txt" (@('wait 3000') + (Get-Content "$repo\tests\$s" -Encoding utf8)) -Encoding utf8
            # 記録が混ざらないように、一時フォルダも台本ごとに分ける
            New-Item -ItemType Directory -Force "$tmp\$n" | Out-Null
            $env:TEMP = $env:TMP = "$tmp\$n"
            $env:TZK_HARNESS = "$Out\harness_$a.exe"
            $env:TZK_TEST_USER = "$tmp\$n\tzk-test-$n"
            $p = Launch $Xtask "test-ui ci-$n.txt" "$Out\ui-$n.log"
            $null = $p.Handle
            $env:TEMP = $env:TMP = $tmp
            $run += [pscustomobject]@{ Name = $n; Arch = $a; Script = $s; P = $p; T = Get-Date }
        }
        Start-Sleep -Milliseconds 200
        foreach ($r in @($run | Where-Object { $_.P.HasExited })) {
            $time = Select-String "$Out\ui-$($r.Name).log" -Pattern '^TIMING (.*)' -Encoding utf8 | ForEach-Object { $_.Matches[0].Groups[1].Value }
            $res += [pscustomobject]@{ Name = $r.Name; Arch = $r.Arch; Script = $r.Script; Code = $r.P.ExitCode; Sec = [int]((Get-Date) - $r.T).TotalSeconds; Time = $time }
            Remove-Item "$repo\tests\ci-$($r.Name).txt", "$repo\tests\out_ci-$($r.Name).txt" -ErrorAction SilentlyContinue
            Copy-Item "$tmp\$($r.Name)\tuinazookey.log" "$Out\log-$($r.Name).log" -ErrorAction SilentlyContinue
            $run = @($run | Where-Object { $_.Name -ne $r.Name })
        }
    }
    return $res
}
function Why($n) {
    Get-Content "$Out\ui-$n.log", "$Out\ui-$n.log.err" -Encoding utf8 | Where-Object { $_ -match 'FAIL|NG|timeout|hr=|exit=|error|失敗|試験に' } | Select-Object -First 12 | ForEach-Object { Say "       $_" }
}
# 見えないデスクトップの上で入力方式を選べるかを先に1本で見る。だめなら普通のデスクトップで1つずつ流す
$first = New-Object System.Collections.Queue
$first.Enqueue(@($archs[0], 'keys.txt'))
$null = Screens $first 1 '-first'
$way = (Select-String "$Out\ui-$($archs[0])-keys-first.log" -Pattern '^activate hr=(.*)' -Encoding utf8).Matches[0].Groups[1].Value
Say "見えないデスクトップで入力方式を選ぶ: hr=$way"
if ($way -ne '0') { $env:TZK_DESKTOP = 'default'; $Parallel = 1; Say '普通のデスクトップで1つずつ流す' }
$res = @(Screens $jobs $Parallel '')
# 落ちた物は、1つずつもう一度流す。同時に流した重さのせいか、いつも落ちるのかを分ける。2回目で通っても印を残す
$again = New-Object System.Collections.Queue
foreach ($r in $res | Where-Object { $_.Code }) { $again.Enqueue(@($r.Arch, $r.Script)) }
$second = if ($again.Count) { @(Screens $again 1 '-2') } else { @() }
foreach ($r in $res | Sort-Object Name) {
    $label = "画面 $($r.Name) ($($r.Sec)秒) $($r.Time)"
    if (-not $r.Code) {
        # 声の台本は、日本語の合成音声が無いWindowsでは流れない
        $skip = Select-String "$Out\ui-$($r.Name).log" -Pattern 'ので飛ばす' -Encoding utf8 -Quiet
        Say "$(if ($skip) { '省略' } else { 'OK  ' }) $label"
        continue
    }
    $r2 = $second | Where-Object { $_.Name -eq "$($r.Name)-2" }
    if ($r2 -and -not $r2.Code) { Say "再OK $label → 1つずつなら通る ($($r2.Sec)秒) $($r2.Time)"; Why $r.Name; continue }
    Check $label $false
    Why $r.Name
    Say '     2回目:'
    Why "$($r.Name)-2"
}

if ($installed) {
    # ---- 上から入れ直す (本体が動いている時の更新と同じ形)、その後に削除
    $p = Setup '--quiet'
    Check '上から入れ直せる' ($p.ExitCode -eq 0)
    $p = Setup '--uninstall --quiet'
    Check '削除が終わる' ($p.ExitCode -eq 0)
    Check '削除の後に利用者の登録が残らない' (-not (Test-Path "HKCU:\SOFTWARE\Classes\CLSID\$g"))
}
# 途中で落ちたアプリの記録 (Windowsが残すもの)
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Application Error', '.NET Runtime'; StartTime = $begin } -ErrorAction SilentlyContinue |
    Where-Object { $_.Message -match 'probe_|harness_|tuinazookey' } | Select-Object -First 10 | ForEach-Object { Say "落ちたアプリの記録: $($_.Message)" }
Say "落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
