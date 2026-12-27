#requires -Version 7.2
[CmdletBinding()]
param([Parameter(Mandatory)][long]$ReleaseId)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$secret = $env:WMS_SIGNING_KEY_V2
Remove-Item Env:WMS_SIGNING_KEY_V2 -ErrorAction SilentlyContinue
$repo = 'DmitryGrigorov/windows_monitoring_system'
if ($env:GITHUB_REPOSITORY -cne $repo -or $env:GITHUB_REF -cne 'refs/heads/main') { throw 'Unexpected signing context' }

function Get-WmsRelease {
    $r = gh api "repos/$repo/releases/latest" | ConvertFrom-Json
    if ($r.id -ne $ReleaseId -or $r.draft -or $r.prerelease -or $r.author.id -ne 18293932) {
        throw 'Only the latest stable release published by the owner is eligible'
    }
    return $r
}

$r = Get-WmsRelease
$tag = $r.tag_name
if ($tag -cnotmatch '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\z') { throw 'Expected vX.Y.Z' }
$v = $tag.Substring(1)
if ([version]$v -lt [version]'0.3.30') { throw 'Legacy version' }
$name = "WindowsMonitoringSystem-$v-portable.exe"
$manifest = 'wms-stable.json'
for ($i=0; $i -lt 13; $i++) {
    if ($r.tag_name -cne $tag) { throw 'Tag changed' }
    if ($r.assets | Where-Object { $_.name -ceq $manifest }) { throw 'Refusing to overwrite an existing manifest' }
    $asset = @($r.assets | Where-Object { $_.name -ceq $name -and $_.state -eq 'uploaded' })
    if ($asset.Count -eq 1) { break }
    if ($i -eq 12) { throw "Missing $name" }
    Start-Sleep -Seconds 10
    $r = Get-WmsRelease
}
$a = $asset[0]
if ($a.uploader.id -ne 18293932 -or $a.size -lt 1 -or $a.size -gt 64MB -or $a.digest -cnotmatch '^sha256:[0-9a-f]{64}$') {
    throw 'Invalid release asset'
}
# Читаем метаданные тега. Код из тега и скачанный EXE не запускаем.
$compare = gh api "repos/$repo/compare/$tag...main" | ConvertFrom-Json
if ($compare.status -notin @('identical','ahead')) { throw 'Tag is not on main' }
$commit = $compare.base_commit.sha
$toml = gh api "repos/$repo/contents/Cargo.toml?ref=$commit" -H 'Accept: application/vnd.github.raw+json'
if ($toml -cnotcontains ('version = "' + $v + '"')) { throw 'Cargo version mismatch' }
$pin = (Get-Content -Raw -LiteralPath "$PSScriptRoot/../src/update-key-v2.hex").Trim()
$tagKey = gh api "repos/$repo/contents/src/update-key-v2.hex?ref=$commit" -H 'Accept: application/vnd.github.raw+json'
if ($tagKey.Trim() -cne $pin) { throw 'Tag uses a different verification key' }

$dir = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dir)
gh release download $tag --repo $repo --pattern $name --dir $dir
$file = Get-Item -LiteralPath (Join-Path $dir $name)
$sha = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
if ($file.Length -ne $a.size -or "sha256:$sha" -ne $a.digest -or
    $file.VersionInfo.ProductName -cne 'Windows Monitoring System' -or $file.VersionInfo.ProductVersion -cne $v) {
    throw 'Portable file does not match the release'
}
$notes = ([string]$r.body).Trim()
if ($notes.Length -gt 1000) { $notes = $notes.Substring(0,999).TrimEnd() + '…' }
$payload = [ordered]@{
    app = 'windows-monitoring-system/stable/windows-x64'
    version = $v
    size = $file.Length
    sha256 = $sha
    notes = $notes
} | ConvertTo-Json -Compress
$utf8 = [Text.UTF8Encoding]::new($false)
$ec = [Security.Cryptography.ECDsa]::Create()
try {
    $n = 0
    $ec.ImportPkcs8PrivateKey([Convert]::FromBase64String($secret),[ref]$n)
    $q = $ec.ExportParameters($false).Q
    $public = '04' + [Convert]::ToHexString($q.X) + [Convert]::ToHexString($q.Y)
    if ($public -cne $pin) { throw 'Wrong signing key' }
    $alg = [Security.Cryptography.HashAlgorithmName]::SHA256
    $format = [Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation
    $bytes = $utf8.GetBytes($payload)
    $sig = $ec.SignData($bytes,$alg,$format)
    if (!$ec.VerifyData($bytes,$sig,$alg,$format)) { throw 'Signature verification failed' }
} finally {
    $ec.Dispose()
}
$json = [ordered]@{payload=$payload; signature=[Convert]::ToHexString($sig)} | ConvertTo-Json -Compress
if ($utf8.GetByteCount($json) -gt 16KB) { throw 'Manifest too large' }
$out = Join-Path $dir $manifest
[IO.File]::WriteAllText($out,$json,$utf8)
$final = Get-WmsRelease
if ($final.tag_name -cne $tag -or !($final.assets | Where-Object {
    $_.id -eq $a.id -and $_.name -ceq $name -and $_.digest -ceq $a.digest
})) { throw 'Release changed during signing' }
gh release upload $tag $out --repo $repo
Write-Output "Published signed manifest for $tag ($sha)"
