# Signing and checksums

Burl’s Windows installer is unsigned. Windows may show a publisher warning. Only proceed if you trust the source and have checked the file.

@windows@Download [burl-setup.exe](@installer@) and [SHA256SUMS](https://github.com/tanzir71/burl/releases/latest/download/SHA256SUMS) from the same [GitHub release](https://github.com/tanzir71/burl/releases/latest).@else@There is no published Windows installer yet. Each release will include a file named SHA256SUMS.@end@

Open PowerShell in the download folder and run this command.

```powershell
Get-FileHash .\burl-setup.exe -Algorithm SHA256
```

Compare the entire hash with the line for burl-setup.exe in SHA256SUMS. Ignore capitalization. If they differ, discard the download. Once you’ve checked the file, open it. If Windows shows a warning, choose More info, then Run anyway.

## Updates

Update checks are optional. If enabled in [Settings](../settings/), Burl checks GitHub for a newer version once a day. Selecting the version in the thread list downloads the installer, verifies the file size and SHA-256, then opens the installer for you. Save your work before installing.

The checksum comes from the same GitHub release. It can detect a broken download. Someone who takes over the GitHub account could replace both the installer and its checksum.

## Source

Burl is released under [Apache 2.0](https://github.com/tanzir71/burl/blob/main/LICENSE). Each Windows release is built from a tagged version of the [public source](https://github.com/tanzir71/burl). [Privacy](../../privacy/) describes what the app stores and sends.
