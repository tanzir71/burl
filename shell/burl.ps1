# Burl shell marks for PowerShell 7 and Windows PowerShell 5.1.
# Start with: pwsh -NoLogo -NoExit -Command ". '<path>\burl.ps1'"   The person's profile has already loaded by then.
# Burl sets BURL_NONCE to a random value. Marks without it are ignored, so a file that is printed cannot fake one.
if ($global:__burl -or -not $env:BURL_NONCE) { return }
$global:__burl = @{ nonce = $env:BURL_NONCE; ran = $false; prompt = $function:prompt; keep = [bool]$env:BURL_KEEP_PROMPT; line = $env:BURL_LINE_FILE }
Remove-Item Env:BURL_NONCE
Remove-Item Env:BURL_LINE_FILE -ErrorAction SilentlyContinue
if ($env:OS -eq 'Windows_NT') {
    [Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
}

function global:__burl_mark([string]$body) { "$([char]27)]$body;burl=$($global:__burl.nonce)$([char]7)" }
function global:__burl_esc([string]$text) { $text.Replace('\', '\\').Replace(';', '\x3b').Replace("`r", '').Replace("`n", '\x0a') }

function global:prompt {
    $ok = $?
    $code = $global:LASTEXITCODE
    $out = ''
    if ($global:__burl.ran) {
        # A failed cmdlet leaves LASTEXITCODE at the previous native result.
        # Preserve it for the next line while reporting this command's failure.
        $newError = $global:Error.Count -and ![object]::ReferenceEquals($global:Error[0], $global:__burl.previousError)
        $exit = if ($ok) { 0 } elseif ($newError -and $global:Error[0].Exception.ExitCode) {
            $global:Error[0].Exception.ExitCode
        } elseif ($newError -or !$code) { 1 } else { $code }
        $out += __burl_mark "133;D;$exit"
        $global:__burl.ran = $false
    }
    # Every command starts on an empty screen, so a block is simply what is on the live screen when D arrives. On Windows
    # this also keeps ConPTY, which draws from a screen of its own, on the same row as Burl.
    if (-not $global:__burl.keep) { $out += "$([char]27)[H$([char]27)[2J" }
    $out += __burl_mark "633;P;Cwd=$(__burl_esc $PWD.ProviderPath)"
    $out += __burl_mark '133;A'
    if ($global:__burl.keep) { $out += & $global:__burl.prompt }
    $out += __burl_mark '133;B'
    $global:LASTEXITCODE = $code
    $out
}

if ($function:PSConsoleHostReadLine) {
    $global:__burl.read = $function:PSConsoleHostReadLine
    function global:PSConsoleHostReadLine {
        $line = & $global:__burl.read
        if ("$line".Trim()) {
            $global:__burl.ran = $true
            $global:__burl.previousError = if ($global:Error.Count) { $global:Error[0] }
            # A resize repaints ConPTY's own buffer. Remove the input echo
            # there as well as in Burl before the first byte of output.
            $clear = if (!$global:__burl.keep) { "$([char]27)[H$([char]27)[2J" }
            [Console]::Write((__burl_mark "633;E;$(__burl_esc $line)") + $clear + (__burl_mark '133;C'))
        }
        $line
    }
}

# PSReadLine has no bracketed paste, so text with a line break would run line by line. Burl writes such text to
# BURL_LINE_FILE and presses Alt+F12 (ESC [ 24 ; 3 ~). One-line commands are simply typed.
if ($global:__burl.line -and (Get-Command Set-PSReadLineKeyHandler -ErrorAction SilentlyContinue)) {
    Set-PSReadLineKeyHandler -Chord 'Alt+F12' -ScriptBlock {
        $text = [IO.File]::ReadAllText($global:__burl.line).Replace("`r`n", "`n")
        [IO.File]::WriteAllText($global:__burl.line, '')
        [Microsoft.PowerShell.PSConsoleReadLine]::RevertLine()
        [Microsoft.PowerShell.PSConsoleReadLine]::Insert($text)
        [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()
    }
}
