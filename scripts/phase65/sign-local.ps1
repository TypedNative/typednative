param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Revision
)
$ErrorActionPreference = "Stop"
$keys = Join-Path $env:LOCALAPPDATA "TypedNative/signing"
$previous = $env:SSH_ASKPASS, $env:SSH_ASKPASS_REQUIRE
try {
    $env:SSH_ASKPASS = (Join-Path $keys "askpass.sh").Replace('\','/')
    $env:SSH_ASKPASS_REQUIRE = "force"
    $secret = ConvertTo-SecureString (Get-Content -LiteralPath "$keys/mini.dpapi")
    [Net.NetworkCredential]::new("", $secret).Password |
        py -3 -B "$PSScriptRoot/sign.py" sign $Directory $Tag --revision $Revision `
            --minisign-key "$keys/release.key" --ssh-key "$keys/release-tag"
    if ($LASTEXITCODE) { throw "Release signing failed" }
} finally {
    $env:SSH_ASKPASS, $env:SSH_ASKPASS_REQUIRE = $previous
}
