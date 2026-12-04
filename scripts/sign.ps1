param(
    [Parameter(Mandatory = $true)][string[]]$Files,
    [string]$PfxPath = $env:WIN_CERT_PFX,
    [string]$Password = $env:WIN_CERT_PASSWORD
)

$ErrorActionPreference = "Stop"

if (-not $PfxPath) { throw "WIN_CERT_PFX is not set (path to a .pfx file)" }
if (-not (Test-Path $PfxPath)) { throw "PFX not found: $PfxPath" }

$secure = ConvertTo-SecureString $Password -AsPlainText -Force
$cert = Import-PfxCertificate -FilePath $PfxPath -CertStoreLocation Cert:\CurrentUser\My -Password $secure
Write-Host "Certificate: $($cert.Subject)  thumbprint $($cert.Thumbprint)"

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" `
    -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1

$expanded = @()
foreach ($pattern in $Files) {
    $found = Get-Item $pattern -ErrorAction SilentlyContinue
    if ($found) { $expanded += $found.FullName } else { Write-Warning "no match: $pattern" }
}

foreach ($f in $expanded) {
    if ($signtool) {
        & $signtool.FullName sign /fd SHA256 /td SHA256 /tr "http://timestamp.digicert.com" `
            /sha1 $cert.Thumbprint $f | Write-Host
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $f" }
    }
    else {
        $sig = Set-AuthenticodeSignature -FilePath $f -Certificate $cert `
            -TimestampServer "http://timestamp.digicert.com" -HashAlgorithm SHA256
        if ($sig.Status -eq "NotSigned") { throw "Set-AuthenticodeSignature failed: $($sig.StatusMessage)" }
    }
    $check = Get-AuthenticodeSignature $f
    if ($check.Status -eq "NotSigned") { throw "signature missing on $f" }
    Write-Host "$($check.Status)  $f"
}
