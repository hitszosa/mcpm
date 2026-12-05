# Resolve executable data under remote Windows PowerShell, invoked through Windows cmd.
# $daemon, $appName, and $userAgent are supplied by the encoded bootstrap.
$ErrorActionPreference = 'Stop'
try {
    $status = 'explicit'
    if ($null -eq $daemon) {
        if (-not $env:LOCALAPPDATA) { throw 'LOCALAPPDATA is unavailable.' }
        $record = Join-Path $env:LOCALAPPDATA 'kacco\daemon.path'
        try {
            $text = [IO.File]::ReadAllText($record, (New-Object Text.UTF8Encoding($false, $true)))
        } catch [IO.FileNotFoundException] {
            $text = $null
        } catch [IO.DirectoryNotFoundException] {
            $text = $null
        }
        if ($null -eq $text) {
            $daemon = 'kaccod'
            $status = 'fallback'
            [Console]::Error.WriteLine("warning: daemon.path not found: $record; trying kaccod on remote PATH")
        } else {
            $daemon = $text -replace '\r?\n\z', ''
            if (-not $daemon -or $daemon.IndexOfAny([char[]]@([char]0, [char]10, [char]13)) -ge 0 -or
                $daemon -notmatch '^(?:[a-zA-Z]:[\\/]|[\\/]{2}[^\\/]+[\\/][^\\/]+[\\/])') {
                throw "Invalid daemon record: $record"
            }
            $status = 'record'
        }
    }
    if ($daemon.Contains('\') -or $daemon.Contains('/')) {
        $found = Test-Path -LiteralPath $daemon -PathType Leaf
    } else {
        $found = $null -ne (Get-Command -Name ([WildcardPattern]::Escape($daemon)) -CommandType Application -ErrorAction SilentlyContinue)
    }
    if (-not $found) {
        [Console]::Out.WriteLine("kacco-bootstrap:$status-missing")
        [Console]::Error.WriteLine("Remote kaccod executable was not found: $daemon")
        exit 127
    }
    [Console]::Out.WriteLine("kacco-bootstrap:$status")
    $serveArgs = @('serve')
    if ($null -ne $appName) { $serveArgs += @('--app-name', $appName) }
    if ($null -ne $userAgent) { $serveArgs += @('--user-agent', $userAgent) }
    & $daemon @serveArgs
    exit $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
