#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][ValidateLength(1,1000)][string]$Notes,
    [ValidatePattern('^[a-z_][a-z0-9_-]*$')][string]$SshUser = 'root',
    [switch]$Publish
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ip = '5.35.125.244'
$target = "$SshUser@$ip"
$exe = Get-Item -LiteralPath $File
$version = $exe.VersionInfo.ProductVersion
if ($version -cne '0.3.30') { throw 'Для новых выпусков используйте GitHub Actions.' }
if ($version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' -or
    $exe.VersionInfo.ProductName -cne 'Windows Monitoring System' -or
    $exe.Name -cne "WindowsMonitoringSystem-$version-portable.exe" -or
    $exe.Length -lt 1 -or $exe.Length -gt 64MB) { throw 'Проверьте имя, размер и версию portable-сборки.' }
$sha = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
$payload = [ordered]@{
    app = 'windows-monitoring-system/stable/windows-x64'
    version = $version
    size = $exe.Length
    sha256 = $sha
    notes = $Notes
} | ConvertTo-Json -Compress
$utf8 = [Text.UTF8Encoding]::new($false)
$key = [Security.Cryptography.CngKey]::Open('WindowsMonitoringSystem.Updates.v1')
$ec = [Security.Cryptography.ECDsaCng]::new($key)
try {
    $q = $ec.ExportParameters($false).Q
    $public = '04' + [Convert]::ToHexString($q.X) + [Convert]::ToHexString($q.Y)
    if ($public -cne (Get-Content -Raw -LiteralPath "$PSScriptRoot/../src/update-key.hex").Trim()) { throw 'Ключ не соответствует клиенту.' }
    $alg = [Security.Cryptography.HashAlgorithmName]::SHA256
    $format = [Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation
    $bytes = $utf8.GetBytes($payload)
    $signature = $ec.SignData($bytes, $alg, $format)
    if (!$ec.VerifyData($bytes, $signature, $alg, $format)) { throw 'Ошибка проверки подписи.' }
} finally {
    $ec.Dispose()
    $key.Dispose()
}
$json = [ordered]@{payload=$payload; signature=[Convert]::ToHexString($signature)} | ConvertTo-Json -Compress
if ($utf8.GetByteCount($json) -gt 16KB) { throw 'Слишком большой манифест.' }
$html = @"
<!doctype html><html lang="ru"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Windows Monitoring System $version</title>
<style>body{color-scheme:light dark;background:Canvas;color:CanvasText;max-width:42rem;margin:10vh auto;padding:1.5rem;font:1.1rem/1.6 system-ui}code{overflow-wrap:anywhere}p{white-space:pre-line}</style>
<h1>Windows Monitoring System $version</h1>
<p>$([Net.WebUtility]::HtmlEncode($Notes))</p>
<p><a href="$($exe.Name)" download>Скачать portable для Windows x64</a></p>
<small>SHA-256<br><code>$sha</code></small></html>
"@
$dir = Join-Path $exe.DirectoryName "channel-$version"
[void][IO.Directory]::CreateDirectory($dir)
$page = "notes-$version.html"
[IO.File]::WriteAllText("$dir/stable.json", $json, $utf8)
[IO.File]::WriteAllText("$dir/$page", $html, $utf8)
Write-Output "Windows Monitoring System $version SHA256 $sha"
if (!$Publish) { Write-Output "Подготовлено локально в $dir"; return }

$sshArgs = @('-o','BatchMode=yes','-o','StrictHostKeyChecking=yes','-o','ConnectTimeout=10')
$root = '/var/www/wms-updates'
$stage = "$root/.incoming-$([guid]::NewGuid().ToString('N'))"
ssh @sshArgs $target "mkdir -m 700 '$stage'"
if ($LASTEXITCODE) { throw 'Не удалось создать каталог загрузки.' }
try {
    scp @sshArgs -q $exe.FullName "$dir/stable.json" "$dir/$page" "$target`:$stage/"
    if ($LASTEXITCODE) { throw 'Ошибка загрузки.' }
    $remote = @'
set -eu
cd /var/www/wms-updates
exec 9>.publish.lock
flock -x 9
python3 - <<'PY'
from pathlib import Path
import hashlib, json, os, shutil
stage = Path('STAGE_DIR')
meta = stage / 'stable.json'
def read(p):
    return json.loads(json.loads(p.read_bytes())['payload'])
data = read(meta)
v = data['version']
assert v == 'RELEASE_VERSION'
exe = stage / f'WindowsMonitoringSystem-{v}-portable.exe'
page = stage / f'notes-{v}.html'
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest().upper()
if sha(exe) != 'RELEASE_HASH' or data['sha256'] != sha(exe) or data['size'] != exe.stat().st_size:
    raise SystemExit('invalid upload')
current = Path('stable.json')
if current.exists():
    old = read(current)
    if tuple(map(int, old['version'].split('.'))) >= tuple(map(int,v.split('.'))):
        raise SystemExit('version must increase')
    shutil.copyfile(current, '.previous.json')
for src in [exe, page]:
    dst = Path(src.name)
    if dst.exists() and sha(dst) != sha(src):
        raise SystemExit('refusing to overwrite an existing release')
    src.chmod(0o644)
    os.replace(src, dst)
meta.chmod(0o644)
os.replace(meta, current)
PY
'@
    $remote = $remote.Replace('STAGE_DIR',$stage).Replace('RELEASE_HASH',$sha).Replace('RELEASE_VERSION',$version)
    ($remote.Replace("`r","") + "`nexit 0`n") | ssh @sshArgs $target 'bash -s'
    if ($LASTEXITCODE) { throw 'Сервер отклонил публикацию.' }
} finally {
    ssh @sshArgs $target "cd '$stage' && rm -f -- stable.json '$page' '$($exe.Name)' && cd .. && rmdir '$stage'"
}
$live = Invoke-RestMethod -Uri "https://$ip/wms-updates/stable.json" -MaximumRedirection 0 -TimeoutSec 20
if ($live.signature -cne [Convert]::ToHexString($signature) -or $live.payload -cne $payload) { throw 'Проверьте опубликованный манифест.' }
Write-Output "Опубликовано https://$ip/wms-updates/$page"
