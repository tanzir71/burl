# Code signing policy

The Windows installer and Burl itself are **unsigned**. Windows may show a publisher warning. Only proceed if you trust the source and have checked the file.

## Check a download

@windows@Download [burl-setup.exe](@installer@) and [SHA256SUMS](https://github.com/tanzir71/burl/releases/latest/download/SHA256SUMS) from the same [GitHub release](https://github.com/tanzir71/burl/releases/latest).@else@There is no published Windows installer yet. Each release will include a file named SHA256SUMS.@end@

Open PowerShell in the download folder and run this command.

```powershell
Get-FileHash .\burl-setup.exe -Algorithm SHA256
```

Compare the entire hash with the line for burl-setup.exe in SHA256SUMS. Ignore capitalization. If they differ, discard the download. Once you’ve checked the file, open it. If Windows shows a warning, choose More info, then Run anyway.

## Updates

Update checks are optional. If enabled in [Settings](../settings/), Burl checks GitHub for a newer version once a day. Selecting the version in the thread list downloads the installer, verifies the file size and SHA-256, then opens the installer for you. Save your work before installing.

The checksum comes from the same GitHub release. It can detect a broken download. Someone who takes over the GitHub account could replace both the installer and its checksum.

## Who publishes Burl

[tanzir71](https://github.com/tanzir71) maintains the [repository](https://github.com/tanzir71/burl) and publishes Windows releases on GitHub. The build runs locally. The release tag identifies the source commit. Burl has no code signing provider or signing certificate.

Burl uses the [Apache 2.0 licence](https://github.com/tanzir71/burl/blob/main/LICENSE). The [privacy policy](../../privacy/) describes what the app stores and sends.
