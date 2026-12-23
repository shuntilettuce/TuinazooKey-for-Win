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
$script:bad = 0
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
    return $done -and $p.ExitCode -eq 0
}

$g = '{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}'
$installed = $false
if (-not $App) {
    # ---- 入れる
    $t = Get-Date
    $p = Start-Process "$Package\tuinazookey-setup.exe" -ArgumentList '--quiet' -Wait -PassThru
    Say "setup: 終了コード $($p.ExitCode) / $([int]((Get-Date) - $t).TotalSeconds)秒"
    Get-Content (Join-Path ([IO.Path]::GetTempPath()) 'tuinazookey-setup.log') -Encoding utf8 -ErrorAction SilentlyContinue | ForEach-Object { Say "  $_" }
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
        Check "${a}: Windowsが登録から読み込む" (Probe $a 'tsf' 'tsf')
    }
}

# ---- 画面の試験。1つ目の種類 (そのPCの普通のアプリ) では全部、ほかは代表だけ
$some = 'basic.txt', 'select.txt', 'keys.txt', 'zenz-defer.txt', 'host-loss.txt', 'segmentation.txt'
$all = if ($Scripts) { $Scripts } else { Get-ChildItem "$repo\tests\*.txt" | Where-Object { $_.Name -notlike 'out_*' -and $_.Name -notlike 'ci-*' } | ForEach-Object Name }
$jobs = New-Object System.Collections.Queue
foreach ($s in $all) { $jobs.Enqueue(@($archs[0], $s)) }
foreach ($a in $archs | Select-Object -Skip 1) { foreach ($s in $some) { if ($all -contains $s) { $jobs.Enqueue(@($a, $s)) } } }
$env:TZK_REPO = $repo
$env:TZK_SNAP_DIR = "$Out\snap"
$run = @()
$res = @()
while ($jobs.Count -or $run.Count) {
    while ($jobs.Count -and $run.Count -lt $Parallel) {
        $a, $s = $jobs.Dequeue()
        $n = "$a-$($s -replace '\.txt$')"
        $env:TZK_DLL = if ($a -eq 'x86') { $dll32 } else { $dll64 }
        if (-not (Test-Path $env:TZK_DLL)) { continue }
        # 結果のファイルの名前がぶつからないように、台本を別の名前で写してから流す
        Copy-Item "$repo\tests\$s" "$repo\tests\ci-$n.txt"
        $env:TZK_HARNESS = "$Out\harness_$a.exe"
        $env:TZK_TEST_USER = Join-Path ([IO.Path]::GetTempPath()) "tzk-test-$n"
        $p = Launch $Xtask "test-ui ci-$n.txt" "$Out\ui-$n.log"
        $null = $p.Handle
        $run += [pscustomobject]@{ Name = $n; P = $p; T = Get-Date }
    }
    Start-Sleep -Milliseconds 200
    foreach ($r in @($run | Where-Object { $_.P.HasExited })) {
        $time = Select-String "$Out\ui-$($r.Name).log" -Pattern '^TIMING (.*)' -Encoding utf8 | ForEach-Object { $_.Matches[0].Groups[1].Value }
        $res += [pscustomobject]@{ Name = $r.Name; Code = $r.P.ExitCode; Sec = [int]((Get-Date) - $r.T).TotalSeconds; Time = $time }
        Remove-Item "$repo\tests\ci-$($r.Name).txt", "$repo\tests\out_ci-$($r.Name).txt" -ErrorAction SilentlyContinue
        $run = @($run | Where-Object { $_.Name -ne $r.Name })
    }
}
foreach ($r in $res | Sort-Object Name) {
    Check "画面 $($r.Name) ($($r.Sec)秒) $($r.Time)" ($r.Code -eq 0)
    if ($r.Code) {
        Get-Content "$Out\ui-$($r.Name).log", "$Out\ui-$($r.Name).log.err" -Encoding utf8 | Where-Object { $_ -match 'FAIL|NG|timeout|hr=|exit=|error|失敗|試験に' } | Select-Object -First 12 | ForEach-Object { Say "       $_" }
    }
}
Copy-Item (Join-Path ([IO.Path]::GetTempPath()) 'tuinazookey.log') $Out -ErrorAction SilentlyContinue

if ($installed) {
    # ---- 上から入れ直す (本体が動いている時の更新と同じ形)、その後に削除
    $p = Start-Process "$Package\tuinazookey-setup.exe" -ArgumentList '--quiet' -Wait -PassThru
    Check '上から入れ直せる' ($p.ExitCode -eq 0)
    $p = Start-Process "$Package\tuinazookey-setup.exe" -ArgumentList '--uninstall --quiet' -Wait -PassThru
    Check '削除が終わる' ($p.ExitCode -eq 0)
    Check '削除の後に利用者の登録が残らない' (-not (Test-Path "HKCU:\SOFTWARE\Classes\CLSID\$g"))
}
Say "落ちた数: $script:bad"
exit [int]($script:bad -gt 0)
